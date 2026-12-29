#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright 2026 Fei Notes contributors. See LICENSES.md.
"""Validate an iOS distribution archive without changing Apple signing resources."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile

BUNDLE = 'app.feinotes.mac'
TEAM = '95BC6VVXL8'
CONTAINER = 'iCloud.app.feinotes.mac'
DOMAIN = 'applinks:feinotes.app'


def require(value, message):
    if not value:
        raise ValueError(message)


def validate_profile(profile, signer, uuid, now=None):
    now = now or datetime.datetime.now(datetime.timezone.utc)
    expiry = profile['ExpirationDate'].replace(tzinfo=datetime.timezone.utc)
    require(expiry > now, 'iOS profile expired')
    require(profile['UUID'] == uuid, 'Unexpected iOS profile UUID')
    require(profile.get('TeamIdentifier') == [TEAM], 'Wrong iOS signing team')
    require('iOS' in profile.get('Platform', []), 'Expected an iOS provisioning profile')
    require(not profile.get('ProvisionedDevices') and not profile.get('ProvisionsAllDevices'),
            'Device-limited and enterprise profiles cannot ship to TestFlight')
    ent = profile['Entitlements']
    require(ent.get('application-identifier') == TEAM + '.' + BUNDLE, 'Wrong iOS application identifier')
    require(ent.get('get-task-allow') is False, 'Development signing is forbidden')
    require(ent.get('beta-reports-active') is True, 'Expected an App Store distribution profile')
    environments = ent.get('com.apple.developer.icloud-container-environment')
    require(environments == 'Production' or isinstance(environments, list) and 'Production' in environments, 'Profile does not authorize Production CloudKit')
    require(ent.get('com.apple.developer.icloud-container-identifiers') == [CONTAINER], 'Wrong iCloud container')
    services = ent.get('com.apple.developer.icloud-services', [])
    require(services in ('*', 'CloudKit') if isinstance(services, str) else 'CloudKit' in services or '*' in services, 'Missing CloudKit service')
    domains = ent.get('com.apple.developer.associated-domains', [])
    require(domains == '*' or DOMAIN in domains or isinstance(domains, list) and '*' in domains, 'iOS profile does not allow the invitation domain')
    fingerprints = {hashlib.sha1(cert).hexdigest().upper() for cert in profile['DeveloperCertificates']}
    require(signer.upper() in fingerprints, 'iOS certificate is not in this profile')
    return profile


def validate_widget_profile(profile, signer):
    ent = profile['Entitlements']
    require(profile.get('TeamIdentifier') == [TEAM] and 'iOS' in profile.get('Platform', []),
            'Wrong countdown extension signing team or platform')
    require(ent.get('application-identifier') == TEAM + '.' + BUNDLE + '.countdown',
            'Wrong countdown extension identifier')
    require(ent.get('get-task-allow') is False and ent.get('beta-reports-active') is True
            and not profile.get('ProvisionedDevices') and not profile.get('ProvisionsAllDevices'),
            'Expected a countdown App Store distribution profile')
    require(profile['ExpirationDate'].replace(tzinfo=datetime.timezone.utc) > datetime.datetime.now(datetime.timezone.utc),
            'Countdown profile expired')
    require(signer.upper() in {hashlib.sha1(c).hexdigest().upper() for c in profile['DeveloperCertificates']},
            'Countdown profile uses a different signer')


def decode_profile(path):
    return plistlib.loads(subprocess.check_output(['security', 'cms', '-D', '-i', str(path)]))


STORE_VALUES = {
    'FeiStoreKitAnnualProduct': 'app.feinotes.mac.cloud.annual',
    'FeiStoreKitMonthlyProduct': 'app.feinotes.mac.cloud.monthly',
    'FeiTermsURL': 'https://www.apple.com/legal/internet-services/itunes/dev/stdeula/',
    'FeiPrivacyURL': 'https://feinotes.app/privacy/',
    'FeiSupportURL': 'https://feinotes.app/support/',
}


def validate_info(info, version, build, store=False):
    require(info['CFBundleIdentifier'] == BUNDLE, 'Unexpected iOS bundle')
    require((info['CFBundleShortVersionString'], info['CFBundleVersion']) == (version, build), 'Incorrect iOS version/build')
    require(info.get('CFBundleSupportedPlatforms') == ['iPhoneOS'], 'Simulator packages cannot be uploaded')
    require(set(info.get('UIDeviceFamily', [])) == {1, 2}, 'Expected both iPhone and iPad')
    require(tuple(map(int, info.get('MinimumOSVersion', '0').split('.'))) >= (17, 0), 'Unexpected iOS deployment target')
    if store:
        require('FeiTestFlightBeta' not in info, 'Beta marker in Store package')
        require(info.get('NSSupportsLiveActivities') is True, 'Missing countdown extension support')
        for key, expected in STORE_VALUES.items():
            require(info.get(key) == expected, 'Wrong Store setting: ' + key)
    else:
        require(info.get('FeiTestFlightBeta') is True, 'Missing beta package marker')
        require(not any(info.get('FeiStoreKit' + plan + 'Product') for plan in ('Annual', 'Monthly')),
                'TestFlight must not require subscription products')
        require(info.get('ITSAppUsesNonExemptEncryption') is False, 'Export compliance must be explicitly configured')
    if store:
        require('ITSAppUsesNonExemptEncryption' not in info, 'Leave Store export compliance to App Store Connect')


def validate_signed_entitlements(ent):
    require(ent.get('get-task-allow') in (None, False), 'Development signed app')
    require(ent.get('application-identifier') == TEAM + '.' + BUNDLE, 'Signed app identity mismatch')
    require(ent.get('com.apple.developer.icloud-container-environment') == 'Production', 'Signed app uses Development CloudKit')
    require(ent.get('com.apple.developer.icloud-container-identifiers') == [CONTAINER], 'Signed container mismatch')
    require(ent.get('com.apple.developer.icloud-services') == ['CloudKit'], 'Signed app must select only CloudKit')
    require(DOMAIN in ent.get('com.apple.developer.associated-domains', []), 'Signed invitation domain missing')


def validate_signer(app, signer):
    # codesign's optional prefix must be attached; a separate token is another code path.
    with tempfile.TemporaryDirectory() as temporary:
        prefix = str(Path(temporary) / 'signer-')
        subprocess.run(['codesign', '-d', '--extract-certificates=' + prefix, str(app)], capture_output=True, check=True)
        leaf = Path(prefix + '0')
        require(leaf.is_file(), 'Signature has no leaf signing certificate')
        require(hashlib.sha1(leaf.read_bytes()).hexdigest().upper() == signer.upper(), 'Unexpected actual iOS signer')


def verify_app(app, version, build, signer, uuid, store=False):
    info = plistlib.loads((app / 'Info.plist').read_bytes())
    validate_info(info, version, build, store)
    privacy = plistlib.loads((app / 'PrivacyInfo.xcprivacy').read_bytes())
    require(privacy.get('NSPrivacyTracking') is False, 'Unexpected tracking declaration')
    reasons = {item['NSPrivacyAccessedAPIType']: set(item['NSPrivacyAccessedAPITypeReasons'])
               for item in privacy.get('NSPrivacyAccessedAPITypes', [])}
    for category, required in [('FileTimestamp', {'C617.1', '3B52.1'}),
                               ('SystemBootTime', {'35F9.1'}), ('UserDefaults', {'CA92.1'})]:
        require(required <= reasons.get('NSPrivacyAccessedAPICategory' + category, set()),
                'Missing iOS required API reasons: ' + category)
    validate_profile(decode_profile(app / 'embedded.mobileprovision'), signer, uuid)
    subprocess.run(['codesign', '--verify', '--deep', '--strict', str(app)], check=True)
    result = subprocess.run(['codesign', '-d', '--entitlements', ':-', str(app)], capture_output=True, check=True)
    ent = plistlib.loads(result.stdout)
    validate_signed_entitlements(ent)
    if info.get('NSSupportsLiveActivities') is True:
        require(ent.get('aps-environment') == 'production', 'Missing production push entitlement')
        require('remote-notification' in info.get('UIBackgroundModes', []), 'Missing background notification mode')
        widget = app / 'PlugIns' / 'FeiCountdownWidget.appex'
        child = plistlib.loads((widget / 'Info.plist').read_bytes())
        require(child.get('CFBundleIdentifier') == BUNDLE + '.countdown' and
                (child.get('CFBundleShortVersionString'), child.get('CFBundleVersion')) == (version, build),
                'Countdown extension identity or version mismatch')
        validate_widget_profile(decode_profile(widget / 'embedded.mobileprovision'), signer)
        validate_signer(widget, signer)
    executable = app / info['CFBundleExecutable']
    require(subprocess.check_output(['lipo', '-archs', str(executable)], text=True).split() == ['arm64'],
            'Expected a device arm64 executable')
    # Verify the actual leaf signing certificate, not only profile membership.
    validate_signer(app, signer)
    return {'platform': 'IOS', 'version': version, 'build': build, 'bundle': BUNDLE, 'architectures': ['arm64']}


def export_options(profile, signer, destination, widget_profile=None):
    profiles = {BUNDLE: profile['UUID']}
    if widget_profile:
        profiles[BUNDLE + '.countdown'] = widget_profile
    return {'method': 'app-store-connect', 'destination': destination, 'teamID': TEAM,
            'signingStyle': 'manual', 'signingCertificate': signer, 'provisioningProfiles': profiles,
            'manageAppVersionAndBuildNumber': False, 'testFlightInternalTestingOnly': False,
            'stripSwiftSymbols': True, 'uploadSymbols': True}


def validate_settings(settings, store=False):
    matches = [item['buildSettings'] for item in settings if item.get('target') == 'FeiNotesEditorProbe']
    require(len(matches) == 1, 'Expected one mobile product target')
    config = matches[0]
    require(config.get('CONFIGURATION') == ('AppStore' if store else 'TestFlight'), 'Wrong archive configuration')
    require(config.get('PRODUCT_BUNDLE_IDENTIFIER') == BUNDLE, 'Probe ID cannot ship')
    require(config.get('RUST_PROFILE') == 'release', 'Expected an optimized Rust static library')
    flags = config.get('SWIFT_ACTIVE_COMPILATION_CONDITIONS', '').split()
    if store:
        require('FEI_CLOUD_PRODUCT' in flags and
                not any(x.startswith('FEI_') and x != 'FEI_CLOUD_PRODUCT' for x in flags), 'Bad Store flags')
        require(config.get('FEI_TESTFLIGHT_BETA') == '0' and config.get('FEI_MOBILE_QA') == '0',
                'Beta or QA access in Store archive')
        for setting, key in [('FEI_STOREKIT_MONTHLY_PRODUCT','FeiStoreKitMonthlyProduct'),
                             ('FEI_STOREKIT_ANNUAL_PRODUCT','FeiStoreKitAnnualProduct'),
                             ('FEI_TERMS_URL','FeiTermsURL')]:
            require(config.get(setting) == STORE_VALUES[key], 'Bad ' + setting)
        return
    require({'FEI_CLOUD_PRODUCT', 'FEI_TESTFLIGHT_BETA'} <= set(flags) and 'FEI_CLOUD_QA' not in flags,
            'Wrong Swift beta namespace or QA configuration')
    require(config.get('FEI_MOBILE_QA', '0') == '0', 'QA fixtures cannot ship')
    require(config.get('FEI_TESTFLIGHT_BETA') == '1', 'Rust beta access flag is missing')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    settings = commands.add_parser('settings')
    settings.add_argument('json', type=Path)
    profile = commands.add_parser('profile')
    profile.add_argument('path', type=Path)
    profile.add_argument('signer')
    profile.add_argument('uuid')
    export = commands.add_parser('export-options')
    export.add_argument('--widget-profile', type=Path)
    export.add_argument('profile', type=Path)
    export.add_argument('signer')
    export.add_argument('uuid')
    export.add_argument('destination', choices=('export', 'upload'))
    export.add_argument('output', type=Path)
    verify = commands.add_parser('verify')
    verify.add_argument('app', type=Path)
    verify.add_argument('version')
    verify.add_argument('build')
    verify.add_argument('signer')
    verify.add_argument('uuid')
    for command in (settings, verify):
        command.add_argument('--store', action='store_true')
    args = parser.parse_args()
    if args.command == 'settings':
        validate_settings(json.loads(args.json.read_text()), args.store)
    elif args.command == 'profile':
        validate_profile(decode_profile(args.path), args.signer, args.uuid)
    elif args.command == 'export-options':
        profile = validate_profile(decode_profile(args.profile), args.signer, args.uuid)
        widget = None
        if args.widget_profile:
            child = decode_profile(args.widget_profile)
            validate_widget_profile(child, args.signer)
            widget = child['UUID']
        args.output.write_bytes(plistlib.dumps(export_options(profile, args.signer, args.destination, widget)))
    else:
        print(json.dumps(verify_app(args.app, args.version, args.build, args.signer, args.uuid, args.store)))


if __name__ == '__main__':
    main()

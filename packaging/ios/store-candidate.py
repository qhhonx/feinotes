# SPDX-License-Identifier: MIT
"""Check an unused mobile build or link this job's verified upload to a manual draft."""
import argparse
import importlib.util
from pathlib import Path
import re

spec = importlib.util.spec_from_file_location('apple_release', Path(__file__).resolve().parents[1] / 'macos/apple-release.py')
apple = importlib.util.module_from_spec(spec)
spec.loader.exec_module(apple)


def draft(version):
    versions = apple.rows(f'/v1/apps/{apple.APP}/appStoreVersions', {'filter[platform]': 'IOS'})
    record = apple.only((r for r in versions if r['attributes']['platform'] == 'IOS' and
                         r['attributes']['versionString'] == version), 'Missing matching iOS draft')
    fields = record['attributes']
    apple.require(fields['appStoreState'] == 'PREPARE_FOR_SUBMISSION' and fields['releaseType'] == 'MANUAL',
                  'Expected a manual unsubmitted draft')
    path = f"/v1/appStoreVersions/{record['id']}/relationships/build"
    apple.require(apple.request('GET', path)['data'] is None, 'Draft already has a build. Review it first.')
    return record['id'], path


def candidate(version, number, uploaded):
    apple.require(re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version) and
                  re.fullmatch(r'[1-9][0-9]{0,3}', number) and int(number) % 2 == 0, 'Invalid release identifiers')
    if not uploaded:
        draft(version)
        # Public beta and Store uploads have the same audience. Never reuse an unknown upload.
        apple.require(apple.exact_upload(version, number, 'IOS') == (None, None), 'Use a fresh iOS build number')
        return
    build = apple.accepted_build('store', version, number, 1200, 'IOS')
    if build['attributes'].get('usesNonExemptEncryption') is None:
        print('::warning::Upload verified. Answer export compliance in App Store Connect before attaching the build.')
        return
    apple.require(build['attributes']['usesNonExemptEncryption'] is False, 'Review export compliance')
    identifier, path = draft(version)
    apple.patch('appStoreVersions', identifier, relationships={'build': apple.link('builds', build['id'])})
    apple.require(apple.request('GET', path)['data'] == apple.reference('builds', build['id']), 'Wrong draft build')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version')
    parser.add_argument('build')
    parser.add_argument('--uploaded', action='store_true')
    args = parser.parse_args()
    candidate(args.version, args.build, args.uploaded)

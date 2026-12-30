#!/usr/bin/env python3
# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
"""Deliver an opted-in update after both independent free betas are available."""
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

spec = importlib.util.spec_from_file_location('apple', Path(__file__).with_name('apple-release.py'))
apple = importlib.util.module_from_spec(spec)
spec.loader.exec_module(apple)
require = apple.require
PLAN = Path('packaging/apple-delivery.json')
BRANCH = 'product/quiet-sync'
REPO = 'qhhonx/feinotes'
PLATFORMS = ('IOS', 'MAC_OS')
LANGUAGES = {'en-US','zh-Hans'}
DAY = 86400
START = 'fei-paired.yml'
WATCH = 'fei-promote.yml'
SENT = {'WAITING_FOR_REVIEW','IN_REVIEW','PENDING_APPLE_RELEASE','PROCESSING_FOR_APP_STORE','READY_FOR_SALE','ACCEPTED'}

def digest(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True).encode()).hexdigest()

def output(key, value):
    require(re.fullmatch(r'[a-zA-Z0-9.-]+', str(value)), 'Invalid job output')
    with open(os.environ['GITHUB_OUTPUT'],'a') as f:
        print(f'{key}={value}',file=f)

def plan():
    data = json.loads(PLAN.read_text())
    require(set(data) == {'version','iosBeta','notes','export'} and
            data['export'] == 'standard-third-party-no-france', 'Explicit export scope required')
    version, base = data['version'], data['iosBeta']
    require(re.fullmatch(r'[1-9]\d*\.\d+\.\d+',version) and tuple(map(int,version.split('.'))) > (1,6,0),
            'Only updates after the launch are eligible')
    require(type(base) is int and 1075 < base <= 9996 and base % 2 == 0, 'Expected four fresh consecutive numbers')
    require(set(data['notes']) == set(PLATFORMS), 'Need both platforms')
    for notes in data['notes'].values():
        require(set(notes) == LANGUAGES and all(isinstance(t,str) and 0 < len(t.strip()) <= 4000
                and t == t.strip() for t in notes.values()), 'Check bilingual Store notes')
    return data

def get(path, **query):
    return apple.request('GET','/v1/'+path,query=query)['data']

def rows(path, **query):
    return list(apple.rows('/v1/'+path,query))

def github(path):
    return json.loads(subprocess.check_output(['gh','api',f'repos/{REPO}/actions/'+path],text=True))

def scope():
    app = 'apps/'+apple.APP
    availability = get(app+'/appAvailabilityV2')
    require(availability['attributes']['availableInNewTerritories'] is False,'Unexpected future territories')
    stores = list(apple.rows('/v2/appAvailabilities/'+availability['id']+'/territoryAvailabilities',
                             {'include':'territory','limit':200}))
    active = {x['relationships']['territory']['data']['id'] for x in stores if x['attributes']['available']}
    require(len(active)==174 and 'FRA' not in active,'Check export scope and territories')
    group, = rows(app+'/subscriptionGroups')
    plans = rows('subscriptionGroups/'+group['id']+'/subscriptions')
    require(len(plans)==2 and {x['attributes']['productId'] for x in plans} ==
            {apple.BUNDLE+'.cloud.monthly',apple.BUNDLE+'.cloud.annual'},'Unexpected products')
    for p in plans:
        require(p['attributes']['state']=='APPROVED','First subscriptions must already be approved')
        item, = rows('subscriptions/'+p['id']+'/planAvailabilities')
        require(item['attributes']['availableInNewTerritories'] is False and
                {x['id'] for x in rows('subscriptionPlanAvailabilities/'+item['id']+'/availableTerritories',limit=200)}
                == active,'Subscription territory mismatch')

def numbers(data):
    return {p:(str(data['iosBeta']+i), str(data['iosBeta']+i+2)) for i,p in enumerate(PLATFORMS)}

def versions(p):
    return rows('apps/'+apple.APP+'/appStoreVersions',**{'filter[platform]':p})

def selected(data,p):
    v, = [v for v in versions(p) if v['attributes']['versionString']==data['version']]
    require(v['attributes']['platform']==p,'Platform mismatch')
    return v

def start(data):
    scope()
    for p,(free,store) in numbers(data).items():
        for locale in LANGUAGES:
            path = Path('docs/releases')/data['version']/('ios' if p=='IOS' else 'macos')/(locale+'.txt')
            require(path.is_file() and not path.is_symlink() and 0<len(path.read_text().strip())<=3500,'Check free beta notes')
        vs = versions(p)
        require(any(v['attributes']['appStoreState']=='READY_FOR_SALE' for v in vs),'First version not yet live')
        require(all(tuple(map(int,v['attributes']['versionString'].split('.'))) < tuple(map(int,data['version'].split('.')))
                    for v in vs),'Version already exists or was superseded')
        for n in (free,store):
            require(apple.exact_upload(data['version'],n,p)==(None,None),'Build number already used')
        output(p.lower(),free)
        output(p.lower()+'store',store)
    output('version',data['version'])

def metadata(data,p,v,write=False):
    path = 'appStoreVersions/'+v['id']
    locs = rows(path+'/appStoreVersionLocalizations')
    require({l['attributes']['locale'] for l in locs}==LANGUAGES,'Unexpected locales')
    for l in locs:
        attrs = l['attributes']
        note = data['notes'][p][attrs['locale']]
        if write and attrs.get('whatsNew')!=note:
            apple.patch('appStoreVersionLocalizations',l['id'],{'whatsNew':note})
            attrs = get('appStoreVersionLocalizations/'+l['id'])['attributes']
        require(attrs.get('whatsNew')==note and all(attrs.get(k) for k in ('description','keywords','supportUrl')),
                'Check Store metadata')
        images = apple.request('GET','/v1/appStoreVersionLocalizations/'+l['id']+'/appScreenshotSets',
                               query={'include':'appScreenshots','limit[appScreenshots]':10})
        ready = {i['id'] for i in images.get('included',[]) if i['type']=='appScreenshots'
                 and i['attributes']['assetDeliveryState']['state']=='COMPLETE'}
        sets = {s['attributes']['screenshotDisplayType'] for s in images['data']
                if any(i['id'] in ready for i in s['relationships']['appScreenshots']['data'])}
        for device in (['APP_IPHONE','APP_IPAD'] if p=='IOS' else ['APP_DESKTOP']):
            require(any(t.startswith(device) for t in sets), 'Missing screenshots for '+device)
    review = get(path+'/appStoreReviewDetail')['attributes']
    require(all(review.get(k) for k in ('contactFirstName','contactLastName','contactPhone','contactEmail','notes'))
            and review['demoAccountRequired'] is False,'Verify review information')

def inherit_review(previous,created):
    # Private contact data stays inside ASC. Never log or persist the response.
    previous_detail = get('appStoreVersions/'+previous['id']+'/appStoreReviewDetail')['attributes']
    keys = ('contactFirstName','contactLastName','contactPhone','contactEmail','notes')
    require(previous_detail['demoAccountRequired'] is False and all(previous_detail.get(k) for k in keys),
            'Prior review information requires attention')
    current = get('appStoreVersions/'+created['id'],include='appStoreReviewDetail')
    ref = current['relationships']['appStoreReviewDetail']['data']
    values = {k:previous_detail[k] for k in keys}
    values['demoAccountRequired'] = False
    if ref is None:
        apple.create('appStoreReviewDetails',{'appStoreVersion':apple.link('appStoreVersions',created['id'])},values)
    else:
        existing = get('appStoreReviewDetails/'+ref['id'])['attributes']
        require(not existing.get('demoAccountRequired') and all(not existing.get(k) or existing[k]==values[k] for k in keys),
                'Review information changed')
        if not all(existing.get(k) for k in keys):
            apple.patch('appStoreReviewDetails',ref['id'],values)

def prepare(data):
    scope()
    for p,(_,store) in numbers(data).items():
        require(apple.exact_upload(data['version'],store,p)==(None,None),'Use a fresh Store build')
        vs = versions(p)
        previous, = [v for v in vs if v['attributes']['appStoreState']=='READY_FOR_SALE']
        require(not any(v['attributes']['versionString']==data['version'] for v in vs),'Existing draft requires inspection')
        v = apple.create('appStoreVersions',{'app':apple.link('apps',apple.APP)},
                         dict(platform=p,versionString=data['version'],releaseType='MANUAL',
                              copyright=previous['attributes']['copyright']))
        inherit_review(previous,v)
        metadata(data,p,v,True)

def free_ids(data):
    group_id = os.environ['FEI_PUBLIC_BETA_GROUP_ID']
    group = apple.beta_group(group_id,False)['attributes']
    if not group.get('publicLinkEnabled') or not group.get('publicLink'): return None
    members = {x['id'] for x in rows('betaGroups/'+group_id+'/builds',limit=200)}
    ids = [group_id]
    for p,(number,_) in numbers(data).items():
        upload, build = apple.exact_upload(data['version'],number,p)
        if not build or build['id'] not in members: return None
        attrs = build['attributes']
        detail = get('builds/'+build['id']+'/buildBetaDetail')['attributes']
        if (upload['attributes']['state']['state']!='COMPLETE' or attrs['version']!=number or attrs['expired']
            or attrs['processingState']!='VALID' or attrs['buildAudienceType']!='APP_STORE_ELIGIBLE'
            or detail.get('autoNotifyEnabled') is not True or detail['externalBuildState']!='IN_BETA_TESTING'):
            return None
        ids.append(build['id'])
    return ids

def store_record(data,p,attach=False):
    number = numbers(data)[p][1]
    b = apple.accepted_build('store',data['version'],number,0,p)
    path = 'builds/'+b['id']
    linked, = rows('builds',include='betaGroups',**{'filter[app]':apple.APP,'filter[id]':b['id']})
    require(linked['id']==b['id'] and linked['relationships']['betaGroups']['data']==[],
            'Store build belongs to a beta group')
    if attach and b['attributes'].get('usesNonExemptEncryption') is None:
        scope()
        apple.patch('builds',b['id'],{'usesNonExemptEncryption':False})
        b = get(path)
    require(b['attributes'].get('usesNonExemptEncryption') is False,'Check export compliance')
    v = selected(data,p)
    endpoint = 'appStoreVersions/'+v['id']+'/relationships/build'
    expected = apple.reference('builds',b['id'])
    if attach and get(endpoint) is None:
        require(v['attributes']['appStoreState']=='PREPARE_FOR_SUBMISSION' and
                v['attributes']['releaseType']=='MANUAL','Check draft')
        apple.patch('appStoreVersions',v['id'],relationships={'build':{'data':expected}})
    require(get(endpoint)==expected,'Draft does not select the sealed build')
    return v,b['id']

def sealed(data,records,sha):
    return digest([data,sha,[(p,v['id'],bid) for p,(v,bid) in records.items()]])

def submit(data,p,v,bid):
    # Only create an isolated, single-item submission. Never adopt an unrelated draft.
    state = v['attributes']['appStoreState']
    if state in SENT: return
    require(state=='PREPARE_FOR_SUBMISSION','Inspect the existing review before retrying')
    require(v['attributes']['releaseType']=='MANUAL','Unexpected release option')
    require(not rows('apps/'+apple.APP+'/reviewSubmissions',**{'filter[platform]':p,'filter[state]':'READY_FOR_REVIEW'}),
            'Refusing to mix review items')
    apple.patch('appStoreVersions', v['id'],{'releaseType':'AFTER_APPROVAL'})
    draft = apple.create('reviewSubmissions',{'app':apple.link('apps',apple.APP)},{'platform':p})
    apple.create('reviewSubmissionItems',{'reviewSubmission':apple.link('reviewSubmissions',draft['id']),
                                         'appStoreVersion':apple.link('appStoreVersions',v['id'])})
    path = 'reviewSubmissions/'+draft['id']
    item, = rows(path+'/items',include='appStoreVersion')
    require(item['relationships']['appStoreVersion']['data']==apple.reference('appStoreVersions',v['id']),
            'Unexpected review content')
    actual,current_bid = store_record(data,p)
    require(current_bid==bid and actual['id']==v['id'] and actual['attributes']['releaseType']=='AFTER_APPROVAL' and
            actual['attributes']['appStoreState']=='READY_FOR_REVIEW','Review target changed')
    apple.patch('reviewSubmissions',draft['id'],{'submitted':True})
    state = get(path)['attributes']['state']
    print(p,draft['id'],state)
    require(state in {'WAITING_FOR_REVIEW','IN_REVIEW','COMPLETING','COMPLETE'},'Check submission result')

def artifacts(run):
    return [a['name'] for a in github(f"runs/{run['id']}/artifacts?per_page=100")['artifacts']
            if not a['expired'] and a['workflow_run']['head_sha']==run['head_sha']]

def latest():
    runs = github(f'workflows/{START}/runs?branch={BRANCH}&event=push&per_page=1')['workflow_runs']
    if not runs: return None
    run = runs[0]
    require(run['event']=='push' and run['head_repository']['full_name']==REPO and run['head_branch']==BRANCH and
            run['path']=='.github/workflows/'+START, 'Unexpected release source')
    return run

def previous_clock(identity,now):
    # A failed, paused or ineligible check has no usable marker. Do not skip over it.
    runs = github(f'workflows/{WATCH}/runs?branch={BRANCH}&per_page=10')['workflow_runs']
    for run in runs:
        if run['id']==int(os.environ['GITHUB_RUN_ID']): continue
        if (run['conclusion']!='success' or run['head_repository']['full_name']!=REPO or
            run['event'] not in ('schedule','workflow_dispatch','workflow_run')): break
        for name in artifacts(run):
            match = re.fullmatch('clock-'+identity+r'-(\d+)',name)
            if match and 0 < int(match[1]) <= now: return int(match[1])
        break
    return now

def status(text):
    print(text, flush=True)
    with open(os.environ['GITHUB_STEP_SUMMARY'],'a') as f: print(text,file=f)

def approved(run,receipt):
    require(run['conclusion']=='success' and receipt in artifacts(run),'No matching signed Store receipt')

def observe(data):
    run = latest()
    if not run or run['conclusion'] not in (None,'success'):
        return status('No active paired build.')
    selection = f"selection-{digest(data)}"
    if selection not in artifacts(run): return status('Waiting for the selected release.')
    if run['conclusion']=='success' and all(selected(data,p)['attributes']['appStoreState'] in SENT for p in PLATFORMS):
        return status('Both versions were already submitted.')
    free = free_ids(data)
    if not free: return status('Waiting for both exact public betas. Clock reset.')
    identity = digest([run['id'],run['head_sha'],data,free])
    now = int(time.time())
    since = previous_clock(identity,now)
    output('clock',f'clock-{identity}-{since}')
    deadline = time.strftime('%Y-%m-%d %H:%M:%S UTC',time.gmtime(since+DAY))
    status(f"{data['version']} · {run['head_sha']} · earliest submission {deadline}")
    if now-since < DAY or run['conclusion']!='success': return
    scope()
    records = {p:store_record(data,p) for p in PLATFORMS}
    receipt = 'signed-'+sealed(data,records,run['head_sha'])
    approved(run,receipt)
    for p,(v,bid) in records.items():
        require(bid not in free,'Never promote a free beta binary')
        if v['attributes']['appStoreState'] not in SENT:
            require(v['attributes']['appStoreState']=='PREPARE_FOR_SUBMISSION' and v['attributes']['releaseType']=='MANUAL',
                    'Inspect review state')
            metadata(data,p,v)
    for p,(v,bid) in records.items():
        if v['attributes']['appStoreState'] in SENT: continue
        current = latest()
        require(current and current['id']==run['id'] and current['run_attempt']==run['run_attempt'],'Selection changed')
        approved(current,receipt)
        require(free_ids(data)==free and int(time.time())-since>=DAY,'Public beta eligibility changed')
        live,live_bid = store_record(data,p)
        require(live_bid==bid and live['id']==v['id'] and live['attributes']['appStoreState']==v['attributes']['appStoreState']
                and live['attributes']['releaseType']=='MANUAL','Store build or review target changed')
        submit(data,p,v,bid)

def main(command):
    require(os.environ['GITHUB_REPOSITORY']==REPO and os.environ['GITHUB_REF']=='refs/heads/'+BRANCH,
            'Product branch required')
    data = plan()
    if command=='observe':
        require(os.environ['GITHUB_WORKFLOW_REF']==f'{REPO}/.github/workflows/{WATCH}@refs/heads/{BRANCH}',
                'Only the scheduled controller can submit')
        return observe(data)
    require(os.environ['GITHUB_WORKFLOW_REF']==f'{REPO}/.github/workflows/{START}@refs/heads/{BRANCH}' and
            os.environ['GITHUB_EVENT_NAME']=='push', 'Only the paired workflow may build')
    if command=='start':
        start(data)
        output('selection','selection-'+digest(data))
    elif command=='prepare':
        prepare(data)
    elif command=='seal':
        records = {p:store_record(data,p,attach=True) for p in PLATFORMS}
        output('receipt','signed-'+sealed(data,records,os.environ['GITHUB_SHA']))
    else: raise ValueError('Unexpected operation')

if __name__=='__main__':
    with tempfile.NamedTemporaryFile() as key:
        key.write(base64.b64decode(os.environ.pop('ASC_PRIVATE_KEY_B64')))
        key.flush()
        os.environ['ASC_KEY_PATH'] = key.name
        main(sys.argv[1])

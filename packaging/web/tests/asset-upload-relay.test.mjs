// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createWorker} from '../../../services/asset-upload/worker.mjs';
import {permitsProductionWrite,releaseAssetUploader,releaseUploadEndpoint} from '../../../website/w/release-access.js';

const site='https://feinotes.app';
const privateZone='QuietLibraryEdits-v4';
const sharedZone='QuietSharedNote-v1-00000000-0000-4000-8000-000000000011';
const container='iCloud.app.feinotes.mac';
const payload='synthetic';
const limit={limit:async()=>({success:true})};
const base={UPLOAD_ENABLED:'1',CLIENT_LIMIT:limit,RELAY_LIMIT:limit};
function ticket(zone=privateZone,changes={},host='cws.icloud-content.com.cn'){
  const fields={c:container,z:zone,tk:'signed-ticket',ref:'ref',uuid:'uuid',dataclass:'class',p:'p',e:'e',...changes};
  return 'https://'+host+'/cws/singleFileUpload?'+new URLSearchParams(fields);
}
function upload(target,headers={}){
  return new Request(releaseUploadEndpoint,{method:'POST',body:payload,headers:{
    Origin:site,'Content-Type':'application/octet-stream','Content-Length':String(payload.length),
    'CF-Connecting-IP':'192.0.2.1','X-Fei-Upload-Url':target,...headers,
  }});
}

test('public editing is bound to the official staged route',()=>{
  const check=(url,mode)=>permitsProductionWrite(new URL(url),mode);
  assert.ok(check(site+'/w/','production-write'));
  assert.equal(check(site+'/w/?production-write=1','read-only'),false);
  assert.equal(check(site+'/w/acceptance/','production-write'),false);
  assert.equal(check('https://example.com/w/','production-write'),false);
  assert.throws(()=>releaseAssetUploader({assetUploadRelay:'https://example.com/upload'}));
});

test('browser sends only the signed ticket and bytes and delays retry after 429 or pause',async()=>{
  let responses=0,now=0;
  const uploader=releaseAssetUploader({assetUploadRelay:releaseUploadEndpoint},async(url,options)=>{
    assert.equal(url,releaseUploadEndpoint);
    assert.deepEqual(options.headers,{'Content-Type':'application/octet-stream','X-Fei-Upload-Url':ticket()});
    assert.equal(options.credentials,'omit');
    assert.equal(options.redirect,'error');
    assert.equal(await options.body.text(),payload);
    return new Response(null,{status:[429,503,200][responses++],headers:{'Retry-After':'60'}});
  },()=>now);
  const submit=()=>uploader(new URL(ticket()),new Blob([payload]));
  assert.equal((await submit()).status,429);
  await assert.rejects(submit);
  now=60000;
  assert.equal((await submit()).status,503);
  await assert.rejects(submit);
  now=120000;
  assert.equal((await submit()).status,200);
  assert.equal(responses,3);
});

test('relay forwards verified request shape without credentials, handles both Apple regions and strips extra receipt fields',async()=>{
  const receipt={size:payload.length,fileChecksum:'file',referenceChecksum:'ref',wrappingKey:'wrap',receipt:'ok'};
  let expected;
  const relay=createWorker(async(url,options)=>{
    assert.equal(url,expected);
    assert.equal(options.redirect,'manual');
    assert.deepEqual(options.headers,{'Content-Type':'application/octet-stream'});
    assert.equal(await new Response(options.body).text(),payload);
    return Response.json({singleFile:{...receipt,unneeded:'ignored'}});
  },()=>new TransformStream());
  for(const target of [ticket(),ticket(sharedZone,{req:'signed-region-field'},'cws.icloud-content.com')]){
    expected=target;
    const response=await relay.fetch(upload(target),base);
    assert.equal(response.status,200);
    assert.equal(response.headers.get('Access-Control-Allow-Origin'),site);
    assert.deepEqual(await response.json(),{singleFile:receipt});
  }
});

test('relay fails closed on pause, quota, foreign tickets, credentials and oversized bodies',async()=>{
  const relay=createWorker(()=>assert.fail('invalid requests must not be forwarded'),()=>new TransformStream());
  const call=(target=ticket(),headers,env=base)=>relay.fetch(upload(target,headers),env);
  const paused=await call(ticket(),{}, {...base,UPLOAD_ENABLED:'0'});
  assert.equal(paused.status,503);
  assert.equal(paused.headers.get('Retry-After'),'60');
  const full={limit:async()=>({success:false})};
  assert.equal((await call(ticket(),{},{...base,CLIENT_LIMIT:full})).status,429);
  assert.equal((await call(ticket(),{},{...base,RELAY_LIMIT:full})).status,429);
  const denial=await call(ticket(),{Origin:'https://example.com'});
  assert.equal(denial.status,403);
  assert.equal(denial.headers.get('Access-Control-Allow-Origin'),null);
  for(const headers of [{Authorization:'Bearer unexpected'},{Cookie:'unexpected'}])
    assert.equal((await call(ticket(),headers)).status,400);
  for(const target of [ticket('wrong-zone'),ticket(privateZone,{req:'wrong'}),ticket(sharedZone,{ckWebAuthToken:'unexpected'}),
    ticket(privateZone,{c:'iCloud.foreign'}),ticket()+'&z='+privateZone,ticket(privateZone,{},'cws.icloud-content.com.example.com')])
    assert.equal((await call(target)).status,400);
  assert.equal((await call(ticket(),{'Content-Length':String(20*1024*1024)})).status,413);
});

test('failed Apple uploads and malformed acknowledgements never produce an accepted receipt',async()=>{
  for(const upstream of [new Response(null,{status:302,headers:{Location:'https://example.com'}}),
    Response.json({singleFile:{size:payload.length,receipt:'only'}}),new Response('x'.repeat(8200))]){
    const relay=createWorker(async(_url,options)=>{
      await new Response(options.body).text();
      return upstream;
    },()=>new TransformStream());
    const result=await relay.fetch(upload(ticket()),base);
    assert.equal(result.status,502);
    assert.equal((await result.json()).singleFile,undefined);
  }
});

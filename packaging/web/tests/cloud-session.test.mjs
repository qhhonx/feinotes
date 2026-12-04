import {strict as assert} from 'node:assert';
import {test} from 'node:test';
import {webcrypto} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {runInNewContext} from 'node:vm';
import {createPrivateTransport} from '../www/cloudkit.js';
import {createCloudSessionVault,sessionScope} from '../www/cloud-session.js';

const scope=sessionScope({containerIdentifier:'iCloud.app.test',environment:'development',zoneName:'private-test'});
const clientId='10000000-0000-4000-8000-000000000001';
const owner='_1234567890abcdef1234567890abcdef';
const endpoint=()=>new URL('https://api.apple-cloudkit.com/test?ckWebAuthToken=sdk-seed');
function fixture(){
  const data=new Map();
  const storage={getItem:key=>data.get(key),setItem:(key,value)=>data.set(key,value),removeItem:key=>data.delete(key)};
  let end=Promise.resolve();
  const locks={request(key,options,run){
    const next=end.then(run??options);
    end=next.catch(()=>{});
    return next;
  }};
  return ()=>createCloudSessionVault(storage,locks,'test-scope');
}
const rotation=token=>new Response('{}',{headers:{'x-apple-cloudkit-session':token}});

test('save only after private owner validation and use the newest rotation in another tab',async()=>{
  const make=fixture();
  const first=make(),second=make();
  const connection=first.connect({scope,clientId,session:'initial'},undefined,()=>true);
  await connection.request(endpoint(),{},async url=>{
    assert.equal(url.searchParams.get('ckWebAuthToken'),'initial');
    return rotation('private-first');
  });
  assert.equal(first.read(),null);
  await assert.rejects(connection.request(new URL('https://example.com/?ckWebAuthToken=x'),{},async()=>{}),/Apple/);
  assert.equal(await connection.remember(owner),true);
  assert.deepEqual(second.read(),{scope,clientId,session:'private-first',owner});
  const restored=second.connect(second.read(),undefined,()=>true);
  let release;
  const delayed=new Promise(resolve=>{release=resolve;});
  const a=connection.request(endpoint(),{},async()=>{await delayed;return rotation('latest');});
  const b=restored.request(endpoint(),{},async url=>{
    assert.equal(url.searchParams.get('ckWebAuthToken'),'latest');
    return new Response('{}');
  });
  release();
  await Promise.all([a,b]);
  assert.equal(first.read().session,'latest');
});

test('logout invalidates queued and late requests and cannot be overwritten',async()=>{
  const make=fixture(),first=make(),second=make();
  const connection=first.connect({scope,clientId,session:'initial'},undefined,()=>true);
  await connection.remember(owner);
  const restored=second.connect(second.read(),undefined,()=>true);
  await assert.rejects(restored.request(endpoint(),{},async()=>{
    first.clear(clientId);
    return rotation('must-not-return');
  }),/已变化/);
  assert.equal(second.read(),null);
  await assert.rejects(connection.request(endpoint(),{},async()=>assert.fail('sent after logout')),/已变化/);
  const replacement='20000000-0000-4000-8000-000000000002';
  await second.connect({scope,clientId:replacement,session:'new'},undefined,()=>true).remember(owner);
  first.clear(clientId);
  assert.equal(second.read().clientId,replacement);
});

test('refuse a restore whose owner changed and keep the session after a retryable failure',async()=>{
  const vault=fixture()();
  await vault.connect({scope,clientId,session:'initial'},undefined,()=>true).remember(owner);
  const restored=vault.connect(vault.read(),undefined,()=>true);
  await assert.rejects(restored.request(endpoint(),{},async()=>{throw new Error('network');}),/network/);
  assert.equal(vault.read().clientId,clientId);
  await assert.rejects(restored.remember('_2234567890abcdef1234567890abcdef'),/不一致/);
  assert.equal(vault.read(),null);
});

test('the official SDK uses the rotated app session in a newly created transport',async()=>{
 const privateConfig={containerIdentifier:'iCloud.app.test',environment:'development',zoneName:'private-test',apiToken:'synthetic'};
 const vault=fixture()();
 const originalFetch=globalThis.fetch;
 const sdkContext={console:{...console,warn(){}},window:{crypto:webcrypto,Blob},crypto:webcrypto,Blob,
  setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),
  clearTimeout,Headers,Request,Response,URL,URLSearchParams,fetch};
 const sdkFile=await readFile(process.env.FEINOTES_CLOUDKIT_SDK_FIXTURE || new URL('../reference/cloudkit.js',import.meta.url),'utf8');
 runInNewContext(sdkFile,sdkContext);
 const connect=entry=>{
  const session=vault.connect(entry,undefined,()=>true);
  const cloud=createPrivateTransport(privateConfig,sdkContext.CloudKit,entry.session,clientId,()=>true,{
   readOnly:true,sessionRequest:session.request,
  });
  return {cloud,session};
 };
 const tokens=[];
 globalThis.fetch=async(url,options)=>{
  assert.equal(url.pathname,'/database/1/iCloud.app.test/development/private/changes/zone');
  assert.equal(url.searchParams.get('clientId'),clientId);
  assert.equal(options.credentials,'omit');
  tokens.push(url.searchParams.get('ckWebAuthToken'));
  return new Response(JSON.stringify({zones:[{
   zoneID:{zoneName:privateConfig.zoneName,ownerRecordName:owner},records:[],syncToken:'verified',
  }]}),{headers:{'content-type':'application/json','x-apple-cloudkit-web-auth-token':'rotated / + session'}});
 };
 try{
  const first=connect({scope,clientId,session:'synthetic / + session'});
  const {owner}=await first.cloud.changes(null,{bootstrap:true,scopes:[]});
  assert.equal(vault.read(),null);
  await first.session.remember(owner);
  const restored=connect(vault.read());
  assert.equal((await restored.cloud.changes(null,{bootstrap:true,scopes:[]})).owner,owner);
  assert.deepEqual(tokens,['synthetic / + session','rotated / + session']);
 }finally{globalThis.fetch=originalFetch;}
});

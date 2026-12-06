import {strict as assert} from 'node:assert';
import {webcrypto} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {runInNewContext} from 'node:vm';
import {test} from 'node:test';
import {CloudTransport,bindAccountContainer,createPrivateTransport,isExpiredSession,parseInvitation} from '../www/cloudkit.js';
import {createPresencePublisher} from '../www/shared-presence.js';
const config={zoneName:'Synthetic-QA'},bytes=new Uint8Array([1,2,3,4]);
test('trial status is a read-only lookup scoped to the authorized account and channel',async()=>{
 const channel='00000000-0000-4000-8000-000000000001';
 const zoneName='FeiCloudAccess-v1-QA-'+channel;
 const timestamp=1_795_191_833_528;
 const owner='_synthetic-trial-owner';
 let result={records:[{recordName:'trial',recordType:'FeiCloudTrial',zoneID:{zoneName,ownerRecordName:owner},
   created:{timestamp,userRecordName:owner},fields:{version:{value:1}}}]};
 const db={fetchRecords:async(ids,options)=>{
   assert.deepEqual(ids,['trial']);
   assert.deepEqual(options,{zoneID:{zoneName},desiredKeys:['version']});
   return result;
 }};
 const cloud=new CloudTransport({zoneName:'QuietLibraryEdits-v4-QA-'+channel},{privateCloudDatabase:db},()=>true);
 cloud.owner=owner;
 assert.equal(await cloud.readTrial(()=>true),timestamp+604_800_000);
 result.records[0].created.userRecordName='_another-account';
 await assert.rejects(()=>cloud.readTrial(()=>true),/无法验证/);
 result={hasErrors:true,errors:[{serverErrorCode:'ZONE_NOT_FOUND'}]};
 assert.equal(await cloud.readTrial(()=>true),null);
 result={hasErrors:true,errors:[{serverErrorCode:'AUTHENTICATION_REQUIRED'}]};
 await assert.rejects(()=>cloud.readTrial(()=>true),{serverErrorCode:'AUTHENTICATION_REQUIRED'});
 let finish;
 db.fetchRecords=()=>new Promise(resolve=>{finish=resolve;});
 let current=true;
 const pending=cloud.readTrial(()=>current);
 current=false;
 finish({records:[]});
 await assert.rejects(pending,/连接已变化/);
});
const b64=b=>Buffer.from(b).toString('base64');
const digest=b64(new Uint8Array(await webcrypto.subtle.digest('SHA-256',bytes)));
const edit={id:'synthetic-edit',note:'synthetic-note',data:b64(bytes)};
let session={apiToken:'public-test-key',ckWebAuthToken:'account-a-session',persist:true};
let boundConfig;const sdk={configure:c=>boundConfig=c.containers[0],getDefaultContainer:()=>({config:boundConfig})};
const bound=bindAccountContainer({getConfig:()=>({apiTokenAuth:session})},sdk);
session.ckWebAuthToken='account-b-session';
assert.equal(bound.config.apiTokenAuth.ckWebAuthToken,'account-a-session');assert.equal(bound.config.apiTokenAuth.persist,false);
assert.throws(()=>bindAccountContainer({getConfig:()=>({})},sdk));
let written=0,lookups=0;
const savedEdit={recordName:edit.id,recordType:'QuietNoteEdit',fields:{note:{value:edit.note},digest:{value:digest}}};
const db={fetchRecordZones:async()=>{lookups++;return {zones:[{zoneID:{zoneName:config.zoneName}}]};},saveRecordZones:async()=>{written++;return {};},saveRecords:async records=>{written++;assert.equal(records[0].fields.digest.value,digest);assert.equal(records[0].fields.digest.type,'BYTES');assert.ok(records[0].fields.update.value instanceof Blob);return {records:[savedEdit]};}};
let allowed=true;const transport=new CloudTransport(config,{privateCloudDatabase:db},()=>allowed);
await transport.ensureZone();await transport.ensureZone();assert.equal(lookups,1);assert.equal(written,0);
assert.equal(await transport.upload(edit),edit.id);assert.equal(written,1);
allowed=false;await assert.rejects(()=>transport.upload(edit));assert.equal(written,1);allowed=true;
db.saveRecords=async()=>{throw {ckErrorCode:'CONFLICT'};};
db.fetchRecords=async(ids,{zoneID,desiredKeys})=>{
 assert.deepEqual(ids,[edit.id]);assert.deepEqual(zoneID,transport.zoneID);assert.deepEqual(desiredKeys,['note','digest']);
 return {records:[savedEdit]};
};
assert.equal(await transport.upload(edit),edit.id);
db.fetchRecords=async()=>({records:[{...savedEdit,fields:{note:{value:'other-account-note'},digest:{value:digest}}}]});
await assert.rejects(()=>transport.upload(edit),/ID 冲突/);
db.saveRecords=async()=>({records:[{recordName:edit.id,recordChangeTag:'only-metadata'}]});
db.fetchRecords=async()=>({records:[savedEdit]});
assert.equal(await transport.upload(edit),edit.id);
db.saveRecords=async()=>({records:[]});
db.fetchRecords=async()=>({records:[]});
await assert.rejects(()=>transport.upload(edit),/尚未确认/);
db.fetchRecords=async()=>({records:[{...savedEdit,zoneID:{zoneName:'Different-zone'}}]});
await assert.rejects(()=>transport.upload(edit),/归属不符/);
db.saveRecords=async()=>({records:[{...savedEdit,recordName:'other-edit'}]});
db.fetchRecords=async()=>assert.fail('explicit mismatches may not be acknowledged');
await assert.rejects(()=>transport.upload(edit),/ID 冲突/);
db.saveRecords=async()=>({records:[]});
db.fetchRecords=async()=>{allowed=false;return {records:[savedEdit]};};
await assert.rejects(()=>transport.upload(edit),/账号已变化/);allowed=true;
const record={recordName:edit.id,recordType:'QuietNoteEdit',fields:{note:{value:edit.note},digest:{value:digest},update:{value:{downloadURL:'https://cvws.icloud-content.com.cn/${f}'}}}};
const originalFetch=globalThis.fetch;
try{
 globalThis.fetch=async url=>{assert.equal(new URL(url).hostname,'cvws.icloud-content.com.cn');return new Response(bytes);};
 const cursors=[];db.fetchRecordZoneChanges=async options=>{cursors.push(options[0].syncToken);if(cursors.length===1)throw {ckErrorCode:'CHANGE_TOKEN_EXPIRED'};return {zones:[{records:[record],syncToken:'next',moreComing:false}]};};
 const page=await transport.changes('expired');assert.deepEqual(cursors,['expired',undefined]);assert.equal(page.edits[0].data,edit.data);assert.equal(page.cursor,'next');
 db.fetchRecordZoneChanges=async()=>({zones:[{records:[{recordName:'FeiNotes-retention-v1'}, {recordName:'retired-edit',deleted:true}, record],syncToken:'compacted',moreComing:true}]});
 const compacted=await transport.changes('next');
 assert.deepEqual(compacted.edits,[edit]);assert.equal(compacted.cursor,'compacted');assert.equal(compacted.more,true);
 db.fetchRecordZoneChanges=async()=>({zones:[{records:[{recordName:'retired-edit',deleted:true}],syncToken:'deletions'}]});
 const deletions=await transport.changes('compacted');
 assert.deepEqual(deletions.edits,[]);assert.equal(deletions.cursor,'deletions');
 db.fetchRecordZoneChanges=async()=>({zones:[{records:[{...record,zoneID:{zoneName:'Different-zone'}}]}]});
 await assert.rejects(()=>transport.changes('next'),/其它私有记录区的记录/);
 record.fields.digest.value='corrupt';await assert.rejects(()=>transport.download(record),/校验失败/);
 await assert.rejects(()=>transport.download({deleted:true}),/被移除/);
 db.fetchRecordZoneChanges=async()=>({hasErrors:true,errors:[{ckErrorCode:'ACCESS_DENIED'}]});await assert.rejects(()=>transport.changes(null),e=>e.ckErrorCode==='ACCESS_DENIED');
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: upload acknowledgements validate record, scope and digest; uncertain receipts need readback and account changes cancel upload');
console.log('PASS: account-bound sessions, idempotent replay, digest verification, cursor expiry, CloudKit cleanup pages and permission errors');

test('catalogue scans skip bodies and a selected document can load from multiple pages',async()=>{
 const catalogue='00000000-0000-0000-0000-000000000001';
 const selected='7e78be41-2c52-475b-a328-01ea40480db6';
 const untouched='f2504570-ad35-4e38-987c-ab9b0be24d9b';
 const fromScope=(name,note)=>({recordName:name,fields:{note:{value:note},digest:{value:digest}}});
 const cursors=[],downloaded=[];
 const transport=new CloudTransport(config,{privateCloudDatabase:{
  async fetchRecordZoneChanges([{syncToken}]){
   cursors.push(syncToken??null);
   return {zones:[syncToken?{records:[fromScope('unopened',untouched),fromScope('selected-update',selected)],syncToken:'done'}:
    {records:[fromScope('directory',catalogue),fromScope('selected-base',selected)],syncToken:'continue',moreComing:true}]};
  }
 }},()=>true);
 transport.download=async record=>{downloaded.push(record.recordName);return record.recordName;};
 assert.deepEqual((await transport.changes(null,{scopes:[catalogue]})).edits,['directory']);
 assert.deepEqual((await transport.changes('continue',{scopes:[catalogue]})).edits,[]);
 assert.deepEqual(await transport.readDocumentScope(selected,()=>true),['selected-base','selected-update']);
 const saved=Buffer.from(digest,'base64').toString('hex');
 assert.deepEqual(await transport.readDocumentScope(selected,()=>true,{'selected-base':saved,'selected-update':saved}),[]);
 assert.deepEqual(cursors,[null,'continue','done','done']);
 assert.deepEqual(downloaded,['directory','selected-base','selected-update']);
});

test('an indexed read reconciles cleanup and new edits, and recovers from expired tokens',async()=>{
 const note='7e78be41-2c52-475b-a328-01ea40480db6',directory='00000000-0000-0000-0000-000000000001';
 const record=recordName=>({recordName,fields:{note:{value:note},digest:{value:digest}}});
 let expired=false;
 const requests=[];
 const db={async fetchRecordZoneChanges([{syncToken}]){
   requests.push(syncToken??null);
   if(expired&&syncToken)throw {ckErrorCode:'CHANGE_TOKEN_EXPIRED'};
   const records=syncToken?[{recordName:'old',deleted:true},record('new')]:[record(expired?'fresh':'old')];
   return {zones:[{records,syncToken:'tail'}]};
 }};
 const transport=new CloudTransport(config,{privateCloudDatabase:db},()=>true);
 transport.download=async r=>r.recordName;
 await transport.changes(null,{scopes:[directory]});
 assert.deepEqual(await transport.readDocumentScope(note,()=>true),['new']);
 expired=true;
 assert.deepEqual(await transport.readDocumentScope(note,()=>true),['fresh']);
 assert.deepEqual(requests,[null,'tail','tail',null]);
});

test('discard old CloudKit responses after reconnect and verify a lost upload receipt on retry', async()=>{
  let connected=true;
  const current=()=>connected;
  const privateCloudDatabase={
    async fetchRecordZones(){connected=false;throw {ckErrorCode:'ZONE_NOT_FOUND'};},
    async saveRecordZones(){assert.fail('an invalidated lookup must not create a zone');},
    async saveRecords(){connected=false;throw {ckErrorCode:'CONFLICT'};},
    async fetchRecords(){assert.fail('an invalidated upload must not start readback');},
  };
  const previous=new CloudTransport(config,{privateCloudDatabase},()=>true);
  await assert.rejects(()=>previous.ensureZone(current),/连接已变化/);
  connected=true;
  await assert.rejects(()=>previous.upload(edit,current),/连接已变化/);
  connected=true;
  let lookups=0;
  privateCloudDatabase.fetchRecords=async()=>{lookups++;return {records:[savedEdit]};};
  privateCloudDatabase.saveRecords=async()=>{throw {ckErrorCode:'CONFLICT'};};
  assert.equal(await previous.upload(edit,current),edit.id);
  assert.equal(lookups,1);
  let downloads=0;
  privateCloudDatabase.fetchRecordZoneChanges=async()=>{
    downloads++;
    connected=false;
    throw {ckErrorCode:'CHANGE_TOKEN_EXPIRED'};
  };
  await assert.rejects(()=>previous.changes('previous',{current}),/连接已变化/);
  assert.equal(downloads,1);
});

const stalled=new CloudTransport(config,{privateCloudDatabase:{fetchRecordZones:()=>new Promise(()=>{})}},()=>true,5);
await assert.rejects(()=>stalled.ensureZone(),/请求超时/);
console.log('PASS: a stalled CloudKit request times out instead of leaving sync busy forever');

const privateConfig={...config,containerIdentifier:'iCloud.app.test',environment:'development',apiToken:'test-api'};
const privateOwner='_1234567890abcdef1234567890abcdef';
let options,configured;
const requests=[];
const privateSDK={
 configure(value){configured=value;},
 getContainer(id){
  assert.equal(id,privateConfig.containerIdentifier);
  return {privateCloudDatabase:{fetchRecordZoneChanges:async ([params])=>{
   options=params;
   await configured.services.fetch('https://api.apple-cloudkit.com/database/1/iCloud.app.test/development/private/changes/zone?ckWebAuthToken=session',{method:'POST'});
   return {zones:[{zoneID:{zoneName:config.zoneName,ownerRecordName:privateOwner},records:[],syncToken:'next',moreComing:false}]};
  }}};
 },
};
globalThis.fetch=async (url,init)=>{requests.push({url,init});return new Response('{}');};
try{
 const sessionTransport=createPrivateTransport(privateConfig,privateSDK,'session','same-client',()=>true);
 const initial=await sessionTransport.changes(null,{bootstrap:true});
 assert.equal(initial.owner,privateOwner);
 assert.equal(requests.length,1);
 assert.equal(requests[0].url.pathname,'/database/1/iCloud.app.test/development/private/changes/zone');
 assert.equal(requests[0].url.searchParams.get('clientId'),'same-client');
 assert.equal(requests[0].init.credentials,'omit');
 assert.equal(configured.containers[0].apiTokenAuth.persist,false);
 assert.equal(options.resultsLimit,200);
 assert.throws(()=>configured.services.fetch('https://api.apple-cloudkit.com/database/1/iCloud.app.test/development/public/users/current?ckWebAuthToken=session',{}),/超出私有文档库范围/);
 assert.throws(()=>configured.services.fetch('https://wrong.invalid/?ckWebAuthToken=session',{}),/超出私有文档库范围/);
 const paths=[];
 sessionTransport.db.fetchRecordZoneChanges=async()=>{
  paths.push('changes');
  return {zones:[{zoneID:{zoneName:config.zoneName},records:[],syncToken:'next'}]};
 };
 sessionTransport.db.fetchRecordZones=async options=>{
  paths.push('zones');
  assert.deepEqual(options,[{zoneName:config.zoneName}]);
  return {zones:[{zoneID:{zoneName:config.zoneName,ownerRecordName:privateOwner}}]};
 };
 const fallback=await sessionTransport.changes(null,{bootstrap:true});
 assert.equal(fallback.owner,privateOwner);
 assert.equal(fallback.cursor,'next');
 assert.deepEqual(paths,['changes','zones']);
 sessionTransport.db.fetchRecordZones=async()=>({zones:[{zoneID:{zoneName:'Other',ownerRecordName:privateOwner}}]});
 await assert.rejects(()=>sessionTransport.changes(null,{bootstrap:true}),/Missing private zone owner/);
 sessionTransport.db.fetchRecordZoneChanges=async()=>({zones:[{zoneID:{zoneName:config.zoneName,ownerRecordName:'_abcdefabcdefabcdefabcdefabcdefab'},records:[]}]});
 await assert.rejects(()=>sessionTransport.changes('next'),/其它账号/);
 assert.equal(isExpiredSession({ckErrorCode:'AUTHENTICATION_REQUIRED'}),true);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: private-first bootstrap, no identity call, stable client ID and zone owner isolation');

test('the read-only preview rejects CloudKit writes even when write features are requested', async()=>{
 const root='https://api.apple-cloudkit.com/database/1/iCloud.app.test/development/';
 const writes=['private/zones/modify','private/records/modify','private/assets/upload',
  'shared/records/modify','public/records/accept'];
 const missing={serverErrorCode:'ZONE_NOT_FOUND'};
 let send;
 let writesToSdk=0;
 const sdk={
  configure(options){send=options.services.fetch;},
  getContainer(){return {privateCloudDatabase:{
   fetchRecordZoneChanges:async()=>({hasErrors:true,errors:[missing]}),
   fetchRecordZones:async()=>({hasErrors:true,errors:[missing]}),
   saveRecordZones:async()=>{writesToSdk++;},
  }};},
 };
 const readOnly=createPrivateTransport(privateConfig,sdk,'session','same-client',()=>true,{
  readOnly:true,readShared:true,previewInvitations:true,allowInvitationAcceptance:true,
  previewLeaveShares:true,previewPresence:true,previewPresenceWrites:true,previewSharedWrites:true,
 });
 assert.equal(readOnly.writeShare,undefined);
 assert.equal(readOnly.leaveShare,undefined);
 assert.equal(readOnly.presenceWriter,undefined);
 for(const action of writes)
  assert.throws(()=>send(root+action,{method:'POST',body:'{}'}),/只允许读取/);
 assert.throws(()=>send('https://cws.icloud-content.com.cn/singleFileUpload',{method:'POST',body:new Blob([])}),/只允许读取/);
 await assert.rejects(()=>readOnly.changes(null,{bootstrap:true}),missing);
 await assert.rejects(()=>readOnly.ensureZone(),missing);
 await assert.rejects(()=>readOnly.upload(edit),/只允许读取/);
 assert.equal(writesToSdk,0);
 const fetched=[];
 globalThis.fetch=async url=>{fetched.push(url.pathname);return new Response('{}');};
 try{
  await send(root+'private/changes/zone',{method:'POST',body:'{}'});
  await send(root+'shared/zones/list',{method:'GET'});
  assert.equal(fetched.length,2);
 }finally{globalThis.fetch=originalFetch;}
});

const sharedRoot='https://api.apple-cloudkit.com/database/1/iCloud.app.test/development/shared/';
const zoneId='12345678-1234-4321-9876-abcdef012345';
const sharedZone=(kind,owner=privateOwner)=>({zoneID:{zoneName:`QuietShared${kind}-v1-${zoneId}`,ownerRecordName:owner}});
let sharedFetch,stillSignedIn=true,departOnResponse=false;
const sharedSDK={
 configure(value){sharedFetch=value.services.fetch;},
 getContainer(){return {sharedCloudDatabase:{async fetchAllRecordZones(){
  await sharedFetch(sharedRoot+'zones/list?ckWebAuthToken=test-session',{method:'GET'});
  if(departOnResponse)stillSignedIn=false;
  return {zones:[sharedZone('Note'),sharedZone('Note'),sharedZone('Folder'),sharedZone('Folder','_defaultOwner'),sharedZone('Other')]};
 }}};},
};
try{
 globalThis.fetch=async (url,options)=>{
  assert.equal(url.href,sharedRoot+'zones/list?ckWebAuthToken=test-session&clientId=same-client');
  assert.equal(options.cache,'no-store');assert.equal(options.credentials,'omit');
  return new Response('{}');
 };
 const ordinary=createPrivateTransport(privateConfig,sharedSDK,'test-session','same-client',()=>true);
 assert.equal(ordinary.inspectSharedZones,undefined);
 assert.throws(()=>sharedFetch(sharedRoot+'zones/list?ckWebAuthToken=test-session',{}),/超出私有文档库范围/);
 const production=createPrivateTransport({...privateConfig,environment:'production'},sharedSDK,'test-session','same-client',()=>true,{checkShared:true});
 assert.equal(production.inspectSharedZones,undefined);
 const probe=createPrivateTransport(privateConfig,sharedSDK,'test-session','same-client',()=>stillSignedIn,{checkShared:true});
 assert.deepEqual(await probe.inspectSharedZones(),{documents:1,folders:1});
 for(const [endpoint,method] of [['zones/list','POST'],['zones/modify','POST'],['records/lookup','POST'],['changes/zone','POST']]){
  assert.throws(()=>sharedFetch(sharedRoot+endpoint+'?ckWebAuthToken=test-session',{method}),/超出私有文档库范围/);
 }
 assert.throws(()=>sharedFetch(sharedRoot.replace('api.apple-cloudkit.com','other.example')+'zones/list?ckWebAuthToken=test-session',{method:'GET'}),/超出私有文档库范围/);
 departOnResponse=true;
 await assert.rejects(()=>probe.inspectSharedZones(),/账号已变化/);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: opt-in shared zone metadata, Development restriction, read-only path allowlist and stale account rejection');

// Run the unmodified Apple SDK against stubbed HTTP to verify the route and
// request body that the SDK actually emits for a participant-owned zone.
const sdkContext={console:{...console,warn(){}},window:{crypto:webcrypto,Blob},crypto:webcrypto,Blob,
 setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),
 clearTimeout,Headers,Request,Response,URL,URLSearchParams,fetch};
const sdkFile=await readFile(process.env.FEINOTES_CLOUDKIT_SDK_FIXTURE || new URL('../reference/cloudkit.js',import.meta.url),'utf8');
runInNewContext(sdkFile,sdkContext);
const participantZone=sharedZone('Note','_differentOwner').zoneID;
const otherZone={...participantZone,ownerRecordName:'_unlistedOwner'};
const validRecord={...record,zoneID:participantZone,fields:{...record.fields,note:{value:zoneId},digest:{value:digest}}};
function json(value){return new Response(JSON.stringify(value),{headers:{'content-type':'application/json'}});}
try{
 const zone={zoneID:{zoneName:config.zoneName,ownerRecordName:privateOwner}};
 let exists=false,authorized=true,concurrentCreate=false;
 const cases=[];
 globalThis.fetch=async(url,options)=>{
  assert.equal(url.searchParams.get('clientId'),'first-library');
  assert.equal(url.searchParams.get('ckWebAuthToken'),'first-library-session');
  assert.equal(options.method,'POST');
  const body=JSON.parse(options.body);
  const endpoint=url.pathname.split('/private/')[1];
  cases.push(endpoint);
  const missing={zoneID:{zoneName:config.zoneName},serverErrorCode:'ZONE_NOT_FOUND'};
  if(endpoint==='changes/zone'){
   assert.equal(body.zones[0].zoneID.zoneName,config.zoneName);
   if(!authorized)return new Response(JSON.stringify({serverErrorCode:'AUTHENTICATION_REQUIRED'}),{
    status:421,headers:{'content-type':'application/json'},
   });
   return json({zones:[exists?{...zone,records:[],syncToken:'fresh'}:missing]});
  }
  if(endpoint==='zones/lookup'){
   assert.deepEqual(body.zones,[{zoneName:config.zoneName}]);
   return json({zones:[exists?zone:missing]});
  }
  assert.equal(endpoint,'zones/modify');
  assert.deepEqual(body.operations,[{operationType:'create',zone:{zoneID:{zoneName:config.zoneName}}}]);
  exists=true;
  return json({zones:[concurrentCreate?{...zone,serverErrorCode:'EXISTS'}:zone]});
 };
 const firstLibrary=()=>createPrivateTransport(privateConfig,sdkContext.CloudKit,'first-library-session','first-library',()=>true);
 const initial=await firstLibrary().changes(null,{bootstrap:true});
 assert.deepEqual(initial,{owner:privateOwner,edits:[],cursor:'fresh',more:false});
 assert.deepEqual(cases.splice(0),['changes/zone','zones/lookup','zones/modify','changes/zone']);
 assert.equal((await firstLibrary().changes(null,{bootstrap:true})).owner,privateOwner);
 assert.deepEqual(cases.splice(0),['changes/zone']);
 exists=false;
 concurrentCreate=true;
 assert.equal((await firstLibrary().changes(null,{bootstrap:true})).owner,privateOwner);
 assert.deepEqual(cases.splice(0),['changes/zone','zones/lookup','zones/modify','zones/lookup','changes/zone']);
 authorized=false;
 await assert.rejects(()=>firstLibrary().changes(null,{bootstrap:true}),isExpiredSession);
 assert.deepEqual(cases.splice(0),['changes/zone']);
 authorized=true;
 exists=false;
 await assert.rejects(()=>firstLibrary().changes(null),error=>error.ckErrorCode==='ZONE_NOT_FOUND');
 assert.deepEqual(cases,['changes/zone']);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: first-time private library, concurrent zone creation, and no writes on existing or unauthenticated accounts through the Apple SDK');
try{
 let pages=0,assets=0,crossZone=false,memberLookups=0,removed=false,active=true,extraZone=false;
 globalThis.fetch=async(url,options)=>{
  if(url.pathname.endsWith('/private/changes/zone'))return json({zones:[{
   zoneID:{zoneName:privateConfig.zoneName,ownerRecordName:privateOwner},records:[],syncToken:'private-ready',
  }]});
  assert.equal(options.cache,'no-store');
  assert.equal(options.credentials,'omit');
  if(url.hostname==='cvws.icloud-content.com.cn'){
   assert.equal(url.search,'');
   assets++;
   return new Response(bytes);
  }
  assert.equal(url.host,'api.apple-cloudkit.com');
  assert.equal(url.searchParams.get('clientId'),'participant');
  if(url.pathname.endsWith('/zones/list'))return json({zones:[
   ...(removed?[]:[{zoneID:participantZone}]),...(extraZone?[{zoneID:otherZone}]:[]),
  ]});
  if(url.pathname.endsWith('/shared/records/lookup')){
   memberLookups++;
   assert.equal(options.method,'POST');
   const query=JSON.parse(options.body);
   assert.deepEqual(query.zoneID,participantZone);
   assert.equal(query.records.length,1);
   assert.equal(query.records[0].recordName,'cloudkit.zoneshare');
   return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:participantZone,fields:{},participants:[
    {type:'OWNER',permission:'READ_WRITE',acceptanceStatus:'ACCEPTED',userIdentity:{nameComponents:{givenName:'Fixture owner'}}},
    {type:'USER',permission:'READ_ONLY',acceptanceStatus:'ACCEPTED',userIdentity:{userRecordName:privateOwner,lookupInfo:{emailAddress:'unused@example.com'}}},
    {type:'USER',permission:'READ_WRITE',acceptanceStatus:'REMOVED'},
   ]}]});
  }
  assert.ok(url.pathname.endsWith('/shared/changes/zone'));
  assert.equal(options.method,'POST');
  assert.deepEqual(JSON.parse(options.body).zones[0].zoneID,participantZone);
  if(crossZone)return json({zones:[{zoneID:otherZone,records:[validRecord]}]});
  if(++pages===1){
   assert.equal(JSON.parse(options.body).zones[0].syncToken,undefined);
   return json({zones:[{zoneID:participantZone,syncToken:'two',moreComing:true,records:[
    {recordType:'cloudkit.share'},{recordType:'QuietPresence'},{recordName:'FeiNotes-retention-v1'},validRecord,
   ]}]});
  }
  assert.equal(JSON.parse(options.body).zones[0].syncToken,'two');
  return json({zones:[{zoneID:participantZone,records:[{deleted:true}],moreComing:false}]});
 };
 const shareTransport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','participant',()=>active,
  {readShared:true,previewInvitations:true});
 const read=await shareTransport.readAcceptedShares();
 assert.equal(read.failed,0);
 assert.equal(read.rooms.length,1);
 assert.equal(read.rooms[0].owner,participantZone.ownerRecordName);
 assert.equal(read.rooms[0].edits[0].data,edit.data);
 assert.equal(pages,2);
 assert.equal(assets,1);
 assert.deepEqual(await shareTransport.acceptedShareScopes(),[{owner:participantZone.ownerRecordName,root:zoneId,folder:false}]);
 const scope={owner:participantZone.ownerRecordName,root:zoneId,folder:false};
 assert.deepEqual(structuredClone(await shareTransport.readShareMembers(scope,privateOwner)),[
  {name:'Fixture owner',self:false,owner:true,permission:'write',status:'accepted'},
  {name:'',self:true,owner:false,permission:'read',status:'accepted'},
 ]);
 await assert.rejects(()=>shareTransport.readShareMembers({...scope,owner:otherZone.ownerRecordName},privateOwner),/共享访问已变更/);
 removed=true;
 assert.deepEqual(await shareTransport.acceptedShareScopes(),[]);
 await assert.rejects(()=>shareTransport.readShareMembers(scope,privateOwner),/共享访问已变更/);
 assert.equal(memberLookups,1);
 removed=false;
 crossZone=true;
 assert.deepEqual(await shareTransport.readAcceptedShares(),{rooms:[],failed:1});
 assert.equal(assets,1,'Incorrect zone must be rejected before downloading content');
 active=false;
 await assert.rejects(()=>shareTransport.readShareMembers(scope,privateOwner),/共享访问已变更/);
 active=true;crossZone=false;extraZone=true;pages=0;
 const inviteTransport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','participant',()=>active,
  {readShared:true,previewInvitations:true,lazyBodies:true});
 await inviteTransport.changes(null);
 await assert.rejects(()=>inviteTransport.readInvitedShare(scope,'other-account'),/共享访问已变更/);
 assert.equal(assets,1,'An account mismatch must not download the invited document');
 const invited=await inviteTransport.readInvitedShare(scope,privateOwner);
 assert.equal(invited.owner,participantZone.ownerRecordName);
 assert.equal(invited.edits[0].data,edit.data);
 assert.equal(pages,2);
 assert.equal(assets,2);
 removed=true;
 await assert.rejects(()=>inviteTransport.readInvitedShare(scope,privateOwner),/共享访问已变更/);
 assert.equal(pages,2,'A same-ID share owned by another account cannot replace the revoked invitation');
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: Apple SDK shared reads retain the owner, paginate, verify attachments, and open only the invited zone');

{
 const retired={...validRecord,recordName:'retired',fields:{...validRecord.fields,
  update:{value:{downloadURL:'https://cvws.icloud-content.com.cn/retired'}}}};
 const checkpoint={...validRecord,recordName:'checkpoint'};
 const scenarios=[
  {responses:[{records:[retired],syncToken:'old',moreComing:true},
   {records:[{recordName:'retired',deleted:true},checkpoint,checkpoint]}],cursors:[undefined,'old'],survives:true},
  {responses:[{records:[retired],syncToken:'old',moreComing:true},{serverErrorCode:'CHANGE_TOKEN_EXPIRED'},
   {records:[checkpoint]}],cursors:[undefined,'old',undefined],survives:true},
  {responses:[{records:[retired],syncToken:'old',moreComing:true},{serverErrorCode:'CHANGE_TOKEN_EXPIRED'},
   {records:[checkpoint],syncToken:'new',moreComing:true},{serverErrorCode:'CHANGE_TOKEN_EXPIRED'}],
   cursors:[undefined,'old',undefined,'new'],survives:false},
 ];
 try{
  for(const {responses,cursors,survives} of scenarios){
   const asked=[],assets=[];
   globalThis.fetch=async (url,options)=>{
    if(url.hostname==='cvws.icloud-content.com.cn'){
     assets.push(url.pathname);
     return url.pathname==='/retired'?new Response(null,{status:404}):new Response(bytes);
    }
    if(url.pathname.endsWith('/zones/list'))return json({zones:[{zoneID:participantZone}]});
    assert.ok(url.pathname.endsWith('/shared/changes/zone'));
    assert.equal(options.method,'POST');
    const query=JSON.parse(options.body).zones[0];
    assert.deepEqual(query.zoneID,participantZone);
    const response=responses[asked.length];
    asked.push(query.syncToken);
    assert.ok(response,'Unexpected inventory request');
    return json({zones:[{zoneID:participantZone,...response}]});
   };
   const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','participant',()=>true,{readShared:true});
   const result=await transport.readAcceptedShares();
   assert.deepEqual(asked,cursors);
   assert.deepEqual(assets,survives?['/update.bin']:[]);
   assert.equal(result.failed,survives?0:1);
   assert.equal(result.rooms.length,survives?1:0);
   if(survives)assert.deepEqual(result.rooms[0].edits,[{...edit,id:'checkpoint',note:zoneId}]);
  }
 }finally{globalThis.fetch=originalFetch;}
}
console.log('PASS: Apple SDK shared pull downloads only surviving records and restarts an expired inventory once');

try{
 const room={owner:participantZone.ownerRecordName,root:zoneId,folder:false};
 const opened=sharedZone('Note','_additionalOwner').zoneID;
 const traffic=[];
 let changed=false,expired=false,removed=false;
 let assetFetches=0;
 const content={...validRecord,recordName:'current-edit'};
 globalThis.fetch=async(url,options)=>{
  if(url.hostname==='cvws.icloud-content.com.cn'){
   assetFetches++;
   assert.equal(options.credentials,'omit');
   return new Response(bytes);
  }
  if(url.pathname.endsWith('/zones/list'))return json({zones:[{zoneID:opened},...(!removed?[{zoneID:participantZone}]:[])]});
  assert.ok(url.pathname.endsWith('/shared/changes/zone'));
  const query=JSON.parse(options.body).zones[0];
  traffic.push(query);
  const zoneID=query.zoneID;
  if(zoneID.ownerRecordName===opened.ownerRecordName)return json({zones:[{zoneID,records:[],syncToken:'unrelated'}]});
  if(query.syncToken&&expired)return json({zones:[{zoneID,serverErrorCode:'CHANGE_TOKEN_EXPIRED'}]});
  const note=changed?{...content,recordName:'remote-edit'}:content;
  const records=query.syncToken&&!changed?[{recordName:'heartbeat',recordType:'QuietPresence'}]:[note];
  return json({zones:[{zoneID,records,syncToken:query.syncToken&&!changed?'heartbeat':'seed'}]});
 };
 const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','participant',()=>true,{readShared:true});
 await assert.rejects(()=>transport.readUpdatedShare(room,privateOwner),/共享访问已变更/);
 await transport.readAcceptedShares();
 assert.equal(assetFetches,1);
 traffic.length=0;
 assert.equal(await transport.readUpdatedShare(room,privateOwner),null);
 assert.deepEqual(traffic.map(({zoneID,syncToken,desiredKeys})=>({zoneID,syncToken,desiredKeys})),
  [{zoneID:participantZone,syncToken:'seed',desiredKeys:['note']}]);
 assert.equal(assetFetches,1,'A heartbeat must not download document assets');
 traffic.length=0;
 changed=true;
 assert.equal((await transport.readUpdatedShare(room,privateOwner)).edits[0].id,'remote-edit');
 assert.deepEqual(traffic.map(query=>query.syncToken),['heartbeat',undefined]);
 assert.ok(traffic.every(query=>query.zoneID.ownerRecordName===participantZone.ownerRecordName));
 assert.equal(assetFetches,2);
 traffic.length=0;
 expired=true;
 assert.equal((await transport.readUpdatedShare(room,privateOwner)).edits[0].id,'remote-edit');
 assert.deepEqual(traffic.map(query=>query.syncToken),['seed',undefined]);
 traffic.length=0;
 removed=true;
 await transport.acceptedShareScopes();
 await assert.rejects(()=>transport.readUpdatedShare(room,privateOwner),/共享访问已变更/);
 assert.equal(traffic.length,0);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: Apple SDK checks only the open share; heartbeats avoid attachment downloads, changes reload that room, and revoked access cancels reads');

// An owner can change access while the document is open, without saving its body.
try {
 let permission='READ_ONLY',bodyFetches=0,scopeReads=0;
 const zone=participantZone;
 const scope={owner:zone.ownerRecordName,root:zoneId,folder:false};
 const nativeGeneration='3BFCF25B-16E6-43AB-A467-B7A09021E102';
 const fence={recordName:'FeiNotes-retention-v1',recordType:'QuietNoteEdit',fields:{note:{value:nativeGeneration}}};
 globalThis.fetch=async(url,options)=>{
  const path=url.pathname;
  if(url.hostname==='cvws.icloud-content.com.cn'){bodyFetches++;return new Response(bytes);}
  if(path.endsWith('/private/changes/zone'))return json({zones:[{zoneID:{zoneName:privateConfig.zoneName,ownerRecordName:privateOwner},records:[],syncToken:'private'}]});
  if(path.endsWith('/zones/list'))return json({zones:[{zoneID:zone}]});
  if(path.endsWith('/records/lookup')){
   scopeReads++;
   return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:zone,fields:{'cloudkit.title':{value:'Synthetic'}},
    participants:[{permission,acceptanceStatus:'ACCEPTED',userIdentity:{userRecordName:privateOwner}}]}]});
  }
  const query=JSON.parse(options.body).zones[0];
  assert.deepEqual(query.zoneID,zone);
  return json({zones:[{zoneID:zone,records:query.syncToken?[]:[validRecord,fence],syncToken:'unchanged'}]});
 };
 const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','participant',()=>true,
  {readShared:true,previewSharedWrites:true,lazyBodies:true});
 await transport.changes(null);
 const first=(await transport.readAcceptedShares()).rooms[0];
 assert.equal(first.editable,false);
 assert.equal(bodyFetches,0,'Only the share directory is loaded on entry');
 const opened=await transport.readSharedDocument(scope,zoneId,privateOwner,()=>true);
 assert.equal(opened.editable,false);
 assert.equal(bodyFetches,1);
 assert.equal(await transport.readUpdatedShare(scope,privateOwner,zoneId),null);
 permission='READ_WRITE';
 const promoted=await transport.readUpdatedShare(scope,privateOwner,zoneId);
 assert.equal(promoted.editable,true);
 assert.equal(promoted.roleOnly,true);
 assert.equal(promoted.generation,nativeGeneration,'The exact native generation must be preserved for writes');
 permission='READ_ONLY';
 const demoted=await transport.readUpdatedShare(scope,privateOwner,zoneId);
 assert.equal(demoted.editable,false);
 assert.equal(demoted.roleOnly,true);
 assert.equal(bodyFetches,1,'Permission-only refresh must reuse the open body');
 assert.ok(scopeReads>=3);
} finally { globalThis.fetch=originalFetch; }
console.log('PASS: An unchanged open share applies role changes without reopening or redownloading its document');

try{
 const scope={owner:participantZone.ownerRecordName,root:zoneId,folder:false};
 const editor='_verifiedEditor';
 const guest='_readOnlyGuest';
 const stamp=Date.now();
 const anchor='{"block":1311768467463790321,"cursor":"YQ=="}';
 const data=note=>Buffer.from(`{"note":${JSON.stringify(note)},"anchor":${anchor},"head":${anchor}}`).toString('base64');
 const activity=(recordName,author,note=zoneId,modified=author,when=stamp)=>({
  recordName,recordType:'QuietPresence',zoneID:participantZone,
  created:{userRecordName:author,timestamp:when},modified:{userRecordName:modified,timestamp:when},
  fields:{state:{type:'BYTES',value:data(note)},name:{type:'STRING',value:recordName==='1'?'Mac':'Unverified device label'}}
 });
 let memberPermission='READ_WRITE',live=true,zones=true,crossZone=false,heartbeat=false,changes=0;
 globalThis.fetch=async(url,options)=>{
  assert.equal(url.host,'api.apple-cloudkit.com');
  assert.equal(options.credentials,'omit');
  if(url.pathname.endsWith('/shared/zones/list'))return json({zones:zones?[{zoneID:participantZone}]:[]});
  const payload=JSON.parse(options.body);
  if(url.pathname.endsWith('/shared/records/lookup')){
   assert.deepEqual(payload.zoneID,participantZone);
   assert.equal(payload.records[0].recordName,'cloudkit.zoneshare');
   return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:participantZone,
    participants:[
     {type:'USER',permission:memberPermission,acceptanceStatus:'ACCEPTED',userIdentity:{userRecordName:editor,nameComponents:{givenName:'林夏'}}},
     {type:'USER',permission:'READ_ONLY',acceptanceStatus:'ACCEPTED',userIdentity:{userRecordName:guest,nameComponents:{givenName:'只读访客'}}},
    ]}]});
  }
  assert.ok(url.pathname.endsWith('/shared/changes/zone'));
  const query=payload.zones[0];
  assert.deepEqual(query.zoneID,participantZone);
  assert.deepEqual(query.desiredKeys,['state','name']);
  assert.deepEqual(query.desiredRecordTypes,['QuietPresence']);
  assert.equal(query.syncToken,changes?'collaborators':undefined);
  const records=changes++?(heartbeat?[activity('1',editor)]:[]):[
   activity('1',editor),activity('2',editor),activity('3',guest),activity('4',privateOwner),
   activity('5',editor,'other-document'),activity('6',editor,zoneId,guest),
   activity('7',editor,zoneId,editor,stamp-25_000),activity('18446744073709551616',editor),
  ];
  return json({zones:[{zoneID:crossZone?otherZone:participantZone,syncToken:'collaborators',records}]});
 };
 const sdkTransport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','presence',()=>true,{readShared:true,previewPresence:true});
 assert.equal(sdkTransport.presenceReader({scope,note:zoneId},privateOwner,()=>true),null);
 await sdkTransport.acceptedShareScopes();
 assert.equal(sdkTransport.presenceReader({scope,note:'other-doc'},privateOwner,()=>true),null);
 const reader=sdkTransport.presenceReader({scope,note:zoneId},privateOwner,()=>live);
 assert.deepEqual(await reader.refresh(),[{name:'林夏',alias:1,selections:[data(zoneId),data(zoneId)],devices:['Mac',null]}]);
 memberPermission='READ_ONLY';
 assert.deepEqual(await reader.refresh(),[]);
 memberPermission='READ_WRITE';
 assert.deepEqual(await reader.refresh(),[]);
 heartbeat=true;
 assert.deepEqual(await reader.refresh(),[{name:'林夏',alias:1,selections:[data(zoneId)],devices:['Mac']}]);
 crossZone=true;
 await assert.rejects(()=>reader.refresh(),/其它共享记录区/);
 assert.deepEqual(reader.visible(),[]);
 live=false;
 assert.deepEqual(await reader.refresh(),[]);
 zones=false;
 await sdkTransport.acceptedShareScopes();
 assert.equal(sdkTransport.presenceReader({scope,note:zoneId},privateOwner,()=>true),null);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: Apple SDK presence verifies zone, member, freshness, and account; only platform device labels reach the editor');

try{
 let editing=true, signedIn=true, permission='READ_WRITE', acceptance='ACCEPTED', blurOnLookup=false;
 const updates=[];
 const activeState=b64(Buffer.from(JSON.stringify({note:zoneId,anchor:null,head:null})));
 const synthScope={owner:participantZone.ownerRecordName,root:zoneId,folder:false};
 const ownerScope={owner:privateOwner,root:zoneId,folder:false,owned:true};
 globalThis.fetch=async(url,options)=>{
  assert.equal(url.origin,'https://api.apple-cloudkit.com');
  assert.equal(options.credentials,'omit');
  if(url.pathname.endsWith('/private/changes/zone'))return json({zones:[{
   zoneID:{zoneName:privateConfig.zoneName,ownerRecordName:privateOwner},records:[],syncToken:'owner',
  }]});
  if(url.pathname.endsWith('/zones/list'))return json({zones:[{zoneID:participantZone}]});
  const body=JSON.parse(options.body);
  const guest=url.pathname.includes('/shared/');
  assert.deepEqual(body.zoneID,guest?participantZone:{zoneName:participantZone.zoneName});
  if(url.pathname.endsWith('/records/lookup')){
   assert.equal(body.records[0].recordName,'cloudkit.zoneshare');
   if(blurOnLookup)editing=false;
   return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:body.zoneID,
    participants:[{type:'USER',permission,acceptanceStatus:acceptance,userIdentity:{userRecordName:privateOwner}}],
   }]});
  }
  assert.ok(url.pathname.endsWith('/records/modify'));
  assert.equal(options.cache,'no-store');
  assert.equal(body.operations.length,1);
  assert.equal(body.atomic,true);
  const {operationType,record}=body.operations[0];
  assert.equal(operationType,'forceReplace');
  assert.match(record.recordName,/^[0-9]{1,20}$/);
  assert.equal(record.recordType,'QuietPresence');
  assert.deepEqual(Object.keys(record.fields).sort(),['name','state']);
  assert.deepEqual(record.fields.name,{value:'Collaborator',type:'STRING'});
  assert.equal(record.fields.state.type,'BYTES');
  updates.push({guest,peer:record.recordName,state:JSON.parse(Buffer.from(record.fields.state.value,'base64'))});
  return json({records:[{...record,zoneID:body.zoneID}]});
 };
 const ordinary=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','presence-default',()=>true,{readShared:true,previewPresence:true});
 assert.equal(ordinary.presenceWriter,undefined);
 const cloud=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','presence-write',()=>signedIn,
  {readShared:true,previewPresence:true,previewPresenceWrites:true});
 await cloud.changes(null,{bootstrap:true});
 await cloud.acceptedShareScopes();
 assert.equal(cloud.presenceWriter({scope:synthScope,note:zoneId},participantZone.ownerRecordName,()=>true),null);
 const write=cloud.presenceWriter({scope:synthScope,note:zoneId},privateOwner,()=>editing);
 await assert.rejects(()=>write(b64(Buffer.from('{"note":"foreign"}'))),/超出当前文档/);
 await write(activeState);
 blurOnLookup=true;
 await write(activeState);
 assert.equal(updates.length,1);
 await write(null);
 blurOnLookup=false;
 editing=true;
 permission='READ_ONLY';
 await write(activeState);
 permission='READ_WRITE';
 acceptance='PENDING';
 await write(activeState);
 assert.equal(updates.length,2);
 assert.deepEqual(await cloud.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),[ownerScope]);
 const writeOwner=cloud.presenceWriter({scope:ownerScope,note:zoneId},privateOwner,()=>editing);
 await writeOwner(activeState);
 signedIn=false;
 await writeOwner(null);
 assert.deepEqual(updates.map(({guest,state})=>[guest,state.note]),[[true,zoneId],[true,null],[false,zoneId]]);
 assert.equal(new Set(updates.map(({peer})=>peer)).size,1);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: guarded owner and accepted editor presence writes use one scoped record and no asset; blur, other accounts and read-only access cannot publish');

{
 let now=0, release, started;
 const first=new Promise(resolve=>{release=resolve;});
 const didStart=new Promise(resolve=>{started=resolve;});
 const calls=[];
 const publish=createPresencePublisher(()=>now);
 const earlier=async state=>{calls.push(['earlier',state]);if(state){started();await first;}};
 const later=async state=>{calls.push(['later',state]);};
 const inFlight=publish(earlier,'selection-a');
 await didStart;
 void publish(null,null);
 void publish(later,'selection-b');
 release();
 await inFlight;
 assert.deepEqual(calls,[['earlier','selection-a'],['earlier',null],['later','selection-b']]);
 now=7_999;
 await publish(later,'selection-b');
 assert.equal(calls.length,3);
 now=8_000;
 await publish(later,'selection-b');
 await publish(later,'selection-c');
 await publish(null,null);
 assert.deepEqual(calls.slice(3),[['later','selection-b'],['later','selection-c'],['later',null]]);
}
console.log('PASS: presence publisher serializes document changes and clear, suppresses duplicates, and refreshes at the native heartbeat');

try{
 const scope={owner:participantZone.ownerRecordName,root:zoneId,folder:false};
 let active=true,removed=false,confirmRemoval=false,switchBeforeDelete=false,listRequests=0,deletes=0;
 globalThis.fetch=async(url,options)=>{
  if(url.pathname.endsWith('/shared/zones/list')){
   listRequests++;
   if(switchBeforeDelete)active=false;
   return json({zones:[...removed?[]:[{zoneID:participantZone}],{zoneID:otherZone}]});
  }
  assert.ok(url.pathname.endsWith('/shared/records/modify'));
  assert.equal(url.origin,'https://api.apple-cloudkit.com');
  assert.equal(options.method,'POST');
  assert.equal(options.cache,'no-store');
  assert.equal(options.credentials,'omit');
  const {zoneID,operations}=JSON.parse(options.body);
  assert.deepEqual(zoneID,participantZone);
  assert.deepEqual(operations,[{operationType:'forceDelete',record:{recordName:'cloudkit.zoneshare'}}]);
  deletes++;
  if(confirmRemoval)removed=true;
  return json({records:[{recordName:'cloudkit.zoneshare',deleted:true,zoneID:participantZone}]});
 };
 const normal=createPrivateTransport(privateConfig,sdkContext.CloudKit,'session','leave-client',()=>active,{readShared:true});
 assert.equal(normal.leaveShare,undefined);
 const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'session','leave-client',()=>active,{readShared:true,previewLeaveShares:true});
 await assert.rejects(()=>transport.leaveShare(scope,privateOwner),/共享访问已变更/);
 assert.equal(listRequests,0);
 await transport.acceptedShareScopes();
 await assert.rejects(()=>transport.leaveShare({...scope,owned:true},privateOwner),/共享访问已变更/);
 await assert.rejects(()=>transport.leaveShare(scope,scope.owner),/共享访问已变更/);
 await assert.rejects(()=>transport.leaveShare({...scope,folder:true},privateOwner),/共享访问已变更/);
 assert.equal(deletes,0);
 await assert.rejects(()=>transport.leaveShare(scope,privateOwner),/尚未确认退出/);
 assert.equal(deletes,1);
 switchBeforeDelete=true;
 await assert.rejects(()=>transport.leaveShare(scope,privateOwner),/账号已变化/);
 assert.equal(deletes,1);
 switchBeforeDelete=false;active=true;confirmRemoval=true;
 await transport.leaveShare(scope,privateOwner);
 assert.equal(deletes,2);
 assert.deepEqual(await transport.acceptedShareScopes(),[{owner:otherZone.ownerRecordName,root:zoneId,folder:false}]);
 removed=false;
 assert.deepEqual(await transport.acceptedShareScopes(),[{owner:otherZone.ownerRecordName,root:zoneId,folder:false}],
  'a stale list must not reintroduce the share that was left');
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: leaving a share modifies only the participant share record and requires readback confirmation');

try{
 const homeZone={zoneName:participantZone.zoneName};
 const scope={owner:privateOwner,root:zoneId,folder:false,owned:true};
 let ownerReturned=privateOwner,active=true,exists=true,lookups=0,reads=0;
 globalThis.fetch=async(url,options)=>{
  if(url.hostname==='cvws.icloud-content.com.cn')return new Response(bytes);
  assert.equal(url.hostname,'api.apple-cloudkit.com');
  assert.equal(options.method,'POST');
  assert.equal(url.searchParams.get('clientId'),'owner-client');
  const query=JSON.parse(options.body);
  const actualZone={...homeZone,ownerRecordName:ownerReturned};
  if(url.pathname.endsWith('/private/records/lookup')){
   lookups++;
   assert.equal(query.zoneID.zoneName,homeZone.zoneName);
   assert.equal(query.records[0].recordName,'cloudkit.zoneshare');
   if(!exists)return json({records:[{recordName:'cloudkit.zoneshare',serverErrorCode:'UNKNOWN_ITEM'}]});
   return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:actualZone,fields:{},participants:[
    {type:'OWNER',permission:'READ_WRITE',acceptanceStatus:'ACCEPTED',userIdentity:{userRecordName:privateOwner}},
   ]}]});
  }
  assert.ok(url.pathname.endsWith('/private/changes/zone'));
  reads++;
  assert.equal(query.zones[0].zoneID.zoneName,homeZone.zoneName);
  return json({zones:[{zoneID:actualZone,records:[{...validRecord,zoneID:actualZone}],moreComing:false}]});
 };
 const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'owner-session','owner-client',()=>active,{readShared:true});
 assert.deepEqual(await transport.readOwnedShares([scope],privateOwner),{rooms:[],failed:0});
 assert.deepEqual(await transport.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),[scope]);
 const found=await transport.readOwnedShares([scope],privateOwner);
 assert.equal(found.failed,0);
 assert.equal(found.rooms[0].owned,true);
 assert.equal(found.rooms[0].edits[0].data,edit.data);
 assert.equal((await transport.readShareMembers(scope,privateOwner))[0].self,true);
 await assert.rejects(()=>transport.readShareMembers({...scope,owner:otherZone.ownerRecordName},otherZone.ownerRecordName),/共享访问已变更/);
 ownerReturned=otherZone.ownerRecordName;
 assert.deepEqual(await transport.readOwnedShares([scope],privateOwner),{rooms:[],failed:1});
 assert.deepEqual(await transport.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),[]);
 assert.deepEqual(await transport.readOwnedShares([scope],privateOwner),{rooms:[],failed:0});
 ownerReturned='_defaultOwner';
 assert.deepEqual(await transport.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),[scope]);
 exists=false;
 assert.deepEqual(await transport.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),[]);
 await assert.rejects(()=>transport.readShareMembers(scope,privateOwner),/共享访问已变更/);
 active=false;
 await assert.rejects(()=>transport.ownedShareScopes([{root:zoneId,folder:false}],privateOwner),/账号已变化/);
 assert.equal(lookups,5);assert.equal(reads,2);
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: owner discovery reads only confirmed private shares and drops ended shares');

const inviteGuid='0feinotes-synthetic';
const inviteLink='https://feinotes.app/share/?c='+inviteGuid;
assert.deepEqual(parseInvitation(inviteLink),{guid:inviteGuid,region:'china'});

test('the short invitation and legacy paths preserve the same Apple URL in Web and App', async()=>{
  const {invitation,invitationFromFragment,invitationWebURL,cloudInvitationURL}=await import('../../../website/w/invitation-link.mjs');
  const apple='https://www.icloud.com.cn/share/'+inviteGuid+'?source=icloud#Topic';
  const short=invitationWebURL(apple);
  const legacy=short.replace('/s/','/share/');
  const query=new URL(short).search.slice(1);
  assert.ok(short.startsWith('https://feinotes.app/s/?'));
  for(const link of [short,legacy]){
    const entry=invitation(link);
    assert.equal(entry.browser,'/w/#'+query);
    assert.equal(entry.app,'feinotes://share/?'+query);
    assert.equal(cloudInvitationURL(entry.app),apple);
    assert.equal(invitationWebURL(link),short);
    assert.deepEqual(parseInvitation(link),{guid:inviteGuid,region:'china'});
  }
  assert.equal(invitationFromFragment('#'+query),short);
  assert.equal(invitationFromFragment('#object=not-an-invitation'),null);
  assert.throws(()=>invitation(short+'&other=value'),/Invalid invitation/);
});

assert.deepEqual(parseInvitation('feinotes://share/?g='+inviteGuid),{guid:inviteGuid,region:'global'});
assert.deepEqual(parseInvitation('https://www.icloud.com.cn/share/'+inviteGuid+'#Title'),{guid:inviteGuid,region:'china'});
for(const value of ['https://feinotes.app/share/?c=test&g=other','https://www.icloud.com@other.example/share/test',
 'https://www.icloud.com/share/../other','https://icloud.com.share.example/share/test',
 'https://www.icloud.com/share/a%2Fb','https://www.icloud.com/share/a/other']){
 assert.throws(()=>parseInvitation(value),/完整的飞记/);
}
const info={zoneID:participantZone,containerIdentifier:privateConfig.containerIdentifier,environment:'development',
 shortGUID:{value:inviteGuid},participantStatus:'INVITED',participantPermission:'READ_ONLY',participantType:'USER',
 share:{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',fields:{'cloudkit.title':{value:'合成邀请'}}}};
try{
 let connected=true,accepted=false,patch={},acceptPatch={},acceptFailure;const calls=[];
 globalThis.fetch=async(url,options)=>{
  assert.equal(url.host,'api.apple-cloudkit.com');
  assert.equal(url.searchParams.get('clientId'),'invite-client');
  assert.equal(url.searchParams.get('ckWebAuthToken'),'test-session');
  assert.equal(options.cache,'no-store');
  assert.equal(options.credentials,'omit');
  assert.equal(options.redirect,'error');
  assert.equal(options.method,'POST');
  assert.deepEqual(JSON.parse(options.body),{shortGUIDs:[{value:inviteGuid}]});
  const method=url.pathname.match(/\/public\/records\/(resolve|accept)$/)?.[1];
  assert.ok(method);
  calls.push(method);
  if(method==='accept'){
   if(acceptFailure)return acceptFailure();
   accepted=true;return json({results:[acceptPatch]});
  }
  return json({results:[{...info,participantStatus:accepted?'ACCEPTED':'INVITED',...patch}]});
 };
 const newInviteTransport=options=>createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','invite-client',()=>connected,options);
 assert.equal(newInviteTransport({readShared:true}).resolveInvitation,undefined);
 const browserTransport=newInviteTransport({readShared:true,previewInvitations:true});
 const pending=await browserTransport.resolveInvitation(inviteLink);
 await assert.rejects(()=>pending.accept(),/请先在飞记 App 接受邀请/);
 assert.deepEqual(calls,['resolve'],'A browser without the local test flag never sends an acceptance request');
 calls.length=0;
 const transport=newInviteTransport({readShared:true,previewInvitations:true,allowInvitationAcceptance:true});
 await assert.rejects(()=>transport.resolveInvitation('https://other.example/share/test'),/完整的飞记/);
 assert.deepEqual(calls,[]);
 const valid=await transport.resolveInvitation(inviteLink);
 assert.equal(valid.title,'合成邀请');assert.equal(valid.permission,'READ_ONLY');assert.equal(valid.status,'INVITED');
 assert.deepEqual(calls,['resolve'],'Checking metadata must not accept the invitation');
 assert.deepEqual(await valid.accept(),{owner:participantZone.ownerRecordName,root:zoneId,folder:false});
 await assert.rejects(()=>valid.accept(),/重新检查/);
 assert.deepEqual(calls,['resolve','accept','resolve']);
 patch={participantStatus:'ACCEPTED'};
 const prior=await transport.resolveInvitation(inviteLink);
 await prior.accept();assert.deepEqual(calls,['resolve','accept','resolve','resolve']);
 connected=false;await assert.rejects(()=>prior.accept(),/账号已变化/);connected=true;
 for(const invalid of [{environment:'production'},{containerIdentifier:'iCloud.app.other'},{shortGUID:{value:'other'}},
  {zoneID:otherZone,share:{...info.share,zoneID:participantZone}},{participantStatus:'REMOVED'},{participantType:'OWNER'},
  {share:{...info.share,recordName:'other-record'}}]){
  patch=invalid;
  await assert.rejects(()=>transport.resolveInvitation(inviteLink));
 }
 patch={};accepted=false;
 const changed=await transport.resolveInvitation(inviteLink);
 acceptPatch={zoneID:otherZone};
 await assert.rejects(()=>changed.accept(),/尚未确认/);
 assert.equal(calls.filter(call=>call==='accept').length,2);
 assert.deepEqual(calls.slice(-2),['resolve','accept'],'A receipt for another zone is rejected before readback');
 acceptPatch={};accepted=false;
 const lostReply=await transport.resolveInvitation(inviteLink);
 acceptFailure=()=>{accepted=true;throw new TypeError('Lost acceptance response');};
 assert.deepEqual(await lostReply.accept(),{owner:participantZone.ownerRecordName,root:zoneId,folder:false});
 await assert.rejects(()=>lostReply.accept(),/重新检查/);
 assert.deepEqual(calls.slice(-3),['resolve','accept','resolve']);
 accepted=false;
 const rejected=await transport.resolveInvitation(inviteLink);
 acceptFailure=()=>{throw new TypeError('Request failed before acceptance');};
 await assert.rejects(()=>rejected.accept(),{ckErrorCode:'NETWORK_ERROR'});
 assert.deepEqual(calls.slice(-3),['resolve','accept','resolve']);
 const stale=await transport.resolveInvitation(inviteLink);
 acceptFailure=()=>{connected=false;throw new TypeError('Account disconnected');};
 await assert.rejects(()=>stale.accept());
 assert.deepEqual(calls.slice(-2),['resolve','accept'],'Account changes prevent the confirmation read');
}finally{globalThis.fetch=originalFetch;}
console.log('PASS: native invitation links, same-room acceptance, missing reply readback, and account-bound safety');

test('an invitation 421 can reopen only a matching, already accepted share', async()=>{
 const calls=[];
 let member={userIdentity:{userRecordName:privateOwner},acceptanceStatus:'ACCEPTED',permission:'READ_ONLY'};
 try{
  globalThis.fetch=async(url,options)=>{
   calls.push(new URL(url).pathname.split('/').slice(-3).join('/'));
   if(url.pathname.endsWith('/public/records/resolve')){
    assert.equal(url.searchParams.get('ckWebAuthToken'),'test-session');
    return Response.json({serverErrorCode:'AUTHENTICATION_REQUIRED'},{status:421});
   }
   if(url.pathname.endsWith('/shared/zones/list'))return json({zones:[{zoneID:participantZone}]});
   assert.ok(url.pathname.endsWith('/shared/records/lookup'));
   const query=JSON.parse(options.body);
   assert.deepEqual(query.zoneID,participantZone);
   assert.deepEqual(query.records,[{recordName:'cloudkit.zoneshare'}]);
   return json({records:[{...info.share,zoneID:participantZone,shortGUID:{value:inviteGuid},currentUserParticipant:member}]});
  };
  const transport=createPrivateTransport(privateConfig,sdkContext.CloudKit,'test-session','invite-client',()=>true,
    {readShared:true,previewInvitations:true,lazyBodies:true});
  transport.owner=privateOwner;
  const verified=await transport.resolveInvitation(inviteLink);
  assert.equal(verified.status,'ACCEPTED');
  assert.deepEqual(await verified.accept(),{owner:participantZone.ownerRecordName,root:zoneId,folder:false});
  assert.deepEqual(calls,['public/records/resolve','shared/zones/list','shared/records/lookup']);
  await assert.rejects(()=>transport.resolveInvitation(inviteLink+'-different'),isExpiredSession);
  for(const revoked of [
   {...member,acceptanceStatus:'REMOVED'},
   {...member,userIdentity:{userRecordName:'_anotherAccount'}},
  ]){
   member=revoked;
   await assert.rejects(()=>transport.resolveInvitation(inviteLink),isExpiredSession);
  }
 }finally{globalThis.fetch=originalFetch;}
});

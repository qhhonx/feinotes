// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';
import {createPrivateTransport,readProductionPilotGrant} from '../../../website/w/cloudkit.js';

const development={
  containerIdentifier:'iCloud.app.quietmd.cloudlab',environment:'development',
  zoneName:'QuietLibraryEdits-v4-QA-00000000-0000-4000-8000-000000000012',apiToken:'synthetic',
};
const production={
  containerIdentifier:'iCloud.app.feinotes.mac',environment:'production',
  zoneName:'QuietLibraryEdits-v4',apiToken:'synthetic',
};
const edit={id:'00000000-0000-4000-8000-000000000011',note:'00000000-0000-4000-8000-000000000022',data:'c3ludGhldGlj'};
const sdk=await readFile(process.env.FEINOTES_CLOUDKIT_SDK_FIXTURE || new URL('../reference/cloudkit.js',import.meta.url),'utf8');
const json=(value,status=200)=>new Response(JSON.stringify(value),{status,headers:{'content-type':'application/json'}});

test('only a current, scoped grant on the production acceptance page enables write testing',()=>{
  const acceptance=new URL('https://feinotes.app/w/acceptance/');
  const now=Date.parse('2026-11-30T12:00:00Z');
  const grant={owner:'_'+'a'.repeat(32),note:edit.note,sharedZones:[],
    capability:'b'.repeat(64),expiresAt:'2026-11-30T12:15:00Z'};
  const storage=value=>({getItem:key=>key==='feinotes:production-write-acceptance'?JSON.stringify(value):null});
  assert.deepEqual(readProductionPilotGrant(acceptance,'production-pilot',storage(grant),now),grant);
  for(const [url,mode,value] of [
    ['https://feinotes.app/w/','production-pilot',grant],
    ['https://preview.example/w/acceptance/','production-pilot',grant],
    [acceptance,'read-only',grant],
    [acceptance,'production-pilot',null],
    [acceptance,'production-pilot',{...grant,owner:'other'}],
    [acceptance,'production-pilot',{...grant,sharedZones:['arbitrary-zone']}],
    [acceptance,'production-pilot',{...grant,expiresAt:'2026-11-30T12:00:00Z'}],
  ]) assert.equal(readProductionPilotGrant(new URL(url),mode,storage(value),now),null);
  assert.equal(readProductionPilotGrant(acceptance,'production-pilot',{getItem:()=>{throw new Error();}},now),null);
});

test('Pages opens the real container read-only and rejects a mismatched editing configuration',()=>{
  const invalid=()=>assert.fail('an SDK request escaped the configuration guard');
  const cloudKit={configure:invalid};
  const guard=()=>true;
  assert.throws(()=>createPrivateTransport(production,cloudKit,'session','client',guard,
    {readOnly:false,uploadAsset:invalid}),/当前访问模式/);
  assert.throws(()=>createPrivateTransport(development,cloudKit,'session','client',guard,
    {readOnly:false}),/当前访问模式/);
});

test('Pages exchanges personal cursors with other devices on the same iCloud account',async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const owner='_0123456789abcdef0123456789abcdef';
  const zoneID={zoneName:'QuietPresence-v1',ownerRecordName:owner};
  const position=JSON.stringify({note:edit.note,anchor:{block:1,cursor:'fg=='},head:{block:1,cursor:'fg=='}})
    .replaceAll('"block":1','"block":18446744073709551614');
  const state=Buffer.from(position).toString('base64');
  const stamp={userRecordName:owner,timestamp:Date.now()};
  const makeRecord=(name,value,modified=stamp)=>({recordName:name,recordType:'QuietPresence',zoneID,
    created:stamp,modified,fields:{state:{type:'BYTES',value}}});
  let active=true,stored,read=0;
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=async(url,options)=>{
      const path=url.pathname.split('/production/').at(-1);
      const body=JSON.parse(options.body);
      if(path==='private/changes/zone'){
        assert.equal(body.zones[0].zoneID.zoneName,zoneID.zoneName);
        const records=read++===0?[
          makeRecord('2',state),
          makeRecord('3',state,{...stamp,timestamp:Date.now()-25000}),
          makeRecord('4',state,{...stamp,userRecordName:'different-account'}),
          stored,
        ]:[{recordName:'2',deleted:true}];
        return json({zones:[{zoneID,records,syncToken:String(read)}]});
      }
      assert.equal(path,'private/records/modify');
      assert.equal(body.zoneID.zoneName,zoneID.zoneName);
      assert.equal(body.atomic,true);
      assert.equal(body.operations.length,1);
      const [operation]=body.operations;
      assert.equal(operation.operationType,'forceReplace');
      assert.equal(operation.record.recordType,'QuietPresence');
      stored=makeRecord(operation.record.recordName,operation.record.fields.state.value);
      return json({records:[stored]});
    };
    const cloud=createPrivateTransport(production,context.CloudKit,'session','client',()=>active,{
      readOnly:false,productionWrite:true,uploadAsset:()=>assert.fail('a cursor is not an attachment'),
    });
    cloud.owner=owner;
    const target={note:edit.note};
    assert.equal(cloud.presenceWriter(target,'different-account',()=>true),null);
    const write=cloud.presenceWriter(target,owner,()=>true);
    await assert.rejects(()=>write(Buffer.from('{"note":"wrong"}').toString('base64')),/超出当前文档/);
    assert.equal(stored,undefined);
    await write(state);
    assert.equal(stored.fields.state.value,state);
    const reader=cloud.presenceReader(target,owner,()=>active);
    assert.deepEqual(await reader.refresh(),[{alias:1,name:'',selections:[state]}]);
    await write(null);
    assert.equal(JSON.parse(Buffer.from(stored.fields.state.value,'base64')).note,null);
    assert.deepEqual(await reader.refresh(),[]);
    active=false;
    await write(state);
    assert.deepEqual(reader.visible(),[]);
    const preview=createPrivateTransport(production,context.CloudKit,'session','client',()=>true);
    assert.equal(preview.presenceWriter,undefined);
  }finally{globalThis.fetch=originalFetch;}
});

test('Pages personal editing sends only the signed Apple asset to its uploader and confirms the record',async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const requests=[];
  let host='cws.icloud-content.com.cn', signedZone=development.zoneName, valid=true;
  const zoneID={zoneName:development.zoneName};
  const fakeFetch=async(url,options)=>{
    assert.equal(url.origin,'https://api.apple-cloudkit.com');
    assert.equal(url.searchParams.get('ckWebAuthToken'),'synthetic-session');
    const body=JSON.parse(options.body);
    if(url.pathname.endsWith('/assets/upload')){
      requests.push('ticket');
      assert.deepEqual(body.zoneID,zoneID);
      assert.equal(body.tokens[0].recordName,edit.id);
      const query=new URLSearchParams({tk:'signed',c:development.containerIdentifier,z:signedZone});
      return json({tokens:[{url:`https://${host}/1/singleFileUpload?${query}`}]});
    }
    assert.ok(url.pathname.endsWith('/records/modify'));
    requests.push('record');
    const record=body.operations[0].record;
    assert.equal(record.recordName,edit.id);
    assert.equal(record.fields.update.value.receipt,'apple-confirmation');
    return json({records:[{recordName:record.recordName,recordType:record.recordType,fields:record.fields,zoneID}]});
  };
  const relay=async(url,body)=>{
    requests.push('asset');
    assert.equal(url.searchParams.has('ckWebAuthToken'),false);
    assert.equal(await body.text(),'synthetic');
    return json({singleFile:{receipt:'apple-confirmation',size:9,fileChecksum:'a',referenceChecksum:'b',wrappingKey:'c'}});
  };
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=fakeFetch;
    const cloud=createPrivateTransport(development,context.CloudKit,'synthetic-session','client',()=>valid,
      {readOnly:false,uploadAsset:relay});
    assert.equal(await cloud.upload(edit),edit.id);
    assert.deepEqual(requests.splice(0),['ticket','asset','record']);
    host='cws.icloud-content.com';
    assert.equal(await cloud.upload(edit),edit.id);
    assert.deepEqual(requests.splice(0),['ticket','asset','record']);
    signedZone='Different-zone';
    await assert.rejects(()=>cloud.upload(edit));
    assert.deepEqual(requests.splice(0),['ticket']);
    signedZone=development.zoneName;
    host='unrelated.example';
    await assert.rejects(()=>cloud.upload(edit));
    assert.deepEqual(requests.splice(0),['ticket']);
    valid=false;
    await assert.rejects(()=>cloud.upload(edit));
    assert.deepEqual(requests,[]);
  }finally{
    globalThis.fetch=originalFetch;
  }
});

for(const release of [false,true])test(`Production ${release?'Beta':'pilot'} uses the Mac atomic version marker and leaves a raced edit pending`,async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const owner='_0123456789abcdef0123456789abcdef';
  const zoneID={zoneName:production.zoneName};
  const expected='00000000-0000-4000-8000-0000000000AB';
  const changed='00000000-0000-4000-8000-0000000000CD';
  const fenceName='FeiNotes-retention-v1';
  const secondEdit={...edit,id:'00000000-0000-4000-8000-000000000077'};
  let generation=expected, version='first-version';
  let committed,secondAssetStatus=200;
  const notes=[];
  const readFence=()=>({
    recordName:fenceName,recordType:'QuietNoteEdit',recordChangeTag:version,
    fields:{note:{value:generation}},zoneID,
  });
  const fakeFetch=async(url,options)=>{
    assert.equal(url.origin,'https://api.apple-cloudkit.com');
    assert.equal(url.searchParams.get('ckWebAuthToken'),'facsimile-session');
    const action=url.pathname.split('/private/').at(-1);
    const body=JSON.parse(options.body);
    if(action==='zones/lookup'){
      assert.deepEqual(body.zones,[zoneID]);
      return json({zones:[{zoneID,atomic:true}]});
    }
    assert.deepEqual(body.zoneID,zoneID);
    if(action==='records/lookup'){
      const name=body.records[0].recordName;
      if(name===fenceName)return json({records:[readFence()]});
      assert.ok([edit.id,secondEdit.id].includes(name));
      const found=committed?.recordName===name?committed:{recordName:name,serverErrorCode:'NOT_FOUND'};
      return json({records:[found]});
    }
    if(action==='assets/upload'){
      notes.push('ticket');
      return json({tokens:body.tokens.map(({recordName})=>({url:'https://cws.icloud-content.com.cn/cws/singleFileUpload?'+new URLSearchParams({
        c:production.containerIdentifier,z:production.zoneName,tk:recordName,
        ref:'fixture-reference',uuid:'fixture-id',dataclass:'fixture-class',p:'fixture-p',e:'fixture-e',
      })}))});
    }
    assert.equal(action,'records/modify');
    assert.equal(body.atomic,true);
    notes.push('commit');
    const [record,fence]=body.operations;
    assert.equal(record.operationType,'create');
    assert.equal(fence.operationType,'update');
    assert.equal(fence.record.recordName,fenceName);
    assert.equal(fence.record.recordChangeTag,version);
    assert.equal(fence.record.recordType,'QuietNoteEdit');
    assert.equal(record.record.fields.update.value.receipt,'accepted');
    generation=fence.record.fields.note.value;
    version='updated-version';
    committed={...record.record,zoneID,fields:{...record.record.fields,update:{value:{downloadURL:'https://cvws.icloud-content.com.cn/update.bin'}}}};
    return json({records:[committed,readFence()]});
  };
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=fakeFetch;
    const pilot=release?undefined:{ownerDigest:Buffer.from(await crypto.subtle.digest('SHA-256',
      new TextEncoder().encode(owner))).toString('hex'),note:edit.note,sharedZones:[]};
    const cloud=createPrivateTransport(production,context.CloudKit,'facsimile-session','client',()=>true,{
      readOnly:false,productionWrite:release,productionPilot:pilot,
      uploadAsset:async(url,body)=>{
        notes.push('asset');
        assert.deepEqual([...url.searchParams.keys()],['c','z','tk','ref','uuid','dataclass','p','e']);
        assert.equal(await body.text(),'synthetic');
        if(url.searchParams.get('tk')===secondEdit.id)return json({stage:'ticket'},secondAssetStatus);
        return json({singleFile:{receipt:'accepted',size:9,fileChecksum:'f',referenceChecksum:'r',wrappingKey:'w'}});
      },
    });
    cloud.owner='_ffffffffffffffffffffffffffffffff';
    if(pilot){
      assert.equal(await cloud.bindProductionPilotAccount(cloud.owner),false);
      await assert.rejects(()=>cloud.privateGeneration(()=>true),/账号/);
    }
    cloud.owner=owner;
    if(pilot)assert.equal(await cloud.bindProductionPilotAccount(owner),true);
    const atPull=await cloud.privateGeneration(()=>true);
    assert.equal(atPull,expected);
    generation=changed;
    assert.deepEqual(await cloud.writePrivate([edit],atPull,()=>true),{uploaded:[],needsRefresh:true});
    assert.deepEqual(notes,[]);
    if(pilot)await assert.rejects(()=>cloud.writePrivate([{...edit,note:'00000000-0000-4000-8000-000000000099'}],changed,()=>true),/验收范围/);
    for(const status of [400,200]){
      secondAssetStatus=status;
      await assert.rejects(()=>cloud.writePrivate([edit,secondEdit],changed,()=>true));
      assert.deepEqual(notes.splice(0),['ticket','asset','asset']);
      assert.equal(generation,changed);
    }
    assert.deepEqual(await cloud.writePrivate([edit],changed,()=>true),{uploaded:[edit.id],needsRefresh:true});
    assert.deepEqual(notes,['ticket','asset','commit']);
    assert.deepEqual(await cloud.writePrivate([edit],changed,()=>true),{uploaded:[edit.id],needsRefresh:true});
    assert.deepEqual(notes,['ticket','asset','commit']);
    cloud.owner='_ffffffffffffffffffffffffffffffff';
    if(pilot)await assert.rejects(()=>cloud.privateGeneration(()=>true),/账号/);
    assert.deepEqual(notes,['ticket','asset','commit']);
  }finally{globalThis.fetch=originalFetch;}
});

for(const release of [false,true])test(`Production ${release?'Beta':'pilot'} shared writes follow the current accepted member permission`,async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const member='_0123456789abcdef0123456789abcdef';
  const owner='_ffffffffffffffffffffffffffffffff';
  const scope={owner,root:edit.note,folder:false};
  const zoneID={zoneName:'QuietSharedNote-v1-'+scope.root,ownerRecordName:owner};
  let permission='READ_WRITE',granted=true;
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=async(url,options)=>{
      const path=url.pathname.split('/production/').at(-1);
      if(path==='shared/zones/list')return json({zones:granted?[{zoneID}]:[]});
      assert.equal(path,'shared/records/lookup');
      const request=JSON.parse(options.body);
      assert.deepEqual(request.zoneID,zoneID);
      assert.equal(request.records[0].recordName,'cloudkit.zoneshare');
      return json({records:[{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID,
        participants:[{userIdentity:{userRecordName:member},acceptanceStatus:'ACCEPTED',permission}]}]});
    };
    const pilot=release?undefined:{owner:member,note:'00000000-0000-4000-8000-000000000066',sharedZones:[zoneID.zoneName]};
    const cloud=createPrivateTransport(production,context.CloudKit,'facsimile-session','client',()=>true,{
      readShared:true,previewSharedWrites:!release,readOnly:false,productionWrite:release,productionPilot:pilot,
      uploadAsset:()=>assert.fail('permission checks must never upload'),
    });
    cloud.owner=member;
    assert.equal(await cloud.canWriteShare(scope,member),false);
    if(pilot)assert.equal(await cloud.bindProductionPilotAccount(member),true);
    assert.deepEqual(await cloud.acceptedShareScopes(),[scope]);
    assert.equal(await cloud.canWriteShare(scope,member),true);
    permission='READ_ONLY';
    assert.equal(await cloud.canWriteShare(scope,member),false);
    await assert.rejects(()=>cloud.writeShare(scope,member,[edit],null,()=>true),/权限已变更/);
    granted=false;
    assert.deepEqual(await cloud.acceptedShareScopes(),[]);
    assert.equal(await cloud.canWriteShare(scope,member),false);
    await assert.rejects(()=>cloud.writeShare(scope,member,[edit],null,()=>true),/权限已变更/);
  }finally{
    globalThis.fetch=originalFetch;
  }
});

test('an authenticated guest with a joined share can connect without a personal CloudKit zone',async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const participant='_'+'a'.repeat(32),owner='_'+'b'.repeat(32);
  const zone={zoneName:'QuietSharedNote-v1-'+edit.note,ownerRecordName:owner};
  const requests=[];
  let joined=true;
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=async(url,options)=>{
      const action=url.pathname.split('/production/').at(-1);
      requests.push(action);
      if(action==='public/users/caller'){
        assert.equal(options.method??'GET','GET');
        assert.equal(url.searchParams.get('ckWebAuthToken'),'session');
        return json({userRecordName:participant});
      }
      if(action==='private/changes/zone')return json({zones:[{serverErrorCode:'ZONE_NOT_FOUND'}]});
      assert.equal(action,'shared/zones/list');
      return json({zones:joined?[{zoneID:zone,atomic:true}]:[]});
    };
    const open=()=>createPrivateTransport(production,context.CloudKit,'session','client',()=>true,{
      readShared:true,readOnly:false,productionWrite:true,uploadAsset:()=>assert.fail('unexpected attachment write'),
    });
    const cloud=open();
    await assert.rejects(cloud.changes(null,{bootstrap:true}),error=>error.serverErrorCode==='ZONE_NOT_FOUND');
    assert.equal(await cloud.connectAcceptedShares(),participant);
    assert.equal(cloud.sharedOnly,true);
    assert.deepEqual(await cloud.acceptedShareScopes(),[{owner,root:edit.note,folder:false}]);
    assert.equal(cloud.presenceWriter({note:edit.note},participant,()=>true),null);
    await assert.rejects(cloud.changes(null,{bootstrap:true}),/仅连接共享文档/);
    assert.deepEqual(requests,['private/changes/zone','public/users/caller','shared/zones/list','shared/zones/list']);
    joined=false;
    const uninvited=open();
    assert.equal(await uninvited.connectAcceptedShares(),null);
    assert.equal(uninvited.sharedOnly,undefined);
    const changed=open();
    changed.owner=owner;
    await assert.rejects(changed.connectAcceptedShares(),error=>error.code==='ACCOUNT_MISMATCH');
  }finally{globalThis.fetch=originalFetch;}
});

test('Web accepts a targeted or public invitation only after confirmation and reads back exact membership',async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const actor='_'+'a'.repeat(32),owner='_'+'b'.repeat(32);
  const zone={zoneName:'QuietSharedNote-v1-'+edit.note,ownerRecordName:owner};
  let joined=false,accepts=0,refuse=false,denyLookup=false,expired=false,denyCaller=false,acceptBefore421=false;
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=async(url,options)=>{
      const action=url.pathname.split('/production/').at(-1);
      const unauthorized=()=>json({serverErrorCode:'AUTHENTICATION_REQUIRED'},421);
      if(action==='public/users/caller')return denyCaller?unauthorized():json({userRecordName:actor});
      if(action==='private/zones/lookup')return json({zones:[{zoneID:{zoneName:production.zoneName,ownerRecordName:actor}}]});
      if(action==='shared/zones/list')return expired?unauthorized():json({zones:joined?[{zoneID:zone,atomic:true}]:[]});
      assert.ok(['public/records/resolve','public/records/accept'].includes(action));
      assert.equal(url.searchParams.get('ckWebAuthToken'),'session');
      assert.equal(url.searchParams.get('clientId'),'client');
      const body=JSON.parse(options.body);
      const guid=body.shortGUIDs[0].value;
      assert.deepEqual(body,{shortGUIDs:[{value:guid}]});
      const pub=guid==='public_fixture';
      assert.ok(pub||guid==='target_fixture');
      const info={containerIdentifier:production.containerIdentifier,environment:'production',
        shortGUID:{value:guid},zoneID:zone,
        share:{recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID:zone,
          publicPermission:pub?'READ_ONLY':'NONE',fields:{'cloudkit.title':{value:'Sample'}}},
        ...(pub?{}:{participantType:'PRIVATE_USER',participantStatus:'INVITED',participantPermission:'READ_WRITE'}),
      };
      if(action.endsWith('/resolve')){
        if(denyLookup)return unauthorized();
        return json({results:[info]});
      }
      accepts++;
      if(refuse){if(acceptBefore421)joined=true;return unauthorized();}
      joined=true;
      return json({results:[{...info,participantStatus:'ACCEPTED'}]});
    };
    const open=enabled=>createPrivateTransport(production,context.CloudKit,'session','client',()=>true,{
      readShared:true,previewInvitations:true,allowInvitationAcceptance:enabled,
      readOnly:false,productionWrite:true,uploadAsset:()=>assert.fail('invitation uploaded a document'),
    });
    const url=guid=>'https://feinotes.app/share/?c='+guid;
    const disabled=open(false);
    assert.equal(await disabled.connectAcceptedShares({allowEmpty:true}),null);
    await assert.rejects((await disabled.resolveInvitation(url('target_fixture'))).accept(),/请先在飞记 App/);
    assert.equal(accepts,0);
    const cloud=open(true);
    assert.equal(await cloud.connectAcceptedShares({allowEmpty:true}),actor);
    assert.equal(cloud.sharedOnly,true);
    for(const [guid,permission] of [['target_fixture','READ_WRITE'],['public_fixture','READ_ONLY']]){
      joined=false;
      const before=accepts;
      const invitation=await cloud.resolveInvitation(url(guid));
      assert.equal(invitation.status,'INVITED');
      assert.equal(invitation.permission,permission);
      assert.equal(accepts,before);
      assert.deepEqual(await invitation.accept(),{owner,root:edit.note,folder:false});
      assert.equal(accepts,before+1);
    }
    assert.equal((await cloud.resolveInvitation(url('public_fixture'))).status,'ACCEPTED');
    joined=false;
    denyLookup=true;
    const useApp=error=>error.code==='SHARED_WEB_ACCESS_DENIED'&&error.cause?.ckErrorCode==='AUTHENTICATION_REQUIRED';
    await assert.rejects(cloud.resolveInvitation(url('target_fixture')),useApp);
    assert.equal(accepts,2);
    assert.equal(await cloud.canOfferShareApp({status:421},actor),true);
    expired=true;
    await assert.rejects(cloud.resolveInvitation(url('target_fixture')),error=>error.ckErrorCode==='AUTHENTICATION_REQUIRED');
    assert.equal(await cloud.canOfferShareApp({status:421},actor),false);
    expired=false;
    denyLookup=false;
    refuse=true;
    const refused=await cloud.resolveInvitation(url('target_fixture'));
    await assert.rejects(refused.accept(),useApp);
    assert.equal(joined,false);
    assert.equal(accepts,3);
    const ambiguous=await cloud.resolveInvitation(url('target_fixture'));
    acceptBefore421=true;
    assert.deepEqual(await ambiguous.accept(),{owner,root:edit.note,folder:false});
    assert.equal(accepts,4);
    denyCaller=true;
    const verified=open(true);
    assert.equal(await verified.connectAcceptedShares({allowEmpty:true}),actor);
  }finally{globalThis.fetch=originalFetch;}
});

test('a title-only shared document carries ordering dates without loading its body',async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const owner='_'+'b'.repeat(32);
  const zoneID={zoneName:'QuietSharedNote-v1-'+edit.note,ownerRecordName:owner};
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=async url=>{
      const path=url.pathname.split('/production/').at(-1);
      if(path==='shared/zones/list')return json({zones:[{zoneID}]});
      if(path==='shared/records/lookup')return json({records:[{
        recordName:'cloudkit.zoneshare',recordType:'cloudkit.share',zoneID,
        created:{timestamp:1796000000123},modified:{timestamp:1796000020456},
        fields:{'cloudkit.title':{value:'Synthetic listing'}},
      }]});
      assert.equal(path,'shared/changes/zone','Title-only lookup must not fetch a document body');
      return json({zones:[{zoneID,records:[],syncToken:'ordered'}]});
    };
    const cloud=createPrivateTransport(production,context.CloudKit,'session','client',()=>true,{
      readShared:true,readOnly:true,lazyBodies:true,
    });
    const result=await cloud.readAcceptedShares();
    assert.equal(result.failed,0);
    const [room]=result.rooms;
    assert.equal(room.listing,'Synthetic listing');
    assert.equal(room.listing_created,1796000000);
    assert.equal(room.listing_modified,1796000020);
    assert.deepEqual(room.edits,[]);
  }finally{
    globalThis.fetch=originalFetch;
  }
});

for(const [kind,mode,permission,denied] of [
  ['document','targeted','READ_WRITE',false],
  ['board','targeted','READ_ONLY',false],
  ['folder','private',null,false],
  ['document','public','READ_ONLY',true],
  ['document','public','READ_ONLY',false],
])test(`creating a shared ${kind} with ${mode} access${denied?' keeps the verified original on refusal':''}`,async()=>{
  const context={console,window:{crypto,Blob},crypto,Blob,Headers,Request,Response,URL,URLSearchParams,fetch,
    setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),clearTimeout};
  runInNewContext(sdk,context);
  const owner='_0123456789abcdef0123456789abcdef';
  const zoneID={zoneName:`QuietShared${kind==='folder'?'Folder':'Note'}-v1-${edit.note}`};
  const catalogue={...edit,id:crypto.randomUUID(),note:'00000000-0000-0000-0000-000000000001'};
  const seed={root:edit.note,title:'Shared QA',folder:kind==='folder',kind,edits:kind==='folder'?[catalogue]:[edit,catalogue]};
  const invite={mode,email:'guest@example.test',permission};
  const stored=new Map();
  let zone=false,active=true,zoneCreates=0,seedWrites=0,invitationWrites=0,registrations=0;
  const missing={serverErrorCode:'NOT_FOUND'};
  const fakeFetch=async(url,options)=>{
    assert.equal(url.origin,'https://api.apple-cloudkit.com');
    assert.equal(url.searchParams.get('ckWebAuthToken'),'owner-session');
    const action=url.pathname.split('/private/').at(-1);
    const body=JSON.parse(options.body);
    if(action==='zones/lookup'){
      assert.deepEqual(body.zones,[zoneID]);
      return json({zones:[zone?{zoneID,atomic:true}:missing]});
    }
    if(action==='zones/modify'){
      assert.deepEqual(body.operations,[{operationType:'create',zone:{zoneID}}]);
      zone=true;zoneCreates++;
      return json({zones:[{zoneID,atomic:true}]});
    }
    assert.deepEqual(body.zoneID,zoneID);
    if(action==='records/lookup')return json({records:[stored.get(body.records[0].recordName)??missing]});
    if(action==='assets/upload')return json({tokens:body.tokens.map(({recordName})=>({
      url:'https://cws.icloud-content.com.cn/cws/singleFileUpload?'+new URLSearchParams({
        c:production.containerIdentifier,z:zoneID.zoneName,tk:recordName,
        ref:'fixture-reference',uuid:'fixture-id',dataclass:'fixture-class',p:'fixture-p',e:'fixture-e',
      }),
    }))});
    assert.equal(action,'records/modify');
    assert.equal(body.atomic,true);
    const first=body.operations[0];
    if(first.record.recordType==='cloudkit.share'){
      const {record,operationType}=first;
      assert.equal(record.recordName,'cloudkit.zoneshare');
      if(operationType==='create'){
        assert.equal(record.publicPermission,'NONE');
        assert.equal(record.participants,undefined);
        assert.equal(record.fields['cloudkit.title'].value,seed.title);
        stored.set(record.recordName,{...record,zoneID,recordChangeTag:'private',
          participants:[{type:'OWNER',userIdentity:{userRecordName:owner}}]});
      }else{
        assert.equal(operationType,'update');
        assert.equal(record.recordChangeTag,'private');
        assert.ok(registrations>0);
        assert.ok(seed.edits.every(edit=>stored.has(edit.id)));
        invitationWrites++;
        if(denied)return json({records:[{...missing,serverErrorCode:'ACCESS_DENIED'}]});
        assert.equal(record.publicPermission,mode==='public'?'READ_ONLY':'NONE');
        if(mode==='targeted')assert.deepEqual(record.participants,[{type:'USER',permission,acceptanceStatus:'INVITED',
          userIdentity:{lookupInfo:{emailAddress:invite.email}}}]);
        const previous=stored.get(record.recordName);
        stored.set(record.recordName,{...previous,publicPermission:record.publicPermission,
          participants:[...previous.participants,...record.participants??[]],recordChangeTag:'invited',shortGUID:{value:'Synthetic_GUID'}});
      }
      return json({records:[stored.get(record.recordName)]});
    }
    seedWrites++;
    for(const {record,operationType} of body.operations){
      assert.equal(operationType,'create');
      assert.equal(record.recordType,'QuietNoteEdit');
      if(record.fields.update){
        assert.equal(record.fields.update.value.receipt,'verified');
        record.fields.update.value={downloadURL:'https://cvws.icloud-content.com.cn/update.bin'};
      }
      stored.set(record.recordName,{...record,zoneID,recordChangeTag:'first-version'});
    }
    return json({records:body.operations.map(({record})=>stored.get(record.recordName))});
  };
  const originalFetch=globalThis.fetch;
  try{
    globalThis.fetch=fakeFetch;
    const cloud=createPrivateTransport(production,context.CloudKit,'owner-session','client',()=>active,
      {readShared:true,readOnly:false,productionWrite:true,
        uploadAsset:async()=>json({singleFile:{receipt:'verified',size:9,fileChecksum:'f',referenceChecksum:'r',wrappingKey:'w'}})});
    cloud.owner=owner;
    const register=scope=>{
      assert.deepEqual(scope,{owner,root:seed.root,folder:seed.folder,owned:true});
      assert.ok(seed.edits.every(edit=>stored.get(edit.id)?.fields.update.value.downloadURL));
      registrations++;
    };
    const create=()=>cloud.createOwnedShare(seed,invite,owner,()=>true,register);
    if(denied){
      await assert.rejects(create,{serverErrorCode:'ACCESS_DENIED'});
      assert.equal(stored.get('cloudkit.zoneshare').publicPermission,'NONE');
    }else{
      const expected=mode==='private'?null:'https://www.icloud.com/share/Synthetic_GUID';
      assert.equal(await create(),expected);
      assert.equal(await create(),expected);
    }
    assert.equal(zoneCreates,1);
    assert.equal(seedWrites,1);
    assert.equal(invitationWrites,mode==='private'?0:1);
    active=false;
    await assert.rejects(create(),/账号已变化/);
    assert.equal(registrations,denied?1:2);
  }finally{globalThis.fetch=originalFetch;}
});

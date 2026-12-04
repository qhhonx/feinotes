// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile,writeFile} from 'node:fs/promises';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';
import {commitSharedEdits,retentionFence} from '../www/shared-write.js';

const sdk=await readFile(process.env.FEINOTES_CLOUDKIT_SDK_FIXTURE || new URL('../reference/cloudkit.js',import.meta.url),'utf8');
const assetScope='00000000-0000-0000-0000-000000000002';
const root='21bcb2af-9818-459e-8e2a-f770978fbf3f';
const initial='7b45bf98-8f6d-4c8b-a330-3686bfe48546';
const concurrent='959b42c1-2550-4aab-ad8c-b65acf6efa78';
const owner='_1234567890abcdef0000000000000000';
const containerIdentifier='iCloud.app.feinotes-fixture';
const assetHost='cws.icloud-content.com.cn';
const json=value=>new Response(JSON.stringify(value),{headers:{'content-type':'application/json'}});
const b64=value=>Buffer.from(value).toString('base64');
const bytesDigest=value=>createHash('sha256').update(value).digest('base64');
const doc='a383669f-e5f9-4ccb-bcaa-612783b25dac';
const defaultEdits=[
  {id:'1389bbdd-16a1-491d-bb85-9529037cd5b3',note:assetScope,data:b64(JSON.stringify({
    path:'assets/example.txt',digest:'fixture',size:6,part:0,
  })+'\nasset!')},
  {id:'fce434e5-ad0b-4dd5-9255-0e94812457d2',note:doc,data:b64('fixture document update')},
];
const fixtureKey=process.env.FEINOTES_WRITE_FIXTURE;
const edits=fixtureKey?JSON.parse(await readFile(fixtureKey,'utf8')):defaultEdits;
const editsById=new Map(edits.map(edit=>[edit.id,edit]));

function cloudFixture(guest){
  const zoneID={zoneName:`QuietSharedFolder-v1-${root}`,...(guest?{ownerRecordName:owner}:{})};
  const cloudZone={zoneName:zoneID.zoneName,ownerRecordName:owner};
  const path=`/database/1/${containerIdentifier}/development/${guest?'shared':'private'}`;
  let atomic=true,available=true,failWrite=false,loseAck=false,race=false,staleReadback=false,foreignZone=false,readonlyMidflight=false;
  let omitRecordZone=false,foreignRecordZone=false;
  let generation=initial,tag='tag-1',commits=0,tokens=0,span=1;
  const receipts=new Map(),records=new Map();
  const responseZone=()=>omitRecordZone?undefined:foreignRecordZone?{...cloudZone,zoneName:'different'}:cloudZone;
  const fence=()=>({recordType:'QuietNoteEdit',recordName:retentionFence,zoneID:responseZone(),recordChangeTag:tag,fields:{note:{value:generation}}});
  const err=(recordName,serverErrorCode)=>({recordName,serverErrorCode});
  const send=async(urlString,options)=>{
    assert.ok(available,'a stale account attempted a network request');
    const url=new URL(urlString);
    if(url.hostname===assetHost){
      assert.equal(options.method,'POST');
      assert.equal(url.search,'');
      if(failWrite)throw Error('synthetic upload unavailable');
      const id=url.pathname.split('/').pop();
      const bytes=Buffer.from(await options.body.arrayBuffer());
      assert.deepEqual(bytes,Buffer.from(editsById.get(id).data,'base64'));
      receipts.set(id,bytes);
      return json({singleFile:{receipt:id,size:bytes.length}});
    }
    assert.equal(url.origin,'https://api.apple-cloudkit.com');
    assert.equal(url.searchParams.get('ckWebAuthToken'),'synthetic-session');
    assert.ok(url.pathname.startsWith(path+'/'));
    const body=JSON.parse(options.body);
    const action=url.pathname.slice(path.length+1);
    if(action==='zones/lookup'){
      assert.deepEqual(body.zones,[zoneID]);
      return json({zones:[{zoneID:foreignZone?{...cloudZone,zoneName:'different'}:cloudZone,atomic}]});
    }
    assert.deepEqual(body.zoneID,zoneID);
    if(action==='records/lookup'){
      const [{recordName}]=body.records;
      assert.deepEqual(body.desiredKeys,recordName===retentionFence?['note']:['note','digest','update']);
      if(recordName===retentionFence)return json({records:[generation?fence():err(recordName,'NOT_FOUND')]});
      assert.ok(editsById.has(recordName));
      const record=records.get(recordName)?.metadata;
      const reply=record&&staleReadback?{...record,fields:{...record.fields,digest:{value:'incorrect'}}}:record;
      if(readonlyMidflight)available=false;
      return json({records:[reply??err(recordName,'NOT_FOUND')]});
    }
    if(action==='assets/upload'){
      tokens++;
      const reply=body.tokens.map(({recordName,recordType,fieldName})=>{
        assert.ok(editsById.has(recordName));
        assert.equal(recordType,'QuietNoteEdit');
        assert.equal(fieldName,'update');
        return {url:`https://${assetHost}/fixture/${recordName}`};
      });
      if(race){generation=concurrent;tag='tag-'+ ++span;}
      return json({tokens:reply});
    }
    assert.equal(action,'records/modify');
    assert.equal(body.atomic,true);
    const version=body.operations.at(-1);
    const content=body.operations.slice(0,-1);
    assert.equal(version.record.recordName,retentionFence);
    assert.equal(version.record.recordType,'QuietNoteEdit');
    assert.deepEqual(Object.keys(version.record.fields),['note']);
    assert.notEqual(version.record.fields.note.value,generation);
    if(race){
      assert.ok(version.operationType==='create'||version.record.recordChangeTag!==tag);
      return json({records:[...content.map(({record})=>err(record.recordName,'BATCH_REQUEST_FAILED')),err(retentionFence,'CONFLICT')]});
    }
    assert.equal(version.operationType,generation?'update':'create');
    assert.equal(version.record.recordChangeTag,generation?tag:undefined);
    const accepted=content.map(({operationType,record})=>{
      const id=record.recordName, intended=editsById.get(id), bytes=receipts.get(id);
      assert.equal(operationType,'create');
      assert.ok(!records.has(id)&&intended&&bytes);
      assert.equal(record.recordType,'QuietNoteEdit');
      assert.equal(record.fields.note.value,intended.note);
      assert.equal(record.fields.digest.value,bytesDigest(bytes));
      assert.equal(record.fields.update.value.receipt,id);
      if(intended.note===assetScope){
        assert.equal(record.fields.assetIndex.type,'BYTES');
        assert.deepEqual(Buffer.from(record.fields.assetIndex.value,'base64'),bytes.subarray(0,bytes.indexOf(10)));
      }else assert.equal(record.fields.assetIndex,undefined);
      const metadata={...record,zoneID:responseZone(),recordChangeTag:`record-${id}`,fields:{...record.fields,
        update:{value:{downloadURL:'https://cvws.icloud-content.com/update.bin'}}}};
      records.set(id,{metadata,bytes});
      return metadata;
    });
    generation=version.record.fields.note.value;
    tag='tag-'+ ++span;
    commits++;
    if(loseAck)throw Error('synthetic receipt was lost after commit');
    return json({records:[...accepted,fence()]});
  };
  const context={window:{crypto,Blob,FormData,File},crypto,Blob,FormData,File,URL,URLSearchParams,Headers,Request,Response,
    console:{...console,warn(){}},setTimeout:(callback,delay,...args)=>setTimeout(callback,delay,...args).unref(),
    clearTimeout,fetch:()=>{throw Error('No external network in fixture');}};
  runInNewContext(sdk,context);
  context.CloudKit.configure({locale:'zh-cn',services:{fetch:send},containers:[{containerIdentifier,
    environment:'development',apiTokenAuth:{apiToken:'synthetic-api',ckWebAuthToken:'synthetic-session',persist:false},
  }]});
  const container=context.CloudKit.getContainer(containerIdentifier);
  const db=guest?container.sharedCloudDatabase:container.privateCloudDatabase;
  return {
    commit:expectedGeneration=>commitSharedEdits({db,zoneID,expectedGeneration,available:()=>available,
      matchesZone:zone=>zone.zoneName===cloudZone.zoneName&&zone.ownerRecordName===owner},edits),
    faults(options){
      ({atomic=true,available=true,failWrite=false,loseAck=false,race=false,staleReadback=false,foreignZone=false,readonlyMidflight=false}=options);
      ({omitRecordZone=false,foreignRecordZone=false}=options);
      if(options.empty)generation=null;
    },
    state:()=>({count:records.size,commits,tokens,generation}),
    readback:()=>[...records].map(([id,{metadata,bytes}])=>({id,note:metadata.fields.note.value,data:bytes.toString('base64')})),
  };
}

for(const guest of [false,true]){
  const role=guest?'shared database participant':'private database owner';
  test(`${role}: atomic create/update, original edit bytes, and idempotent retry after lost acknowledgement`,async()=>{
    const cloud=cloudFixture(guest);
    if(guest)cloud.faults({empty:true,loseAck:true});
    else cloud.faults({loseAck:true});
    const generation=guest?null:initial;
    await assert.rejects(()=>cloud.commit(generation));
    assert.equal(cloud.state().commits,1);
    assert.equal(cloud.state().count,edits.length);
    cloud.faults({});
    const ack=await cloud.commit(generation);
    assert.deepEqual(ack,{uploaded:edits.map(e=>e.id),needsRefresh:true});
    assert.equal(cloud.state().commits,1);
    assert.equal(cloud.state().tokens,1);
    assert.deepEqual(cloud.readback(),edits);
    if(process.env.FEINOTES_WRITE_READBACK)await writeFile(`${process.env.FEINOTES_WRITE_READBACK}-${guest?'guest':'owner'}.json`,JSON.stringify(cloud.readback()));
  });

  test(`${role}: stale or concurrent retention generation never commits changes`,async()=>{
    const cloud=cloudFixture(guest);
    assert.deepEqual(await cloud.commit(concurrent),{uploaded:[],needsRefresh:true});
    assert.equal(cloud.state().tokens,0);
    cloud.faults({race:true});
    assert.deepEqual(await cloud.commit(initial),{uploaded:[],needsRefresh:true});
    assert.equal(cloud.state().count,0);
    assert.equal(cloud.state().commits,0);
    assert.equal(cloud.state().generation,concurrent);
    cloud.faults({});
    assert.deepEqual(await cloud.commit(concurrent),{uploaded:edits.map(e=>e.id),needsRefresh:true});
    assert.deepEqual(cloud.readback(),edits);
  });
}

test('failed upload, wrong zone, non-atomic zone, or revoked edit session cannot commit',async()=>{
  for(const [fault,error] of [[{atomic:false},/atomic/],[{foreignZone:true},/atomic/],
    [{readonlyMidflight:true},/access changed/],[{failWrite:true},undefined]]){
    const cloud=cloudFixture(true);
    cloud.faults(fault);
    await assert.rejects(()=>cloud.commit(initial),error);
    assert.equal(cloud.state().count,0);
    assert.equal(cloud.state().commits,0);
  }
});

test('an inconsistent readback cannot acknowledge the queued edit',async()=>{
  const cloud=cloudFixture(true);
  cloud.faults({staleReadback:true});
  await assert.rejects(()=>cloud.commit(initial),/does not match the queued edit/);
  assert.equal(cloud.state().commits,1);
  cloud.faults({});
  assert.deepEqual(await cloud.commit(initial),{uploaded:edits.map(e=>e.id),needsRefresh:true});
  assert.equal(cloud.state().commits,1);
});

test('a scoped real-style response may omit record zone IDs, but an explicit foreign ID blocks writing',async()=>{
  const cloud=cloudFixture(false);
  cloud.faults({foreignRecordZone:true});
  await assert.rejects(()=>cloud.commit(initial),/different shared zone/);
  assert.equal(cloud.state().commits,0);
  cloud.faults({omitRecordZone:true});
  assert.deepEqual(await cloud.commit(initial),{uploaded:edits.map(e=>e.id),needsRefresh:true});
  assert.deepEqual(cloud.readback(),edits);
});

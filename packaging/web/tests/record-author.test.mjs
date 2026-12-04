import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {test} from 'node:test';
import {createRecordAuthorReader} from '../www/shared-presence.js';

test('attribute only matching CloudKit authors and keep the ID scoped to the shared root', async () => {
  const root='00000000-0000-0000-0000-000000000001';
  const owner='_verifiedOwner';
  let active=true;
  let directoryReads=0;
  const readNames=async()=>{directoryReads++;return new Map([[owner,'林夏']]);};
  const author=createRecordAuthorReader({root,owner,owned:true,active:()=>active,readNames});
  const record=(creator,modifier)=>({created:{userRecordName:creator},modified:{userRecordName:modifier}});
  assert.equal(await author.read(record(owner,'_other')),undefined);
  assert.equal(await author.read({created:{userRecordName:owner}}),undefined);
  assert.equal(directoryReads,0);
  const hash=value=>createHash('sha256').update(value).digest('hex');
  const expected=hash(root+':'+hash(owner)).slice(0,32);
  assert.deepEqual(await author.read(record('_defaultOwner',owner)),{id:expected,name:'林夏',owner:true});
  assert.equal(await author.identity(owner),expected);
  assert.equal((await author.read(record('_other','_other'))).name,null);
  assert.equal(directoryReads,1);
  const different=createRecordAuthorReader({root:root+'x',owner,owned:false,active:()=>active,readNames});
  assert.notEqual(await different.identity(owner),expected);
  active=false;
  assert.equal(await author.read(record(owner,owner)),undefined);
});

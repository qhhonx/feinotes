import {test} from 'node:test';
import assert from 'node:assert/strict';
import {decodeObjectId,encodeObjectLink,personalScope,sharedScope,scopeMatches,prefix} from '../www/object-link.js';

test('object links match the native vectors for personal and shared scopes',async()=>{
  const owner='_syntheticObjectOwner';
  const object='2b5779cc-07c7-49bb-a58b-703e58793d20';
  const root='34a16d93-954c-427a-a523-c8676d030dff';
  const shared={owner,root,folder:true};
  const ownerScope=await sharedScope({...shared,owned:true});
  const memberScope=await sharedScope(shared);
  assert.deepEqual(ownerScope,memberScope);
  assert.notDeepEqual(memberScope,await sharedScope({...shared,owner:'_otherOwner'}));
  for(const [kind,scope,expected] of [
    [1,await personalScope(owner,'QuietLibraryEdits-v4'),'ER6SW-JTRIWZXlgDVjTGZikrV3nMB8dJu6WLcD5YeT0g'],
    [1,await personalScope(owner,'QuietLibraryEdits-v4-QA-500c45bb-fd8d-4f33-b192-afcf82794a7c'),'ESxibyuzRyG9js7Ayh7U1oMrV3nMB8dJu6WLcD5YeT0g'],
    [2,ownerScope,'EpuKKYPY_gt4OG13H5JOTrwrV3nMB8dJu6WLcD5YeT0g'],
  ]){
    assert.equal(encodeObjectLink(kind,scope,object),prefix+expected);
    const decoded=decodeObjectId(expected);
    assert.equal(decoded.kind,kind);
    assert.equal(decoded.object,object);
    assert.ok(scopeMatches(scope,decoded));
    assert.equal(decodeObjectId(expected+'&type=folder'),null);
  }
});

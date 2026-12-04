import init,{protocol_checks} from './wasm/feinotes.js';
import {openDatabase,readLibrary,writeLibrary} from './storage.js';
document.getElementById('run').onclick=async()=>{
 const out=document.getElementById('results');out.textContent='正在加载 WASM…';
 try{
  await init();const rows=JSON.parse(protocol_checks());
  const db=await new Promise((resolve,reject)=>{const r=indexedDB.open('feinotes-browser-acceptance',1);r.onupgradeneeded=()=>r.result.createObjectStore('libraries');r.onsuccess=()=>resolve(r.result);r.onerror=()=>reject(r.error);});
  const key='synthetic-transaction';await writeLibrary(db,key,'confirmed');
  await new Promise(resolve=>{const tx=db.transaction('libraries','readwrite');tx.objectStore('libraries').put('unconfirmed',key);tx.onabort=resolve;tx.abort();});
  if(await readLibrary(db,key)!=='confirmed')throw new Error('Aborted transaction was committed');
  rows.push('PASS: IndexedDB aborted transaction retains the confirmed snapshot');
  db.close();out.textContent=rows.join('\n');
 }catch(e){out.textContent='FAIL: '+(e.message||String(e));console.error(e);}
};

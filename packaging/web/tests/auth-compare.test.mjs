import {strict as assert} from 'node:assert';
import {readFile} from 'node:fs/promises';
import {test} from 'node:test';
import vm from 'node:vm';
import {createCredentialObserver,responseRouteSummary,responseSummary} from '../www/auth-diagnostics.mjs';

const origin='https://feinotes-web-mvp.vercel.app';
const containerIdentifier='iCloud.app.feinotes.mac';
const endpoint='https://api.apple-cloudkit.com/database/1/'+containerIdentifier+'/development/public/users/caller';
const apiToken='SYNTHETIC_API';
const callbackToken='SYNTHETIC_CALLBACK';
const refreshToken='SYNTHETIC_REFRESH';
const identity={userRecordName:'SYNTHETIC_USER'};
const uuid='12345678-1234-4234-8234-123456789abc';
const challenge=()=>new Response(JSON.stringify({serverErrorCode:'AUTHENTICATION_REQUIRED',uuid}),{
  status:421,headers:{'Content-Type':'application/json'},
});
const accepted=()=>new Response('{}',{headers:{'X-Apple-CloudKit-Web-Auth-Token':refreshToken}});
const script=(await readFile(new URL('../www/auth-compare.js',import.meta.url),'utf8')).replace(/^import .+;$/m,'');
const tick=()=>new Promise(setImmediate);
const reportKey=account=>'fei-cloudkit-compare-v1:report:'+account;
const sessionKey=account=>'fei-cloudkit-compare-v1:session:'+account;

function openPage(account,storage,{reload=false,traffic=()=>challenge()}={}){
  const nodes=new Map(),events=new Map(),seen=[];
  const element=()=>({textContent:'',events:{},setAttribute(){},addEventListener(name,fn){this.events[name]=fn}});
  const document={getElementById(name){if(!nodes.has(name))nodes.set(name,element());return nodes.get(name)},
    createElement:element,head:{append(script){queueMicrotask(()=>script.onload());}}};
  const fetch=async url=>{
    if(url==='./config.json')return {ok:true,json:async()=>({environment:'development',containerIdentifier,apiToken})};
    seen.push(url);
    return traffic(url);
  };
  let config,resolveIdentity;
  const window={fetch,sessionStorage:{getItem:key=>storage.get(key)??null,setItem:(key,value)=>storage.set(key,value),removeItem:key=>storage.delete(key)},
    addEventListener(name,fn){events.set(name,fn);}};
  async function identify(){
    const store=config.services.authTokenStore;
    const url=new URL(endpoint);
    url.searchParams.set('ckAPIToken',apiToken);
    const token=store.getToken(containerIdentifier);
    if(token)url.searchParams.set('ckWebAuthToken',token);
    const response=await config.services.fetch(url.href);
    const updated=response.headers.get('X-Apple-CloudKit-Web-Auth-Token');
    if(token&&updated)store.putToken(containerIdentifier,updated);
    return response.ok?identity:null;
  }
  const container={whenUserSignsIn(){return new Promise(resolve=>{resolveIdentity=resolve;});},setUpAuth:identify};
  vm.runInNewContext(script,{
    window,document,fetch,location:{origin,href:origin+'/auth-compare.html?account='+account,reload(){}},
    performance:{getEntriesByType:()=>[{type:reload?'reload':'navigate'}]},
    CloudKit:{VERSION:'2.6.4',configure(value){config=value;},getDefaultContainer:()=>container},
    URL,AbortSignal,setTimeout,clearTimeout,createCredentialObserver,responseRouteSummary,responseSummary,
  });
  return {nodes,events,seen,report:()=>JSON.parse(nodes.get('diagnostic-report').textContent),async login(){
    nodes.get('apple-sign-in-button').events.click({});
    events.get('message')({origin:'https://other.example',data:{ckSession:callbackToken}});
    assert.equal(this.report().first.callback,null);
    events.get('message')({origin:'https://cdn.apple-cloudkit.com',data:{ckSession:callbackToken,status:0}});
    assert.equal(config.containers[0].apiTokenAuth.persist,true);
    config.services.authTokenStore.putToken(containerIdentifier,callbackToken);
    const result=await identify();
    if(result)resolveIdentity(result);
    await tick();
  }};
}

test('records first and reload successes and clears the SDK session after reload',async()=>{
  const storage=new Map();
  const start=openPage('us',storage,{traffic:url=>url.includes(callbackToken)?accepted():challenge()});
  await tick();
  assert.equal(start.report().baseline.httpStatus,421);
  assert.equal(start.report().first.request,null);
  await start.login();
  const first=start.report().first;
  assert.equal(first.request.httpStatus,200);
  assert.equal(first.request.sessionMatchesLatestCallback,true);
  assert.equal(first.sdkIdentity,true);
  assert.equal(start.nodes.get('reload').disabled,false);
  assert.equal(JSON.parse(storage.get(sessionKey('us'))).token,refreshToken);
  const reloaded=openPage('us',storage,{reload:true,traffic:url=>url.includes(refreshToken)?accepted():challenge()});
  await tick();
  const report=reloaded.report();
  assert.deepEqual(report.first,first);
  assert.equal(report.reload.request.httpStatus,200);
  assert.equal(report.reload.request.sessionPresent,true);
  assert.equal(report.reload.storedSessionPresent,true);
  assert.equal(report.reload.sdkIdentity,true);
  assert.equal(storage.has(sessionKey('us')),false);
  assert.equal(reloaded.nodes.get('reload').disabled,true);
  for(const credential of [apiToken,callbackToken,refreshToken,identity.userRecordName])assert.equal(storage.get(reportKey('us')).includes(credential),false);
  const reloadedAgain=openPage('us',storage,{reload:true});
  await tick();
  assert.equal(reloadedAgain.seen.length,0);
  assert.deepEqual(reloadedAgain.report(),report);
});

test('preserves first and reload 421s with a session and keeps the account runs isolated',async()=>{
  const storage=new Map([[sessionKey('us'),JSON.stringify({token:refreshToken,expiresAt:Date.now()+60000})]]);
  const start=openPage('cn',storage);
  await tick();
  await start.login();
  assert.equal(start.report().first.request.httpStatus,421);
  assert.equal(start.report().first.request.requestUUID,uuid);
  assert.equal(start.report().first.sdkIdentity,null);
  assert.equal(start.nodes.get('reload').disabled,false);
  const reloaded=openPage('cn',storage,{reload:true});
  await tick();
  assert.equal(reloaded.report().reload.request.sessionPresent,true);
  assert.equal(reloaded.report().reload.request.httpStatus,421);
  assert.equal(reloaded.report().reload.sdkIdentity,false);
  assert.equal(storage.has(sessionKey('cn')),false);
  assert.equal(storage.has(sessionKey('us')),true);
});

test('reports no saved session distinctly and preserves a real first result',async()=>{
  const storage=new Map();
  const start=openPage('cn',storage);
  await tick();
  await start.login();
  storage.delete(sessionKey('cn'));
  const reloaded=openPage('cn',storage,{reload:true});
  await tick();
  assert.equal(reloaded.report().reload.storedSessionPresent,false);
  assert.equal(reloaded.report().reload.request.sessionPresent,false);
  assert.match(reloaded.nodes.get('reload-result').textContent,/没有可恢复会话/);
  assert.equal(reloaded.report().first.request.sessionPresent,true);
});

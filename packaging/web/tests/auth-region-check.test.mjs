import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createRegionRun} from '../www/auth-region-check.mjs';

const endpoint='https://ckdatabasews.icloud.com.cn/database/1/iCloud.app.feinotes.mac/development/public/users/current';
const origin='https://feinotes-web-mvp.vercel.app';
const relay='https://cdn.apple-cloudkit.com';
const token='SYNTHETIC_API',session='SYNTHETIC_SESSION',identity='SYNTHETIC_USER';
const login='https://idmsa.apple.com/appleauth/auth/signin?fixture=SYNTHETIC_CHALLENGE';
const popup={};
const callback={origin:relay,source:popup,data:{status:0,ckSession:session,appInfo:{DevPostMsgOrigin:origin}}};

function fixtureResponse(url,status,data,redirected=false){
  const response=new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json'}});
  Object.defineProperties(response,{url:{value:url},redirected:{value:redirected}});
  return response;
}
function fixture({challenge=login,postStatus=200,postBody={userRecordName:identity},redirected=false}={}){
  const requests=[],observed=[];
  const run=createRegionRun({apiToken:token,onChange:snapshot=>observed.push(snapshot),fetcher:async(url,options)=>{
    requests.push({url,options});
    const used=new URL(url).searchParams.has('ckWebAuthToken');
    return used?fixtureResponse(url,postStatus,postBody,redirected):
      fixtureResponse(url,421,{serverErrorCode:'AUTHENTICATION_REQUIRED',redirectURL:challenge});
  }});
  return {run,requests,observed};
}

test('keeps both identity requests on the exact CN endpoint and consumes the callback once',async()=>{
  const {run,requests,observed}=fixture();
  assert.equal(await run.initialize(),true);
  assert.equal(run.authorize(url=>{assert.equal(url,login);return popup;}),true);
  assert.equal(await run.message({...callback,source:{}}),false);
  assert.equal(await run.message({...callback,origin:'https://evil.example'}),false);
  assert.equal(await run.message({...callback,data:{...callback.data,status:1}}),false);
  assert.equal(await run.message({...callback,data:{...callback.data,appInfo:{DevPostMsgOrigin:'https://evil.example'}}}),false);
  assert.equal(await run.message({...callback,data:{...callback.data,ckWebAuthToken:'conflict'}}),false);
  assert.equal(requests.length,1);
  assert.deepEqual(await Promise.all([run.message(callback),run.message(callback)]),[true,false]);
  assert.equal(requests.length,2);
  assert.equal(new URL(requests[0].url).searchParams.has('ckWebAuthToken'),false);
  assert.equal(new URL(requests[1].url).searchParams.get('ckWebAuthToken'),session);
  for(const {url,options} of requests){
    const parsed=new URL(url);
    assert.equal(parsed.origin+parsed.pathname,endpoint);
    assert.equal(options.credentials,'omit');
    assert.equal(options.redirect,'error');
    assert.equal(options.referrerPolicy,'no-referrer');
  }
  assert.equal(observed.at(-1).requests[1].identityReturned,true);
  for(const secret of [token,session,identity,login]){
    assert.equal(JSON.stringify(observed).includes(secret),false);
  }
});

test('refuses a login destination outside Apple',async()=>{
  const {run,requests}=fixture({challenge:'https://idmsa.apple.com.evil.example/authorize'});
  assert.equal(await run.initialize(),false);
  assert.throws(()=>run.authorize(()=>popup),/No unused challenge/);
  assert.equal(requests.length,1);
});

test('separates an HTTP response from a returned identity',async()=>{
  for(const config of [
    {postStatus:421,postBody:{serverErrorCode:'AUTHENTICATION_REQUIRED'}},
    {postStatus:200,postBody:{}},
    {postStatus:200,redirected:true},
  ]){
    const {run,observed}=fixture(config);
    assert.equal(await run.initialize(),true);
    run.authorize(()=>popup);
    await run.message(callback);
    assert.notEqual(observed.at(-1).requests[1].identityReturned,true);
  }
});

'use strict';
import {createCredentialObserver,responseRouteSummary,responseSummary} from './auth-diagnostics.mjs?v=4';
const state=document.getElementById('state'),steps=document.getElementById('steps');
let phase='站点配置';
let authStarted=false,callbackSeen=false,authorized=false,leftForAuth=false;
let attempt=0,sequence=0,credentials=null;
const report={version:4,environment:'development',scope:'current_page_observed_identity_requests_only',startedAt:new Date().toISOString(),callbacks:[],requests:[]};
const nativeFetch=window.fetch.bind(window);
function renderReport(){document.getElementById('diagnostic-report').textContent=JSON.stringify(report,null,2);}
function show(text){state.textContent=text;}
function step(text){const li=document.createElement('li');li.textContent=text;steps.append(li);}
function failed(){show(`检查未完成：${phase}。请保留页面提示，暂时不用重复登录。`);step('未取得有效的 CloudKit 身份授权。');}
function signedIn(){authorized=true;authStarted=false;show('CloudKit 身份授权成功。尚未读取文档。');step('Apple 官方 SDK 已取得开发容器的用户身份。');}
window.addEventListener('unhandledrejection',event=>{event.preventDefault();failed();});
window.addEventListener('message',event=>{
  if(event.origin!=='https://cdn.apple-cloudkit.com')return;
  if(event.data?.errorMessage==='unknownError'||event.data?.errorMessage==='accessError'){failed();return;}
  if(typeof event.data?.ckSession==='string'&&event.data.ckSession.length){
    callbackSeen=true;phase='回调后的 CloudKit 身份校验';
    report.callbacks.push({attempt,at:new Date().toISOString(),sessionPresent:true,...credentials?.callback(event.data,location.origin)});renderReport();
    step('已收到 Apple 授权回调消息。');
    show('Apple 授权消息已送达，正在等待 CloudKit 身份校验。');
  }
});
document.getElementById('apple-sign-in-button').addEventListener('click',()=>{
  ++attempt;
  credentials?.beginAttempt();
  authStarted=true;callbackSeen=false;authorized=false;leftForAuth=false;
  phase='Apple 授权';
  show('正在等待 Apple 授权窗口。完成后请返回本页查看结果。');
  step('已请求打开 Apple 官方授权窗口。');
},true);
function leftPage(){if(authStarted)leftForAuth=true;}
function returned(){
  if(!authStarted||!leftForAuth)return;
  const returningAttempt=attempt;
  setTimeout(()=>{if(returningAttempt===attempt&&authStarted&&!callbackSeen&&!authorized){show('已返回检查页，尚未收到 Apple 授权回调消息。');step('返回页面时尚未收到授权消息。');}},2000);
}
window.addEventListener('blur',leftPage);
window.addEventListener('focus',returned);
document.addEventListener('visibilitychange',()=>{if(document.hidden)leftPage();else returned();});
async function observedFetch(input,options){
  const summary=credentials?.request(input,options,location.href);
  const request=summary?{sequence:++sequence,attempt,at:new Date().toISOString(),afterCallback:callbackSeen,...summary}:null;
  if(request){report.requests.push(request);renderReport();step(`身份请求 #${request.sequence}：${request.afterCallback?'回调后':'初始化或等待授权'}；会话${request.sessionPresent?'已携带':'未携带'}；API 凭据${request.apiTokenPresent?'已携带':'未携带'}。`);}
  let response;
  try{response=await nativeFetch(input,options);}
  catch(error){if(request){request.networkError=true;renderReport();step(`身份请求 #${request.sequence}：未取得 HTTP 响应。`);if(request.attempt===attempt&&request.afterCallback)show('Apple 授权消息已送达，但 CloudKit 身份请求未完成。');}throw error;}
  if(request){
    request.httpStatus=response.status;Object.assign(request,responseRouteSummary(response,input,location.href));renderReport();
    step(`CloudKit 身份接口 #${request.sequence}：HTTP ${response.status}${request.afterCallback?'（收到授权回调后）':'（初始化或等待授权）'}。`);
    if(request.attempt===attempt&&request.afterCallback&&response.status===421)show('已收到 Apple 授权回调，但 CloudKit 身份接口仍返回 421（需要授权）。');
    else if(request.attempt===attempt&&request.afterCallback&&response.status>=400)show(`已收到 Apple 授权回调，但 CloudKit 身份接口返回 HTTP ${response.status}。`);
    void responseSummary(response).then(metadata=>{Object.assign(request,metadata);renderReport();step(`身份请求 #${request.sequence}：错误码 ${metadata.serverErrorCode||'未提供或不可读取'}；请求 UUID ${metadata.requestUUID||'未提供或浏览器未暴露'}。`);}).catch(()=>{request.metadataUnavailable=true;renderReport();});
  }
  return response;
}
async function start(){
  if(location.origin!=='https://feinotes-web-mvp.vercel.app')throw new Error('Unsupported diagnostic origin');
  const response=await fetch('./config.json',{cache:'no-store',signal:AbortSignal.timeout(10000)});
  if(!response.ok)throw new Error('Missing configuration');
  const config=await response.json();
  if(config.environment!=='development'||config.containerIdentifier!=='iCloud.app.feinotes.mac'||!config.apiToken)throw new Error('Unexpected diagnostic configuration');
  credentials=createCredentialObserver(config.apiToken);
  phase='Apple 组件加载';
  await new Promise((resolve,reject)=>{const script=document.createElement('script');const deadline=setTimeout(()=>reject(new Error('SDK deadline')),15000);script.src='https://cdn.apple-cloudkit.com/ck/2/cloudkit.js';script.onload=()=>{clearTimeout(deadline);resolve();};script.onerror=()=>{clearTimeout(deadline);reject(new Error('SDK unavailable'));};document.head.append(script);});
  step('已载入 Apple 官方 CloudKit SDK。');
  const sdkLabel=value=>typeof value==='string'&&/^[A-Za-z0-9._-]{1,80}$/.test(value)?value:null;
  report.sdkVersion=sdkLabel(CloudKit.VERSION);report.sdkBuild=sdkLabel(CloudKit.BUILD_VERSION);renderReport();
  CloudKit.configure({locale:'zh-cn',services:{fetch:observedFetch},containers:[{containerIdentifier:config.containerIdentifier,environment:'development',apiTokenAuth:{apiToken:config.apiToken,persist:false}}]});
  const container=CloudKit.getDefaultContainer();
  phase='CloudKit 身份初始化';
  container.whenUserSignsIn().then(signedIn).catch(failed);
  let deadline;
  try{
    const identity=await Promise.race([container.setUpAuth(),new Promise((_,reject)=>{deadline=setTimeout(()=>reject(new Error('Initialization deadline')),20000);})]);
    if(identity)signedIn();
    else{show('尚未取得 CloudKit 授权，可以使用下方 Apple 按钮登录。');step('官方 SDK 已完成初始化，当前未登录 CloudKit。');}
  }finally{clearTimeout(deadline);}
}
renderReport();
start().catch(failed);

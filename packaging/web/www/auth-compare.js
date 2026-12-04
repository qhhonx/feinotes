import {createCredentialObserver,responseRouteSummary,responseSummary} from './auth-diagnostics.mjs?v=4';

const site='https://feinotes-web-mvp.vercel.app';
const containerIdentifier='iCloud.app.feinotes.mac';
const byId=id=>document.getElementById(id);
const account=new URL(location.href).searchParams.get('account');
const labels=new Map([['cn','大陆账号'],['us','美区账号']]);
const now=()=>new Date().toISOString();
const chinaDay=()=>new Date().toLocaleDateString('sv-SE',{timeZone:'Asia/Shanghai'});

if(labels.has(account))run(account).catch(()=>{
  byId('state').textContent='检查页无法启动。请确认网络和当前标签页可以使用浏览器会话存储。';
});

async function run(account){
  const label=labels.get(account);
  document.title=`飞记 · CloudKit 同日对照（${label}）`;
  byId('account-'+account).setAttribute('aria-current','page');
  byId('run').hidden=false;
  const state=byId('state'),signIn=byId('apple-sign-in-button'),reloadButton=byId('reload');
  const resetButton=byId('reset'),storage=window.sessionStorage;
  const reportKey='fei-cloudkit-compare-v1:report:'+account;
  const tokenKey='fei-cloudkit-compare-v1:session:'+account;
  const nativeFetch=window.fetch.bind(window);
  const show=text=>{state.textContent=text;};
  const day=chinaDay();
  let previous;
  try{previous=JSON.parse(storage.getItem(reportKey));}catch{}
  const reload=performance.getEntriesByType('navigation')[0]?.type==='reload'&&
    previous?.day===day&&Boolean(previous.first?.clickedAt);
  const report=reload?previous:{
    version:1,environment:'development',containerIdentifier,accountLabel:account,day,
    startedAt:now(),baseline:null,first:{clickedAt:null,callback:null,request:null,sdkIdentity:null,outcome:null,completedAt:null},
    reload:{startedAt:null,storedSessionPresent:null,request:null,sdkIdentity:null,outcome:null,completedAt:null},
  };
  const first=report.first,restored=report.reload;
  let activeToken=null;
  if(reload&&!restored.completedAt){
    try{
      const stored=JSON.parse(storage.getItem(tokenKey));
      if(stored?.expiresAt>Date.now()&&typeof stored.token==='string')activeToken=stored.token;
    }catch{}
    restored.startedAt=now();
    restored.storedSessionPresent=Boolean(activeToken);
    restored.request=null;
    if(!first.completedAt){
      first.outcome=first.callback?'身份检查中断':'刷新前未收到回调';
      first.completedAt=now();
    }
  }
  if(!activeToken)storage.removeItem(tokenKey);
  const authTokenStore={
    getToken(){return activeToken;},
    putToken(_container,token){
      activeToken=token??null;
      if(!activeToken||restored.completedAt)storage.removeItem(tokenKey);
      else storage.setItem(tokenKey,JSON.stringify({token:activeToken,expiresAt:Date.now()+15*60*1000}));
    },
  };

  function render(){
    for(const [name,row] of [['first',first],['reload',restored]]){
      const request=row.request;
      const http=request?.httpStatus!=null?`HTTP ${request.httpStatus}`:null;
      let pending=name==='first'?'待登录':'待刷新';
      if(name==='first'&&first.clickedAt)pending=first.callback?'正在校验身份':'等待 Apple 回调';
      if(name==='reload'&&restored.startedAt)pending='正在检查会话';
      byId(name+'-result').textContent=[http,row.outcome??pending,request?.serverErrorCode].filter(Boolean).join(' · ');
      byId(name+'-session').textContent=request?request.sessionPresent?'已携带':'未携带':'—';
    }
    reloadButton.disabled=reload||!first.completedAt;
    resetButton.hidden=!restored.completedAt;
    byId('diagnostic-report').textContent=JSON.stringify(report,null,2);
    storage.setItem(reportKey,JSON.stringify(report));
  }

  resetButton.addEventListener('click',()=>{
    storage.removeItem(reportKey);
    storage.removeItem(tokenKey);
    location.reload();
  });
  reloadButton.addEventListener('click',()=>location.reload());
  signIn.hidden=Boolean(reload);
  render();
  if(restored.completedAt){show('本轮检查完成。可以展开报告，或关闭此标签页。');return;}
  if(location.origin!==site)throw new Error('Unexpected origin');

  let ready=false,signInDeadline,returnDeadline;
  let firstRequestFinished=false,reloadMetadata=Promise.resolve();
  function completeFirst(outcome){
    if(first.completedAt)return;
    clearTimeout(signInDeadline);
    clearTimeout(returnDeadline);
    first.outcome=outcome;
    first.completedAt=now();
    render();
    show('首次结果已记录。请点「刷新并检查会话」。');
  }
  function finishFirstIfReady(){
    const request=first.request;
    if(!firstRequestFinished||!request)return;
    if(request.networkError)completeFirst('未取得 HTTP 响应');
    else if(request.httpStatus>=400)completeFirst('CloudKit 未接受授权');
    else if(first.sdkIdentity===true)completeFirst('SDK 已取得用户身份');
  }
  async function completeReload(identity,outcome){
    await reloadMetadata;
    restored.sdkIdentity=identity;
    restored.outcome=outcome;
    restored.completedAt=now();
    storage.removeItem(tokenKey);
    render();
    show('本轮检查完成。可以展开报告，或关闭此标签页。');
  }

  if(!reload){
    window.addEventListener('message',event=>{
      if(event.origin!=='https://cdn.apple-cloudkit.com'||!first.clickedAt||first.completedAt)return;
      if(typeof event.data?.ckSession==='string'&&event.data.ckSession.length){
        const flags=observer.callback(event.data,site);
        first.callback={at:now(),...flags};
        render();
        show('已收到 Apple 回调，正在校验 CloudKit 身份。');
      }else if(['unknownError','accessError'].includes(event.data?.errorMessage)){
        completeFirst('Apple 授权窗口返回错误');
      }
    });
    signIn.addEventListener('click',event=>{
      if(!ready||first.clickedAt){
        event.preventDefault();
        event.stopImmediatePropagation();
        return;
      }
      first.clickedAt=now();
      observer.beginAttempt();
      render();
      show(`请在 Apple 窗口确认选择${label}，完成后返回本页。`);
      signInDeadline=setTimeout(()=>completeFirst(first.callback?'身份检查超时':'超时未收到 Apple 回调'),120000);
    },true);
    window.addEventListener('focus',()=>{
      if(!first.clickedAt||first.completedAt||first.callback)return;
      clearTimeout(returnDeadline);
      returnDeadline=setTimeout(()=>{
        if(!first.callback&&!first.completedAt)show('已返回本页，仍在等待 Apple 回调。');
      },2500);
    });
  }

  show(reload?'正在刷新后的页面检查 CloudKit 会话…':'正在加载 Apple 登录组件…');
  const configResponse=await fetch('./config.json',{cache:'no-store',signal:AbortSignal.timeout(10000)});
  if(!configResponse.ok)throw new Error('Missing configuration');
  const config=await configResponse.json();
  if(config.environment!==report.environment||config.containerIdentifier!==containerIdentifier||!config.apiToken)throw new Error('Unexpected configuration');
  const observer=createCredentialObserver(config.apiToken);

  async function observedFetch(input,options){
    const summary=observer.request(input,options,location.href);
    const request=summary?{at:now(),...summary}:null;
    let stage;
    if(request){
      if(reload&&!restored.request){restored.request=request;stage='reload';}
      else if(!reload&&first.clickedAt&&!first.completedAt&&!first.request&&(first.callback||request.sessionPresent)){
        first.request=request;stage='first';
      }else if(!reload&&!first.clickedAt&&!report.baseline){report.baseline=request;stage='baseline';}
    }
    let response;
    try{response=await nativeFetch(input,options);}
    catch(error){
      if(stage){request.networkError=true;render();}
      if(stage==='first'){firstRequestFinished=true;finishFirstIfReady();}
      throw error;
    }
    if(stage){
      Object.assign(request,{httpStatus:response.status},responseRouteSummary(response,input,location.href));
      const done=responseSummary(response).then(metadata=>Object.assign(request,metadata))
        .catch(()=>{request.metadataUnavailable=true;}).finally(()=>{
          render();
          if(stage==='first'){firstRequestFinished=true;finishFirstIfReady();}
        });
      if(stage==='reload')reloadMetadata=done;
    }
    return response;
  }
  await new Promise((resolve,reject)=>{
    const script=document.createElement('script');
    const deadline=setTimeout(()=>reject(new Error('SDK deadline')),15000);
    script.src='https://cdn.apple-cloudkit.com/ck/2/cloudkit.js';
    script.onload=()=>{clearTimeout(deadline);resolve();};
    script.onerror=()=>{clearTimeout(deadline);reject(new Error('SDK unavailable'));};
    document.head.append(script);
  });
  const sdkLabel=value=>typeof value==='string'&&/^[0-9A-Za-z._-]{1,80}$/.test(value)?value:null;
  report.sdkVersion=sdkLabel(CloudKit.VERSION);
  report.sdkBuild=sdkLabel(CloudKit.BUILD_VERSION);
  const quiet=()=>{};
  CloudKit.configure({
    locale:'zh-cn',services:{fetch:observedFetch,authTokenStore,logger:{info:quiet,log:quiet,warn:quiet,error:quiet}},
    containers:[{containerIdentifier,environment:report.environment,apiTokenAuth:{apiToken:config.apiToken,persist:true}}],
  });
  const container=CloudKit.getDefaultContainer();
  if(!reload)container.whenUserSignsIn().then(identity=>{
    if(!first.clickedAt||first.completedAt)return;
    first.sdkIdentity=Boolean(identity);
    finishFirstIfReady();
    render();
  }).catch(()=>{
    if(first.clickedAt&&!first.request)completeFirst('Apple 授权未完成');
  });

  let deadline;
  try{
    const identity=await Promise.race([
      container.setUpAuth(),
      new Promise((_,reject)=>{deadline=setTimeout(()=>reject(new Error('Auth deadline')),20000);}),
    ]);
    if(reload){
      const outcome=identity?'SDK 已恢复用户身份':
        !restored.storedSessionPresent?'刷新时没有可恢复会话':'SDK 未恢复用户身份';
      await completeReload(Boolean(identity),outcome);
    }else if(identity){
      show('初始化时已取得身份，本轮无法作为全新授权对照。请关闭此标签页再打开。');
      signIn.hidden=true;
    }else{
      ready=true;
      show(`现在可以使用${label}点击下方的 Apple 登录按钮。`);
    }
  }catch{
    if(reload)await completeReload(null,'刷新后身份检查未完成');
    else show('CloudKit 初始化失败。请保留页面信息。');
  }finally{
    clearTimeout(deadline);
    render();
  }
}

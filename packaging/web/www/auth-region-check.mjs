import {responseSummary} from './auth-diagnostics.mjs?v=4';

const site='https://feinotes-web-mvp.vercel.app';
const endpoint='https://ckdatabasews.icloud.com.cn/database/1/iCloud.app.feinotes.mac/development/public/users/current';
const authorizationOrigins=new Set(['https://idmsa.apple.com','https://cdn.apple-cloudkit.com']);
const relayOrigin='https://cdn.apple-cloudkit.com';

async function boundedJSON(response){
  if(Number(response.headers.get('Content-Length'))>16384)throw new Error('Unexpected response size');
  const value=await response.text();
  if(value.length>16384)throw new Error('Unexpected response size');
  return JSON.parse(value);
}

export function createRegionRun({apiToken,fetcher,onChange=()=>{}}){
  const result={host:new URL(endpoint).host,environment:'development',requests:[],callback:null};
  let challenge=null,popup=null,started=false,opened=false,consumed=false;
  function emit(){onChange(JSON.parse(JSON.stringify(result)));}
  async function requestIdentity(session){
    const url=new URL(endpoint);
    url.searchParams.set('ckAPIToken',apiToken);
    if(session)url.searchParams.set('ckWebAuthToken',session);
    const row={at:new Date().toISOString(),afterCallback:Boolean(session),sessionPresent:Boolean(session)};
    result.requests.push(row);
    emit();
    try{
      const response=await fetcher(url.href,{
        method:'GET',credentials:'omit',cache:'no-store',referrerPolicy:'no-referrer',
        redirect:'error',signal:AbortSignal.timeout(20000),
      });
      row.httpStatus=response.status;
      row.finalEndpointMatches=Boolean(response.url)&&new URL(response.url).origin+new URL(response.url).pathname===endpoint;
      if(!row.finalEndpointMatches||response.redirected)throw new Error('Unexpected response route');
      Object.assign(row,await responseSummary(response));
      if(session){
        row.identityReturned=false;
        if(response.ok){
          const data=await boundedJSON(response);
          row.identityReturned=Boolean(
            (typeof data?.userRecordName==='string'&&data.userRecordName)||
            (typeof data?.users?.[0]?.userRecordName==='string'&&data.users[0].userRecordName),
          );
        }
      }else{
        const data=await boundedJSON(response);
        if(response.status!==421||data?.serverErrorCode!=='AUTHENTICATION_REQUIRED')throw new Error('No Apple challenge');
        const authorization=new URL(data.redirectURL);
        if(!authorizationOrigins.has(authorization.origin)||authorization.username||authorization.password)throw new Error('Unexpected Apple login origin');
        challenge=authorization.href;
        row.appleChallengeHost=authorization.host;
      }
    }catch{
      row.requestIncomplete=true;
    }finally{
      if(session)apiToken=null;
      emit();
    }
  }
  return {
    async initialize(){
      if(started)throw new Error('This run has started');
      started=true;
      await requestIdentity(null);
      return Boolean(challenge);
    },
    authorize(open){
      if(!challenge||opened)throw new Error('No unused challenge');
      opened=true;
      popup=open(challenge);
      challenge=null;
      return Boolean(popup);
    },
    async message({origin,source,data}){
      if(!popup||source!==popup||origin!==relayOrigin||consumed)return false;
      if(['unknownError','accessError'].includes(data?.errorMessage)){
        result.callback={at:new Date().toISOString(),appleError:true};
        emit();
        return false;
      }
      const modern=typeof data?.ckSession==='string'?data.ckSession:null;
      const legacy=typeof data?.ckWebAuthToken==='string'?data.ckWebAuthToken:null;
      if(!modern&&!legacy)return false;
      result.callback={
        at:new Date().toISOString(),statusSuccess:data.status===0,
        targetMatchesOrigin:data.appInfo?.DevPostMsgOrigin===site,
        credentialsAgree:!modern||!legacy||modern===legacy,
      };
      const {statusSuccess,targetMatchesOrigin,credentialsAgree}=result.callback;
      if(!statusSuccess||!targetMatchesOrigin||!credentialsAgree){emit();return false;}
      consumed=true;
      await requestIdentity(modern||legacy);
      return true;
    },
  };
}

async function start(){
  if(location.origin!==site)throw new Error('Wrong test origin');
  const byId=id=>document.getElementById(id);
  const state=byId('state'),authorize=byId('authorize');
  const show=text=>{state.textContent=text;};
  const config=await fetch('./config.json',{cache:'no-store',redirect:'error',signal:AbortSignal.timeout(10000)})
    .then(r=>{if(!r.ok)throw new Error('Missing configuration');return r.json();});
  if(config.environment!=='development'||config.containerIdentifier!=='iCloud.app.feinotes.mac'||!config.apiToken)throw new Error('Unexpected configuration');
  const run=createRegionRun({
    apiToken:config.apiToken,fetcher:window.fetch.bind(window),
    onChange(snapshot){
      byId('diagnostic-report').textContent=JSON.stringify(snapshot,null,2);
      const [challenge,identity]=snapshot.requests;
      if(challenge?.httpStatus)byId('challenge-result').textContent=`HTTP ${challenge.httpStatus}${challenge.appleChallengeHost?'，已收到 Apple 登录挑战':''}`;
      if(identity){
        const status=identity.httpStatus?`HTTP ${identity.httpStatus}`:'';
        const detail=identity.requestIncomplete?'身份检查未完成':
          identity.identityReturned?'已取得 CloudKit 用户身份':
          identity.httpStatus?identity.serverErrorCode??'未取得用户身份':'正在校验身份';
        byId('identity-result').textContent=[status,detail].filter(Boolean).join(' · ');
        show(identity.requestIncomplete||identity.httpStatus?'本轮检查结束。':'Apple 回调已到达，正在校验身份。');
      }else if(snapshot.callback?.appleError){
        show('Apple 授权窗口返回错误。');
      }else if(snapshot.callback){
        show('Apple 回调未通过状态或目标来源校验。');
      }
    },
  });
  let timer;
  window.addEventListener('message',async event=>{
    if(await run.message(event))clearTimeout(timer);
  });
  authorize.addEventListener('click',()=>{
    authorize.disabled=true;
    const opened=run.authorize(url=>window.open(url,'','popup=yes,width=700,height=800'));
    show(opened?'请在 Apple 窗口使用大陆账号授权，完成后回到此页。':'Apple 授权窗口未打开。请允许弹窗后重新加载此页。');
    if(opened)timer=setTimeout(()=>{
      if(byId('identity-result').textContent==='等待授权')show('尚未收到有效的 Apple 回调。');
    },120000);
  });
  if(await run.initialize()){
    authorize.disabled=false;
    show('Apple 登录挑战已就绪。');
  }else show('中国区入口没有返回可使用的 Apple 登录挑战。');
}

if(typeof document!=='undefined')start().catch(()=>{
  document.getElementById('state').textContent='检查页未能初始化，请查看测试来源和网络。';
});

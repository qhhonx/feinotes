const identityURL='https://api.apple-cloudkit.com/database/1/iCloud.app.feinotes.mac/development/public/users/caller';
const codes=new Set(['AUTHENTICATION_REQUIRED','AUTHENTICATION_FAILED','ACCESS_DENIED','CONFIGURATION_ERROR','NOT_FOUND','INVALID_ARGUMENTS','INTERNAL_ERROR','SERVICE_UNAVAILABLE','THROTTLED','BAD_REQUEST','QUOTA_EXCEEDED','ZONE_NOT_FOUND','CONFLICT','TRY_AGAIN_LATER','UNKNOWN_ERROR','UNEXPECTED_SERVER_RESPONSE','NOT_AUTHENTICATED','LIMIT_EXCEEDED']);
function uuid(value){return typeof value==='string'&&/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value)?value:null;}
function header(response,name){try{return response.headers.get(name);}catch{return null;}}
export function identityRequestSummary(input,options,base){
  try{
    const url=new URL(typeof input==='string'||input instanceof URL?input:input.url,base);
    if(url.origin+url.pathname!==identityURL)return null;
    const present=name=>Boolean(url.searchParams.get(name));
    return {sessionPresent:present('ckWebAuthToken'),apiTokenPresent:present('ckAPIToken'),method:String(options?.method||input?.method||'GET').toUpperCase()==='GET'?'GET':'OTHER'};
  }catch{return null;}
}
// Credentials stay inside this page-lifetime closure; only comparison booleans escape.
export function createCredentialObserver(apiToken){
  let callbackSession=null,callbackRequests=0,firstClientId=null;
  const usedSessions=new Set();
  return {
    beginAttempt(){callbackSession=null;callbackRequests=0;},
    callback(data,origin){
      callbackSession=typeof data?.ckSession==='string'&&data.ckSession.length?data.ckSession:null;callbackRequests=0;
      const target=data?.appInfo?.DevPostMsgOrigin;
      return {callbackStatusSuccess:typeof data?.status==='number'?data.status===0:null,callbackTargetMatchesOrigin:typeof target==='string'?target===origin:null};
    },
    request(input,options,base){
      const summary=identityRequestSummary(input,options,base);
      if(!summary)return null;
      const url=new URL(typeof input==='string'||input instanceof URL?input:input.url,base);
      const session=url.searchParams.get('ckWebAuthToken'),api=url.searchParams.get('ckAPIToken'),clientId=url.searchParams.get('clientId');
      const firstRequestForCallback=callbackSession!==null?callbackRequests++===0:null;
      const sessionPreviouslyObservedInRequest=session?usedSessions.has(session):false;
      if(session)usedSessions.add(session);
      if(firstClientId===null&&clientId)firstClientId=clientId;
      return {...summary,sessionMatchesLatestCallback:callbackSession!==null&&session?session===callbackSession:null,apiTokenMatchesConfig:api===apiToken,sessionParameterUnique:url.searchParams.getAll('ckWebAuthToken').length===1,apiTokenParameterUnique:url.searchParams.getAll('ckAPIToken').length===1,firstRequestForCallback,sessionPreviouslyObservedInRequest,clientIdPresent:Boolean(clientId),clientIdMatchesFirstObserved:firstClientId!==null&&clientId?clientId===firstClientId:null};
    }
  };
}
export function responseRouteSummary(response,input,base){
  const result={redirected:typeof response.redirected==='boolean'?response.redirected:null,finalIdentityEndpointMatches:null,finalSessionMatchesRequest:null,finalApiTokenMatchesRequest:null};
  if(!response.url)return result;
  try{
    const sent=new URL(typeof input==='string'||input instanceof URL?input:input.url,base),final=new URL(response.url);
    result.finalIdentityEndpointMatches=final.origin+final.pathname===identityURL;
    const same=name=>sent.searchParams.get(name)?final.searchParams.getAll(name).length===1&&final.searchParams.get(name)===sent.searchParams.get(name):null;
    result.finalSessionMatchesRequest=same('ckWebAuthToken');result.finalApiTokenMatchesRequest=same('ckAPIToken');
  }catch{}
  return result;
}
export async function responseSummary(response,timeoutMs=1500){
  const requestUUID=uuid(header(response,'X-Apple-Request-UUID'));
  const result={httpStatus:response.status,serverErrorCode:null,requestUUID,requestUUIDSource:requestUUID?'header':'unavailable',errorBody:'not_inspected',sessionHeaderReadable:header(response,'X-Apple-CloudKit-Web-Auth-Token')!==null,legacySessionHeaderReadable:header(response,'X-Apple-CloudKit-Session')!==null};
  if(response.status<400)return result;
  const type=header(response,'Content-Type'),length=Number(header(response,'Content-Length'));
  if((type&&!/application\/json/i.test(type))||length>16384){result.errorBody='skipped';return result;}
  let deadline;
  try{
    const body=await Promise.race([response.clone().text(),new Promise((_,reject)=>{deadline=setTimeout(()=>reject(new Error('metadata deadline')),timeoutMs);})]);
    if(body.length>16384){result.errorBody='skipped';return result;}
    const data=JSON.parse(body);
    result.errorBody='parsed';
    result.serverErrorCode=codes.has(data?.serverErrorCode)?data.serverErrorCode:data?.serverErrorCode?'UNRECOGNIZED_CODE':null;
    const bodyUUID=uuid(data?.uuid)||uuid(data?.requestUUID);
    if(!result.requestUUID&&bodyUUID){result.requestUUID=bodyUUID;result.requestUUIDSource='body';}
  }catch{result.errorBody='unavailable';}
  finally{clearTimeout(deadline);}
  return result;
}

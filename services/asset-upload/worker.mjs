// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import {parseAppleUploadTicket,isSharedUploadZone,maxAppleUploadBytes} from '../../website/w/apple-upload-ticket.js';

const origin='https://feinotes.app';
const container='iCloud.app.feinotes.mac';
const personalZone='QuietLibraryEdits-v4';
const receiptFields=['fileChecksum','referenceChecksum','wrappingKey','receipt'];
const receiptLimit=8192;
const cors={
  'Access-Control-Allow-Origin':origin,
  'Access-Control-Allow-Methods':'POST, OPTIONS',
  'Access-Control-Allow-Headers':'content-type, x-fei-upload-url',
  'Access-Control-Expose-Headers':'Retry-After',
  Vary:'Origin, Access-Control-Request-Method, Access-Control-Request-Headers',
};

function reply(status,data=null,allowed=true,retry){
  const headers={'Cache-Control':'no-store',...(allowed?cors:{}),...(retry?{'Retry-After':String(retry)}:{})};
  return data===null?new Response(null,{status,headers}):Response.json(data,{status,headers});
}

async function readReceipt(response,size){
  if(Number(response.headers.get('Content-Length'))>receiptLimit||!response.body){
    await response.body?.cancel();
    return null;
  }
  const reader=response.body.getReader();
  const bytes=new Uint8Array(receiptLimit);
  let length=0;
  try{
    for(;;){
      const {value,done}=await reader.read();
      if(done)break;
      if(length+value.byteLength>receiptLimit){await reader.cancel();return null;}
      bytes.set(value,length);
      length+=value.byteLength;
    }
    const {singleFile}=JSON.parse(new TextDecoder().decode(bytes.subarray(0,length)));
    if(singleFile?.size!==size||receiptFields.some(field=>typeof singleFile[field]!=='string'||!singleFile[field]))return null;
    return {...Object.fromEntries(receiptFields.map(field=>[field,singleFile[field]])),size};
  }finally{reader.releaseLock();}
}

export function createWorker(send=fetch,fixedStream=size=>new FixedLengthStream(size)){
  return {
    async fetch(request,env){
      const route=new URL(request.url);
      if(route.pathname!=='/upload'||route.search)return reply(404,null,false);
      if(request.headers.get('Origin')!==origin)return reply(403,null,false);
      if(request.method==='OPTIONS')return reply(request.headers.get('Access-Control-Request-Method')==='POST'?204:405);
      if(request.method!=='POST')return reply(405);
      if(env.UPLOAD_ENABLED!=='1')return reply(503,{stage:'paused'},true,60);
      if(request.headers.has('Authorization')||request.headers.has('Cookie')||
        request.headers.get('Content-Type')!=='application/octet-stream')return reply(400,{stage:'request'});
      const target=parseAppleUploadTicket(request.headers.get('X-Fei-Upload-Url'),{
        container,production:true,allowZone:zone=>zone===personalZone||isSharedUploadZone(zone),
      });
      if(!target)return reply(400,{stage:'ticket'});
      const size=Number(request.headers.get('Content-Length'));
      if(!Number.isSafeInteger(size)||size<1||size>maxAppleUploadBytes||!request.body)
        return reply(413,{stage:'size'});
      // The browser hands over a short-lived Apple upload ticket, never its
      // Apple session. Apple validates the signed ticket before storing bytes.
      const client=request.headers.get('CF-Connecting-IP');
      if(!client)return reply(403,{stage:'source'});
      try{
        const ip=await env.CLIENT_LIMIT.limit({key:client});
        if(!ip.success)return reply(429,{stage:'rate-limit'},true,60);
        const total=await env.RELAY_LIMIT.limit({key:'asset-upload'});
        if(!total.success)return reply(429,{stage:'rate-limit'},true,60);
      }catch{return reply(503,{stage:'rate-limit'},true,60);}
      const transfer=new AbortController();
      const signal=AbortSignal.any([request.signal,AbortSignal.timeout(30000),transfer.signal]);
      const stream=fixedStream(size);
      try{
        const [upstream]=await Promise.all([
          send(target.href,{method:'POST',body:stream.readable,redirect:'manual',signal,
            headers:{'Content-Type':'application/octet-stream'}}),
          request.body.pipeTo(stream.writable,{signal}),
        ]);
        if(!upstream.ok){
          await upstream.body?.cancel();
          return reply(502,{stage:'apple-response'});
        }
        const singleFile=await readReceipt(upstream,size);
        return singleFile?reply(200,{singleFile}):reply(502,{stage:'receipt'});
      }catch{
        const stage=signal.aborted?'timeout':'upload';
        transfer.abort();
        return reply(502,{stage});
      }
    },
  };
}
export default createWorker();

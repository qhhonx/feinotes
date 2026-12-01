// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
export const releaseUploadEndpoint='https://feinotes-web-upload.xohozu.workers.dev/upload';

export function permitsProductionWrite(location,access){
  return location.origin==='https://feinotes.app'&&location.pathname==='/w/'&&access==='production-write';
}

export function releaseAssetUploader(config,send=fetch,now=Date.now){
  if(config.assetUploadRelay!==releaseUploadEndpoint)throw new Error('iCloud 附件上传尚未就绪');
  let retryAt=0;
  return async(ticket,body)=>{
    if(now()<retryAt)throw new Error('iCloud 附件上传暂不可用');
    const response=await send(releaseUploadEndpoint,{
      method:'POST',body,headers:{
        'Content-Type':'application/octet-stream',
        'X-Fei-Upload-Url':ticket.href,
      },
      credentials:'omit',cache:'no-store',redirect:'error',signal:AbortSignal.timeout(40000),
    });
    if(response.status===429||response.status===503){
      const interval=Number(response.headers.get('Retry-After'))||30;
      retryAt=now()+1000*Math.max(15,Math.min(interval,120));
    }
    return response;
  };
}

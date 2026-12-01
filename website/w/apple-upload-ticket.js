// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
const uploadHosts=new Set(['cws.icloud-content.com','cws.icloud-content.com.cn']);
const baseFields=['tk','c','z'];
const productionFields=['ref','uuid','dataclass','p','e'];
export const isSharedUploadZone=zone=>/^QuietShared(?:Note|Folder)-v1-[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(zone??'');
export const maxAppleUploadBytes=16*1024*1024;

export function parseAppleUploadTicket(address,{container,production,allowZone}){
  if(typeof address!=='string'||!address||address.length>8192)return null;
  let url;
  try{url=new URL(address);}catch{return null;}
  if(url.protocol!=='https:'||!uploadHosts.has(url.hostname)||url.port||url.username||url.password||url.hash||
    !/^\/(?:\d+|cws|[A-Za-z0-9_-]{44})\/singleFileUpload$/.test(url.pathname))return null;
  const params=url.searchParams;
  const zone=params.get('z');
  const keys=[...params.keys()];
  const required=[...baseFields];
  if(production&&keys.length===9&&isSharedUploadZone(zone))required.push(...productionFields,'req');
  else if(production&&keys.length===8)required.push(...productionFields);
  if(keys.length!==required.length||!required.every(key=>params.getAll(key).length===1)||
    !params.get('tk')||params.get('c')!==container||!allowZone(zone))return null;
  return url;
}

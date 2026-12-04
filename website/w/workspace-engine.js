import init from './wasm/feinotes.js';

export async function loadWorkspaceEngine(prepareOffline){
  try{
    return await downloadEngine('br',prepareOffline);
  }catch{
    return downloadEngine('gz',prepareOffline);
  }
}

async function downloadEngine(format,prepareOffline){
  const url=new URL(`./wasm/feinotes_bg.wasm.${format}`,import.meta.url);
  const [moduleFile,decoder]=await Promise.all([
    fetch(url),
    format==='br'?import('./brotli-stream.js').then(module=>module.brotliDecoder()):new DecompressionStream('gzip'),
  ]);
  if(!moduleFile.ok||!moduleFile.body)throw new Error('无法下载飞记编辑器');
  // Pass the same bytes to the worker's installer while the editor compiles.
  const offlineDownload=prepareOffline&&!navigator.serviceWorker.controller
    ?retainOfflineDownload(url,moduleFile)
    :Promise.resolve();
  try{
    const moduleStream=moduleFile.body.pipeThrough(decoder);
    await init({module_or_path:new Response(moduleStream,{headers:{'Content-Type':'application/wasm'}})});
  }catch(error){
    if(prepareOffline&&!navigator.serviceWorker.controller){
      await offlineDownload;
      await caches.open(downloadCache).then(cache=>cache.delete(url)).catch(()=>{});
    }
    throw error;
  }
  return {offlineDownload};
}

const downloadCache='feinotes-web-download:'+new URL('./',import.meta.url).href;
async function retainOfflineDownload(url,response){
  try{
    const copy=response.clone();
    const cache=await caches.open(downloadCache);
    await cache.put(url,copy);
  }catch{
    // The worker can download its own copy if Cache Storage is unavailable.
  }
}

const PREFIX='feinotes-web:'+self.registration.scope+':';
const CACHE=PREFIX+'2dd1560d05bcb38e';
const SHELL=[["./", "sha256-wRYZb0pISxX1iRBteLU97YDkpSsKAwPVharrZXK7I7E="], ["./index.html", "sha256-wRYZb0pISxX1iRBteLU97YDkpSsKAwPVharrZXK7I7E="], ["./style.css", "sha256-EWQMPiyMNAx8fiKDXG3YiYpuaqQJA1nby2SDzg+8GeA="], ["./main.js", "sha256-iHvfVAz2oOl7N/zqLHIbT2xJzl0/QH6cuWDQ5GN9aEk="], ["./object-link.js", "sha256-gf9tP+TSF3Pzep//iYwMQAQ2TfGmJV9uJS2YnVvRcko="], ["./storage.js", "sha256-wReAf0bRg8RfsBhuEe2PtRzBAe6r71/ysMQ2BZCYboQ="], ["./cloudkit.js", "sha256-JVr/Q6S2OIURqxuZlpMLQlQFuvJQQP3XZaQfJ0IBRPU="], ["./cloud-auth.js", "sha256-EjkocC1iWl3Et663C9uOSWocX70ig0sr66JAiAZQcUg="], ["./backup-check.js", "sha256-u5JpYoeTPbUvhK/jda5Me6kR8jF95StHjOAYIH+9VAk="], ["./fei-notes.png", "sha256-xmMNM6s+tH4Jg8l03u6nvVH2r8zBIqfmfjkJj06eJmc="], ["./wasm/feinotes.js", "sha256-dzhiF8EpY72MOTUEJ1HnZZzTZbOjzu8j9dZc0ZMtjFQ="], ["./wasm/feinotes_bg.wasm.gz", "sha256-Kvfhtx7iifaogtvf41iKdHo7WAR2LQB2NN3e4oSLwy4="], ["./attachment-preview.js", "sha256-d1jY0JZSx/tGu+JccgvbkBc/2Nez6FyD4iMaF1hlu28="], ["./cloud-session.js", "sha256-WFaXb/j1kAKm7umqRROiqD5kGaISHpmvn8Sw+GKZg/w="], ["./shared-presence.js", "sha256-tpWf2AhW3Gf5RZG0EdQKBqElIvxJZV0ruygUobboE9M="], ["./shared-write.js", "sha256-dbjYfqYqtuy0l0i6OJizjYddp7S+F1StYoqgQ94cxoQ="], ["./backup-preview.js", "sha256-7PvifOv/rvgwO1GmD9Hsoueni+nLWiAvpPw0s2oQz+8="], ["./backup-export.js", "sha256-PLuk0D+cfqi+mYCLD0zz/TkLUw+0+O7Xj/bQkhOWuh4="], ["./backup-view.html", "sha256-D444Cz33gVs355ZIP5E3waYB9eLupUA8XuWueZNjg8I="], ["./backup-view.js", "sha256-j23woL2DoALGgkFGDRj07X5lEHeWb3C0b7vTk5Ae/eU="], ["./sqlite/sqlite3.mjs", "sha256-f2YSD1u3nQZGr4j1wnUQ7SbXMegB2W5AJNJIeN7FqGo="], ["./sqlite/sqlite3.wasm", "sha256-EP1yezeSR1XtwSwvPq0NVBVdjy2fKr9qHvmysll+ClE="], ["./workspace-engine.js", "sha256-/b9k1HuS7l77SZkzuAGmmvtQDd8TKfEBPBixNRZLNVI="], ["./invitation-link.mjs", "sha256-Ik54PtrXWMLdToSluWGZUVuoJX1n0a7xcpRifim7t1M="], ["./apple-upload-ticket.js", "sha256-wxQkS60Ll2exM6lF2aLGy25SY7xPhURFF3K6q4YYAlU="], ["./release-access.js", "sha256-fQa1kZ4NYYTjPu6jWKxZ13vfzkdNyjDel04Os0cXI1k="], ["./wasm/feinotes_bg.wasm.br", "sha256-XcHgV6MyJAvpaa+gEN2wtMe5lBK+qtWQWDtHcUsqSjU="], ["./brotli-stream.js", "sha256-oXbR5cbA0uSfNStZ1sSaM2z+aSSSSlgsSDmCs3K6hq8="], ["./vendor/brotli-dec-wasm/brotli_dec_wasm.js", "sha256-XFEAbnvwRpdKRvXaTx3UyBssrOnukyKKIgcnK9fO5fM="], ["./vendor/brotli-dec-wasm/brotli_dec_wasm_bg.wasm", "sha256-fLRmP9CxEYW4gXfQs7MEgTZXL69J6BxMeNzK/je7aNc="], ["./vendor/brotli-dec-wasm/LICENSE-MIT", "sha256-ztrhjcbhzEFH2SegOnUKSSS3MZky7YJuXazyT5mwakw="], ["./vendor/brotli-dec-wasm/LICENSE-Apache", "sha256-z8d0m5b2O9McPEK1xHG/dWgUBT6EfBDz6wA0F7xSPTA="], ["./startup-home.js", "sha256-rXciX9FzKQb7lOPXjFmQmP/0c050TU8mPqx0Gs3gaqQ="], ["./open-app-banner.js", "sha256-zk5JhU51unFWkxtTlTFYqy0McQfREnp8yCGgOH7HalQ="], ["./a11y-controls.js", "sha256-3ePcYfav1IA9A3DvfqKYpAwweEwEDcj+rMTztubIQLE="], ["./wasm/snippets/quiet_md-4aa3cdbee5037a86/inline0.js", "sha256-z3KIJVnbcRS+b1cniQsxy5L0FM6EpP+ry3hdysxgqHw="], ["./wasm/snippets/quiet_md-4aa3cdbee5037a86/inline1.js", "sha256-8CYsdV0R3BUKwpIETtjOZzl9gJ86UTn9k/kD/XQScZ4="], ["./wasm/snippets/quiet_md-4aa3cdbee5037a86/packaging/web/www/bridge.js", "sha256-i3uD+PpijpPsvCZyZ7xNky/ve6d/to/HhZPZ3MIceZE="], ["./wasm/snippets/quiet_md-4aa3cdbee5037a86/src/web/drop_entries.js", "sha256-jrNlHZcvmg/XBfJM2uEqSyl3VNReCLmWcAeFnPYQA9Y="], ["./wasm/snippets/quiet_md-4aa3cdbee5037a86/src/web/file_picker.js", "sha256-dKyNsRdGmbe4HhhMy25LKx10ONZti3dz+BNT3oFB7vM="], ["./covers/aurora-1.jpg", "sha256-WFl5GHqCHzdF1+P9PKcefyxTqwegMNhyckDBjb1tDoE="], ["./covers/aurora-2.jpg", "sha256-UjkFrKqdCqoqPj1hCm9HuFSazaQnXgzSQsMbjOqt304="], ["./covers/aurora-3.jpg", "sha256-2PPFpsSHKeO9wpg8g3EAMUoVQM5+dBoBitPMQ80aHRo="], ["./covers/aurora-4.jpg", "sha256-gwK4QSQdj4iPuofuY7baYEfOm+gP8q8bNRbOBziBLu8="], ["./covers/aurora-5.jpg", "sha256-8vrreF5Wmuyo5XoUr4y6WsAn81LG7D1iB82ZGKttywc="], ["./covers/aurora-6.jpg", "sha256-JAQU8xeMde8TWlOQ46X5JpfsSy9RJm/K3Iyu1tQxDWQ="], ["./covers/geometry-1.jpg", "sha256-+QOlTbr1iGxkuYU7nJJozmRIWgGmx/WQorg79XmKhtA="], ["./covers/geometry-2.jpg", "sha256-q9qI7gTgiK4sBEz3+BW69+h3T8BvjrhbmVA7O0rpBYM="], ["./covers/geometry-3.jpg", "sha256-vBmz23meaQfIP+xBAAzPEn0aB9dUIjsSdkdjvUsAS0k="], ["./covers/geometry-4.jpg", "sha256-QfGL0peHcTaACVKbU1APr9CR7ThNlsGmpr0Rz3zbOzw="], ["./covers/geometry-5.jpg", "sha256-aEAbIr7U5fTLdNya1jtCnPr+TIipaPtiXyaPDwim3d0="], ["./covers/geometry-6.jpg", "sha256-4YpY5KkiU69sEi6tuUACX77fVR2Uc3kbhn0zdLmeTk8="], ["./covers/gradient-1.jpg", "sha256-X31u8xoDJyAAZZTJMoeSLkgiOUxS4ty6uVuFC5mJzo8="], ["./covers/gradient-2.jpg", "sha256-AXck0J8uvIE1GfCT3mS6RAsfLpO+4kramtwMCsMMxSs="], ["./covers/gradient-3.jpg", "sha256-tCDu90quwGEy3edZwpsAf9XIm00tH4PjNSRj0/k1+B0="], ["./covers/gradient-4.jpg", "sha256-tsFHmqe2+WPhdg8/P23g2jiMDScRuUGnC3M1dJMnq7o="], ["./covers/gradient-5.jpg", "sha256-XDLDbQIlmo1MjTIVlMZW17Ws7Y2Ws5YrSl5P85sOXkg="], ["./covers/gradient-6.jpg", "sha256-xEG1ag/mAyL8IGHxl8CLYfsW6XXke5VLwKDLdb4URGQ="], ["./covers/gradient-7.jpg", "sha256-NzXLPS8vJ9inETiD5xtyViE77UaIr7v3hP5xumNRj2o="], ["./covers/gradient-8.jpg", "sha256-+hw3cchf0E/juI3xH1arpCqYOzQUcoEgDHsyQXVMi6g="], ["./covers/landscape-1.jpg", "sha256-iM3pzjrlSxCdLMf/MDpXX6RNbploZoys66P5HL6GhDU="], ["./covers/landscape-2.jpg", "sha256-bIR86I+xGf/c+j4sFL66eqenZ3QCLMVG8QmaMlEmJf8="], ["./covers/landscape-3.jpg", "sha256-izJM5RB2TXeQ2AdDIgzYBL/8IyJBTcD7A9cjzgiiL0I="], ["./covers/landscape-4.jpg", "sha256-Uv9Cr400YFZV+/U7b7E1EkRa6z1NI/mbunjVM1tY8aM="], ["./covers/landscape-5.jpg", "sha256-+ivaiKxNrt1JSIyO9a+rzRTuNsY3rA2mR3lKSk9p9RE="], ["./covers/landscape-6.jpg", "sha256-owFJXWivOeWx2DV+kMA0AFdhIyQqj+zPAjeRgmHCjmI="]];
const manifest=new Map(SHELL.map(([path,integrity])=>[new URL(path,self.registration.scope).href,integrity]));
const assetRequest=(url,integrity)=>new Request(url,{cache:'reload',integrity});
const engines=['br','gz'].map(format=>new URL(`./wasm/feinotes_bg.wasm.${format}`,self.registration.scope).href);
const decoder=['./brotli-stream.js','./vendor/brotli-dec-wasm/brotli_dec_wasm.js',
  './vendor/brotli-dec-wasm/brotli_dec_wasm_bg.wasm'].map(path=>new URL(path,self.registration.scope).href);
const downloadCache='feinotes-web-download:'+self.registration.scope;
async function verifiedEngine(engine){
  const download=await caches.match(engine,{cacheName:downloadCache});
  if(!download)return;
  const digest=await crypto.subtle.digest('SHA-256',await download.clone().arrayBuffer());
  const actual='sha256-'+btoa(String.fromCharCode(...new Uint8Array(digest)));
  if(actual===manifest.get(engine))return download;
}
async function cacheEngine(cache){
  for(const engine of engines){
    const download=await verifiedEngine(engine);
    if(!download)continue;
    if(engine===engines[0]){
      try{await cache.addAll(decoder.map(url=>assetRequest(url,manifest.get(url))));}
      catch{continue;}
    }
    await cache.put(engine,download);
    return;
  }
  try{
    await cache.addAll(decoder.map(url=>assetRequest(url,manifest.get(url))));
    await cache.add(assetRequest(engines[0],manifest.get(engines[0])));
  }catch{
    await cache.add(assetRequest(engines[1],manifest.get(engines[1])));
  }
}
self.addEventListener('install',event=>event.waitUntil((async()=>{
  const cache=await caches.open(CACHE);
  try{
    const requests=[...manifest].filter(([url])=>!engines.includes(url)&&!decoder.includes(url));
    await cache.addAll(requests.map(([url,integrity])=>assetRequest(url,integrity)));
    await cacheEngine(cache);
  }
  catch(error){await caches.delete(CACHE);throw error;}
  // The complete shell is ready. Use it for the next navigation without
  // forcing an open editor to reload or interrupt its pending saves.
  await self.skipWaiting();
})()));
self.addEventListener('activate',event=>event.waitUntil(caches.keys().then(keys=>Promise.all(keys.filter(k=>k===downloadCache||k.startsWith(PREFIX)&&k!==CACHE).map(k=>caches.delete(k)))).then(()=>self.clients.claim())));
self.addEventListener('fetch',event=>{
  if(event.request.method!=='GET')return;
  const url=new URL(event.request.url);
  url.search='';
  const integrity=manifest.get(url.href);
  if(!integrity)return;
  event.respondWith((async()=>{
    const cache=await caches.open(CACHE);
    const stored=await cache.match(url.href);
    if(stored)return stored;
    const request=assetRequest(url.href,integrity);
    const response=await fetch(request);
    if(response.ok)await cache.put(request,response.clone());
    return response;
  })());
});

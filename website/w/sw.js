const PREFIX='feinotes-web:'+self.registration.scope+':';
const CACHE=PREFIX+'721304e1757f1ace';
const SHELL=[["./", "sha256-QEQVPCOSDHjVkfNvpXzFunFBtBdKBS4Od/mVZwCvk7Q="], ["./index.html", "sha256-QEQVPCOSDHjVkfNvpXzFunFBtBdKBS4Od/mVZwCvk7Q="], ["./style.css", "sha256-bbQ9Uk9ZJami5SEMN8D/EzairaMkgwtBunC4epcP3Ng="], ["./main.js", "sha256-760MIqdm8h5xM92mx8iKoQHpRgpT/HIKv0JryAgGijI="], ["./object-link.js", "sha256-gf9tP+TSF3Pzep//iYwMQAQ2TfGmJV9uJS2YnVvRcko="], ["./storage.js", "sha256-qsRgUy6WqSkpvw3+Z2JQCUCWJU71Vs53OQDD++BzPck="], ["./cloudkit.js", "sha256-BoOI3wdVHjN8kieBz+iyBu8X4sQRg6ev9jpv/hS3d1U="], ["./cloud-auth.js", "sha256-EjkocC1iWl3Et663C9uOSWocX70ig0sr66JAiAZQcUg="], ["./backup-check.js", "sha256-u5JpYoeTPbUvhK/jda5Me6kR8jF95StHjOAYIH+9VAk="], ["./fei-notes.png", "sha256-xmMNM6s+tH4Jg8l03u6nvVH2r8zBIqfmfjkJj06eJmc="], ["./wasm/feinotes.js", "sha256-AXzT3nCbL/yIJw0ddid4M7zmDH7MlmKY5J7Mmqnn7G8="], ["./wasm/feinotes_bg.wasm.gz", "sha256-JeKoBWo8zdAjdmaIbv2pgQMwpNltwqOz88oF9QrJ7yg="], ["./attachment-preview.js", "sha256-d1jY0JZSx/tGu+JccgvbkBc/2Nez6FyD4iMaF1hlu28="], ["./cloud-session.js", "sha256-WFaXb/j1kAKm7umqRROiqD5kGaISHpmvn8Sw+GKZg/w="], ["./shared-presence.js", "sha256-6fcbFvbdPpZmFnxB5N/2oZYD039dy1vhr0ZKqp1ZfJY="], ["./shared-write.js", "sha256-XJdYmcNOl6M85z6WttSMwdqcxEekA/G5A7axYi/ie44="], ["./backup-preview.js", "sha256-7PvifOv/rvgwO1GmD9Hsoueni+nLWiAvpPw0s2oQz+8="], ["./backup-export.js", "sha256-PLuk0D+cfqi+mYCLD0zz/TkLUw+0+O7Xj/bQkhOWuh4="], ["./backup-view.html", "sha256-D444Cz33gVs355ZIP5E3waYB9eLupUA8XuWueZNjg8I="], ["./backup-view.js", "sha256-j23woL2DoALGgkFGDRj07X5lEHeWb3C0b7vTk5Ae/eU="], ["./sqlite/sqlite3.mjs", "sha256-f2YSD1u3nQZGr4j1wnUQ7SbXMegB2W5AJNJIeN7FqGo="], ["./sqlite/sqlite3.wasm", "sha256-EP1yezeSR1XtwSwvPq0NVBVdjy2fKr9qHvmysll+ClE="], ["./workspace-engine.js", "sha256-F+Bb5FcqB7PzfXkgttWNFXS/dpw8lXjfqQvCYrNEG+E="], ["./invitation-link.mjs", "sha256-DXMlK0qRH1g0w3L9O55rign+7vhhSMVmxCaxUHUQ094="], ["./wasm/snippets/quiet_md-5437665c0d761623/inline0.js", "sha256-8CYsdV0R3BUKwpIETtjOZzl9gJ86UTn9k/kD/XQScZ4="], ["./wasm/snippets/quiet_md-5437665c0d761623/inline1.js", "sha256-z3KIJVnbcRS+b1cniQsxy5L0FM6EpP+ry3hdysxgqHw="], ["./wasm/snippets/quiet_md-5437665c0d761623/packaging/web/www/bridge.js", "sha256-HbUgUI9kShIqczkvSX+2opRfI9jMn+/1atVdmsUADZo="], ["./wasm/snippets/quiet_md-5437665c0d761623/src/web/drop_entries.js", "sha256-jrNlHZcvmg/XBfJM2uEqSyl3VNReCLmWcAeFnPYQA9Y="], ["./wasm/snippets/quiet_md-5437665c0d761623/src/web/file_picker.js", "sha256-dKyNsRdGmbe4HhhMy25LKx10ONZti3dz+BNT3oFB7vM="]];
const manifest=new Map(SHELL.map(([path,integrity])=>[new URL(path,self.registration.scope).href,integrity]));
const assetRequest=(url,integrity)=>new Request(url,{cache:'reload',integrity});
self.addEventListener('install',event=>event.waitUntil((async()=>{
  const cache=await caches.open(CACHE);
  try{await cache.addAll([...manifest].map(([url,integrity])=>assetRequest(url,integrity)));}
  catch(error){await caches.delete(CACHE);throw error;}
})()));
self.addEventListener('activate',event=>event.waitUntil(caches.keys().then(keys=>Promise.all(keys.filter(k=>k.startsWith(PREFIX)&&k!==CACHE).map(k=>caches.delete(k)))).then(()=>self.clients.claim())));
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

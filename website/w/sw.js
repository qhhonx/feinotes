const PREFIX='feinotes-web:'+self.registration.scope+':';
const CACHE=PREFIX+'1a9efb7ebb34a5a3';
const SHELL=[["./", "sha256-bf5z0dGVVkCmnX3Z5mbrj6s8ctrKCJ/4KegEGPMeQfw="], ["./index.html", "sha256-bf5z0dGVVkCmnX3Z5mbrj6s8ctrKCJ/4KegEGPMeQfw="], ["./style.css", "sha256-2dCHNYJAxNjPSMO02Aj0KPIxWcG3HQE881/UAevEQec="], ["./main.js", "sha256-GQY0LhFATf3f7WrhmM6A0LL86gORHcs6/ovA8FrpGBU="], ["./object-link.js", "sha256-gf9tP+TSF3Pzep//iYwMQAQ2TfGmJV9uJS2YnVvRcko="], ["./storage.js", "sha256-qsRgUy6WqSkpvw3+Z2JQCUCWJU71Vs53OQDD++BzPck="], ["./cloudkit.js", "sha256-r101BaJy7FDiK37OI10rX6iMQGwY4BnyMGVlTK0wPOY="], ["./cloud-auth.js", "sha256-EjkocC1iWl3Et663C9uOSWocX70ig0sr66JAiAZQcUg="], ["./backup-check.js", "sha256-u5JpYoeTPbUvhK/jda5Me6kR8jF95StHjOAYIH+9VAk="], ["./fei-notes.png", "sha256-xmMNM6s+tH4Jg8l03u6nvVH2r8zBIqfmfjkJj06eJmc="], ["./wasm/feinotes.js", "sha256-3gz7UVCbKl91OzCHMJUQy9iiaTu8TsRku/13s3OtTZE="], ["./wasm/feinotes_bg.wasm.gz", "sha256-oL1wwVZRJOu0qcqiZzA5YkSXIeQI7H/+Uu8ppH0PG48="], ["./attachment-preview.js", "sha256-d1jY0JZSx/tGu+JccgvbkBc/2Nez6FyD4iMaF1hlu28="], ["./cloud-session.js", "sha256-WFaXb/j1kAKm7umqRROiqD5kGaISHpmvn8Sw+GKZg/w="], ["./shared-presence.js", "sha256-tpWf2AhW3Gf5RZG0EdQKBqElIvxJZV0ruygUobboE9M="], ["./shared-write.js", "sha256-dbjYfqYqtuy0l0i6OJizjYddp7S+F1StYoqgQ94cxoQ="], ["./backup-preview.js", "sha256-7PvifOv/rvgwO1GmD9Hsoueni+nLWiAvpPw0s2oQz+8="], ["./backup-export.js", "sha256-PLuk0D+cfqi+mYCLD0zz/TkLUw+0+O7Xj/bQkhOWuh4="], ["./backup-view.html", "sha256-D444Cz33gVs355ZIP5E3waYB9eLupUA8XuWueZNjg8I="], ["./backup-view.js", "sha256-j23woL2DoALGgkFGDRj07X5lEHeWb3C0b7vTk5Ae/eU="], ["./sqlite/sqlite3.mjs", "sha256-f2YSD1u3nQZGr4j1wnUQ7SbXMegB2W5AJNJIeN7FqGo="], ["./sqlite/sqlite3.wasm", "sha256-EP1yezeSR1XtwSwvPq0NVBVdjy2fKr9qHvmysll+ClE="], ["./workspace-engine.js", "sha256-F+Bb5FcqB7PzfXkgttWNFXS/dpw8lXjfqQvCYrNEG+E="], ["./invitation-link.mjs", "sha256-DXMlK0qRH1g0w3L9O55rign+7vhhSMVmxCaxUHUQ094="], ["./apple-upload-ticket.js", "sha256-wxQkS60Ll2exM6lF2aLGy25SY7xPhURFF3K6q4YYAlU="], ["./release-access.js", "sha256-fQa1kZ4NYYTjPu6jWKxZ13vfzkdNyjDel04Os0cXI1k="], ["./wasm/snippets/quiet_md-5437665c0d761623/inline0.js", "sha256-8CYsdV0R3BUKwpIETtjOZzl9gJ86UTn9k/kD/XQScZ4="], ["./wasm/snippets/quiet_md-5437665c0d761623/inline1.js", "sha256-z3KIJVnbcRS+b1cniQsxy5L0FM6EpP+ry3hdysxgqHw="], ["./wasm/snippets/quiet_md-5437665c0d761623/packaging/web/www/bridge.js", "sha256-HbUgUI9kShIqczkvSX+2opRfI9jMn+/1atVdmsUADZo="], ["./wasm/snippets/quiet_md-5437665c0d761623/src/web/drop_entries.js", "sha256-jrNlHZcvmg/XBfJM2uEqSyl3VNReCLmWcAeFnPYQA9Y="], ["./wasm/snippets/quiet_md-5437665c0d761623/src/web/file_picker.js", "sha256-dKyNsRdGmbe4HhhMy25LKx10ONZti3dz+BNT3oFB7vM="]];
const manifest=new Map(SHELL.map(([path,integrity])=>[new URL(path,self.registration.scope).href,integrity]));
const assetRequest=(url,integrity)=>new Request(url,{cache:'reload',integrity});
self.addEventListener('install',event=>event.waitUntil((async()=>{
  const cache=await caches.open(CACHE);
  try{await cache.addAll([...manifest].map(([url,integrity])=>assetRequest(url,integrity)));}
  catch(error){await caches.delete(CACHE);throw error;}
  // The complete shell is ready. Use it for the next navigation without
  // forcing an open editor to reload or interrupt its pending saves.
  await self.skipWaiting();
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

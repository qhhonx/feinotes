#!/usr/bin/env python3
"""Version the offline shell; optionally prepare Vercel's gzip WASM upload."""
import argparse, base64, gzip, hashlib, json, pathlib, shutil
web = pathlib.Path(__file__).resolve().parents[1]
www = web / 'www'
website = web.parents[1] / 'website'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('config', type=pathlib.Path, nargs='?', help='Development CloudKit browser config')
parser.add_argument('--website', type=pathlib.Path, metavar='OUTPUT', help='stage the static website with the app under /web/')
parser.add_argument('--cloud-read-only', action='store_true', help='stage a website with read-only iCloud access')
args = parser.parse_args()
if args.cloud_read_only and not args.website:
    parser.error('--cloud-read-only requires --website')
if args.config:
    config = args.config.resolve()
    if json.loads(config.read_text())['environment'] != 'development':
        parser.error('MVP packaging only accepts CloudKit development')
if args.website:
    site = args.website.resolve()
    if site.exists() or site.is_relative_to(website) or site.is_relative_to(www):
        parser.error('choose a new staging directory outside the website and app source')
shutil.copyfile(website / 'assets/fei-notes.png', www / 'fei-notes.png')
files = ['index.html','style.css','main.js','a11y-controls.js','object-link.js','invitation-link.mjs','storage.js','cloudkit.js','cloud-auth.js','backup-check.js','fei-notes.png','wasm/feinotes.js','wasm/feinotes_bg.wasm']
files += ['attachment-preview.js','cloud-session.js','shared-presence.js','shared-write.js','backup-preview.js','backup-export.js','backup-view.html','backup-view.js','sqlite/sqlite3.mjs','sqlite/sqlite3.wasm']
files += [str(p.relative_to(www)) for p in sorted((www/'wasm/snippets').rglob('*.js'))]
cover_dir = www / 'covers'
cover_dir.mkdir(exist_ok=True)
for image in sorted((web.parents[1] / 'assets' / 'covers').glob('*.jpg')):
    shutil.copyfile(image, cover_dir / image.name)
    files.append(f'covers/{image.name}')
index = (www/'index.html').read_bytes()
if args.cloud_read_only:
    index = index.replace(b'<html lang="zh-CN">', b'<html lang="zh-CN" data-cloud-access="read-only">', 1)
    if b'data-cloud-access="read-only"' not in index:
        parser.error('could not set the read-only access mode in index.html')
integrity = {path: 'sha256-' + base64.b64encode(hashlib.sha256(index if path == 'index.html' else (www/path).read_bytes()).digest()).decode() for path in files}
shell = json.dumps([('./', integrity['index.html'])] + [('./'+path, integrity[path]) for path in files])
worker = '''const manifest=new Map(SHELL.map(([path,integrity])=>[new URL(path,self.registration.scope).href,integrity]));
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
'''
version = hashlib.sha256((shell + worker).encode()).hexdigest()[:16]
sw = "const PREFIX='feinotes-web:'+self.registration.scope+':';\nconst CACHE=PREFIX+'%s';\nconst SHELL=%s;\n" % (version,shell) + worker
if not args.cloud_read_only:
    (www/'sw.js').write_text(sw)
print('Offline shell:',version)
if args.website:
    shutil.copytree(website, site)
    dest = site / 'web'
    for name in [*files, 'Inter-OFL.txt', 'IBMPlexSans-OFL.txt', 'JetBrainsMono-OFL.txt', 'THIRD_PARTY.md']:
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        if name == 'index.html':
            target.write_bytes(index)
        else:
            shutil.copyfile(www / name, target)
    (dest/'sw.js').write_text(sw)
    if args.config:
        shutil.copyfile(config, dest / 'config.json')
    print('Staged website and /web/ at', site)
elif args.config:
    dest=web/'deploy-bundle'
    if dest.exists():shutil.rmtree(dest)
    shutil.copytree(www,dest,ignore=shutil.ignore_patterns('*.d.ts'))
    shutil.copyfile(config,dest/'config.json')
    wasm=dest/'wasm/feinotes_bg.wasm'
    wasm.write_bytes(gzip.compress(wasm.read_bytes(),compresslevel=9,mtime=0))
    headers=[{'source':'/wasm/feinotes_bg.wasm','headers':[{'key':'Content-Type','value':'application/wasm'},{'key':'Content-Encoding','value':'gzip'}]}, {'source':'/sw.js','headers':[{'key':'Cache-Control','value':'no-cache'}]}, {'source':'/config.json','headers':[{'key':'Cache-Control','value':'no-store'}]}]
    (dest/'vercel.json').write_text(json.dumps({'headers':headers}))
    manifest=[]
    for p in sorted(dest.rglob('*')):
        if p.is_file():
            data=p.read_bytes();manifest.append({'file':str(p.relative_to(dest)),'sha':hashlib.sha1(data).hexdigest(),'size':len(data)})
    (web/'upload-manifest.json').write_text(json.dumps(manifest))
    print('Prepared',len(manifest),'files,',sum(f['size'] for f in manifest),'bytes')

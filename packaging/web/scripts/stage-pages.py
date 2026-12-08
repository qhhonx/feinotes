#!/usr/bin/env python3
"""Stage the Pages workspace with the locally built editor."""
from argparse import ArgumentParser
from base64 import b64encode
import gzip
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

web = Path(__file__).resolve().parents[1]
shell = web.parents[1] / "website" / "w"
built = web / "www" / "wasm"

parser = ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path)
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--production-acceptance", action="store_true",
                    help="also stage an isolated production write acceptance workspace")
mode.add_argument("--production-write", action="store_true",
                  help="stage the signed-in editing Beta for the public /w/ route")
args = parser.parse_args()
output = args.output.resolve()
if output.is_relative_to(web.parents[1]):
    sys.exit("stage the Pages package outside the source tree")
if output.exists():
    sys.exit("choose a new staging directory")
access_pattern = r'data-cloud-access="(?:read-only|production-write)"'
if len(re.findall(access_pattern, (shell / "index.html").read_text())) != 1:
    sys.exit("the Pages host must declare exactly one production access mode")
for name in ("feinotes.js", "feinotes_bg.wasm"):
    if not (built / name).is_file():
        sys.exit("build the Web editor with build.sh before staging")
if not shutil.which("brotli"):
    sys.exit("install the Brotli CLI before staging the Pages workspace")

staged = output / "w"
shutil.copytree(shell, staged, ignore=shutil.ignore_patterns("wasm", "covers", "config.json"))
index = staged / "index.html"
access = "production-write" if args.production_write else "read-only"
index.write_text(re.sub(access_pattern, f'data-cloud-access="{access}"', index.read_text()))
wasm = staged / "wasm"
wasm.mkdir()
shutil.copyfile(built / "feinotes.js", wasm / "feinotes.js")
editor = built / "feinotes_bg.wasm"
(wasm / "feinotes_bg.wasm.gz").write_bytes(gzip.compress(editor.read_bytes(), mtime=0))
subprocess.run(["brotli", "-q", "11", "-o", str(wasm / "feinotes_bg.wasm.br"), str(editor)], check=True)
if (built / "snippets").is_dir():
    shutil.copytree(built / "snippets", wasm / "snippets")

cover_dir = staged / "covers"
cover_dir.mkdir(exist_ok=True)
for image in sorted((web.parents[1] / "assets" / "covers").glob("*.jpg")):
    shutil.copyfile(image, cover_dir / image.name)

worker = staged / "sw.js"
script = worker.read_text()
manifest = re.search(r"^const SHELL=(.+);$", script, re.M)
assert manifest, "existing Pages worker requires a shell manifest"
paths = [path for path, _ in json.loads(manifest[1]) if not path.startswith(("./wasm/snippets/", "./covers/"))]
for name in ("./apple-upload-ticket.js", "./release-access.js", "./wasm/feinotes_bg.wasm.br",
             "./startup-home.js", "./a11y-controls.js", "./open-app-banner.js", "./brotli-stream.js", "./vendor/brotli-dec-wasm/brotli_dec_wasm.js",
             "./vendor/brotli-dec-wasm/brotli_dec_wasm_bg.wasm",
             "./vendor/brotli-dec-wasm/LICENSE-MIT", "./vendor/brotli-dec-wasm/LICENSE-Apache"):
    if name not in paths:
        paths.append(name)
paths.extend(f"./{item.relative_to(staged)}" for item in sorted(wasm.rglob("snippets/**/*.js")))
paths.extend(f"./{item.relative_to(staged)}" for item in sorted(cover_dir.glob("*.jpg")))
integrity = []
for path in paths:
    data = (staged / ("index.html" if path == "./" else path)).read_bytes()
    integrity.append([path, "sha256-" + b64encode(sha256(data).digest()).decode()])
manifest_json = json.dumps(integrity)
body = script[manifest.end():]
version = sha256((manifest_json + body).encode()).hexdigest()[:16]
header = re.sub(r"^const CACHE=.+;$", f"const CACHE=PREFIX+'{version}';", script[:manifest.start()], flags=re.M)
worker.write_text(header + f"const SHELL={manifest_json};" + body)
print(f"Staged {len(integrity)} verified assets under {staged}")

if args.production_acceptance:
    acceptance = staged / "acceptance"
    shutil.copytree(staged, acceptance, ignore=shutil.ignore_patterns("acceptance", "sw.js", "config.json"))
    index = acceptance / "index.html"
    text = index.read_text().replace('data-cloud-access="read-only"', 'data-cloud-access="production-pilot"', 1)
    index.write_text(text.replace("<title>飞记 · Beta</title>", "<title>飞记 · 写入验收</title>", 1))
    print(f"Staged isolated production acceptance under {acceptance}")

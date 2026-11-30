#!/bin/zsh
# Register the Fei Notes native messaging host for macOS Chrome or Edge.
set -euo pipefail

python3 - "${0:A:h}" "$@" <<'PY'
import argparse
import hashlib
import json
from pathlib import Path
import re
import shlex
import sys

home = Path(sys.argv[1])
parser = argparse.ArgumentParser(description="Register the Fei Notes clipper host on macOS.")
parser.add_argument("--id", help="extension ID shown on the browser's extensions page")
parser.add_argument("--browser", choices=("chrome", "edge"), default="chrome")
parser.add_argument("--preview", type=Path, help="directory printed by build-preview.py")
parser.add_argument("--user-data-dir", type=Path, help="explicit Chromium data directory for an isolated browser profile")
args = parser.parse_args(sys.argv[2:])

ext = home.parent
digest = hashlib.sha256(str(ext).encode()).hexdigest()[:32]
ext_id = args.id or "".join(chr(ord("a") + int(c, 16)) for c in digest)
if not re.fullmatch("[a-p]{32}", ext_id):
    parser.error("expected a 32-letter Chrome extension ID")

root = (args.user_data_dir or Path.home() / "Library/Application Support" /
        {"chrome": "Google/Chrome", "edge": "Microsoft Edge"}[args.browser]).resolve()
folder = root / "NativeMessagingHosts"
host = home / "feinotes_clip_host.py"
python = Path(sys.executable).resolve()
variables = []
if args.preview:
    preview = args.preview.resolve(strict=True)
    app = preview / "Fei Notes Clipper Preview.app"
    if not (app / "Contents/MacOS/quiet_md").is_file():
        parser.error("--preview must point to a directory produced by build-preview.py")
    variables = ["FEI_NOTES_CLIP_APP=" + shlex.quote(str(app)),
                 "FEI_NOTES_CLIP_INBOX=" + shlex.quote(str(preview / "inbox"))]

folder.mkdir(parents=True, exist_ok=True)
launcher = folder / "app.feinotes.clip-host"
launcher.write_text(
    "#!/bin/sh\n" + (f"export {' '.join(variables)}\n" if variables else "") +
    f"exec {shlex.quote(str(python))} {shlex.quote(str(host))} \"$@\"\n", encoding="utf-8")
launcher.chmod(0o700)
manifest = {
    "name": "app.feinotes.clip",
    "description": "Fei Notes Clipper",
    "path": str(launcher),
    "type": "stdio",
    "allowed_origins": [f"chrome-extension://{ext_id}/"],
}
dest = folder / "app.feinotes.clip.json"
dest.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
print(f"Extension directory: {ext}\nExtension ID: {ext_id}\nNative host manifest: {dest}")
PY

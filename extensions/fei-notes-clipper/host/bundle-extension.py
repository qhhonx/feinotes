#!/usr/bin/env python3
"""Stage the Chromium extension inside a Fei Notes application bundle."""

import json
from pathlib import Path
import re
import shutil
import sys

ROOT = Path(__file__).resolve().parents[1]

# Public DER key. Keep this stable so loading a new Mac release preserves the
# installed extension's ID and browser preferences.
PUBLIC_KEY = (
    "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2YzWU36UAvdVeSsrTZsQSsWEqP5vt8oR2w5J"
    "TOf2sbrHsiesKldxsKCaekhXQm9/Y1LRqalcbyTjycwFy60zzF+cNBqWIBO5T51fYgWogV0ViDcPfQH"
    "wjIDbsLJ+8C+VsSHvTwKTEn9Veu8BY/RX3dCACP/5YQkgj9GOi9oH9UZvghqmTeSzzeOuzNRUrnoJSg"
    "MrwryJQrKB5Rwgk+wAVSOtB4QAS3Uy6yWv0oDHOMRuO/ImfS2G5Ds2h/4jLdzVqQIZHYal364l+Mx"
    "J7MciaqyxcE9bcrNjt7DHYomN7fSBNl0mIauOWtF34k08ZHcQfRSs3j6wRCbfVSXsESEjvwIDAQAB"
)


def bundle(resources: Path, app_version: str):
    version = app_version.split("-", 1)[0].split("+", 1)[0]
    if (not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){0,3}", version)
            or not any(map(int, version.split("."))) or max(map(int, version.split("."))) > 65535):
        raise ValueError(f"Unsupported Chromium extension version: {app_version}")
    dest = resources / "FeiNotesClipper"
    dest.mkdir()
    for name in ("media.js", "images.js", "extract.js", "picker.js", "popup.js", "popup.html", "popup.css"):
        shutil.copy2(ROOT / name, dest / name)
    for language in ("en", "zh_CN"):
        target = dest / "_locales" / language
        target.mkdir(parents=True)
        shutil.copy2(ROOT / "_locales" / language / "messages.json", target)
    manifest = json.loads((ROOT / "manifest.json").read_text())
    (dest / "icons").mkdir()
    for name in manifest["icons"].values():
        shutil.copy2(ROOT / name, dest / name)
    manifest.update(key=PUBLIC_KEY, version=version, version_name=app_version)
    (dest / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    background = (ROOT / "background.js").read_text()
    legacy = 'const HOST = "app.feinotes.clip";'
    if background.count(legacy) != 1:
        raise ValueError("Native host declaration changed")
    (dest / "background.js").write_text(background.replace(legacy, 'const HOST = "app.feinotes.clipper";'))


if __name__ == "__main__":
    bundle(Path(sys.argv[1]), sys.argv[2])

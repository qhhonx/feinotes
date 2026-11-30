#!/usr/bin/env python3
"""Check the extension's public package without Chrome or an app install."""

import base64
import hashlib
import json
from pathlib import Path
import plistlib
import re
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
manifest = json.loads((ROOT / "manifest.json").read_text())
popup = (ROOT / manifest["action"]["default_popup"]).read_text()
english = json.loads((ROOT / "_locales/en/messages.json").read_text())
chinese = json.loads((ROOT / "_locales/zh_CN/messages.json").read_text())

assert english.keys() == chinese.keys(), "Both locales must expose the same messages"
message_keys = set(re.findall(r'__MSG_(\w+)__', json.dumps(manifest)))
message_keys.update(re.findall(r'data-(?:message|placeholder)="(\w+)"', popup))
for key in message_keys:
    assert all(locale[key]["message"].strip() for locale in (english, chinese)), key

icons = {str(size): f"icons/fei-notes-{size}.png" for size in (16, 32, 48, 128)}
assert icons == manifest["icons"] == manifest["action"]["default_icon"]
for path in {*icons.values(), manifest["background"]["service_worker"], *re.findall(r'(?:src|href)="([^"]+)"', popup)}:
    assert (ROOT / path).is_file(), path
for size, path in icons.items():
    png = (ROOT / path).read_bytes()
    assert len(png) > 29 and png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR", path
    assert struct.unpack(">II", png[16:24]) == (int(size), int(size)), path
    offset = 8
    while offset < len(png):
        length, chunk = struct.unpack(">I4s", png[offset:offset + 8])
        assert chunk not in {b"eXIf", b"iTXt", b"tEXt", b"zTXt"}, f"{path} contains embedded metadata"
        offset += 12 + length
    assert offset == len(png), path

assert set(manifest["commands"]) == {"clip-article", "clip-selection", "clip-area", "clip-link"}
ids = set()
for version in ("1.2.3", "1.2.4-beta.1"):
    with tempfile.TemporaryDirectory() as contents:
        contents = Path(contents)
        resources = contents / "Resources"
        resources.mkdir()
        info = contents / "Info.plist"
        info.write_bytes(plistlib.dumps({"CFBundleIdentifier": "local.feinotes.clipper-preview.test",
                                        "CFBundleURLTypes": [{"CFBundleURLSchemes": ["feinotes"]}]}))
        subprocess.run([sys.executable, str(ROOT / "host/bundle-extension.py"), resources, version], check=True)
        directory = Path(resources) / "FeiNotesClipper"
        assert {file.name for file in directory.iterdir()} == {
            "manifest.json", "background.js", "extract.js", "media.js", "images.js", "picker.js",
            "popup.html", "popup.css", "popup.js", "_locales", "icons",
        }
        packaged = json.loads((directory / "manifest.json").read_text())
        assert packaged["version"] == version.split("-")[0] and packaged["version_name"] == version
        digest = hashlib.sha256(base64.b64decode(packaged["key"], validate=True)).hexdigest()[:32]
        ids.add(digest.translate(str.maketrans("0123456789abcdef", "abcdefghijklmnop")))
        assert 'const HOST = "app.feinotes.clipper";' in (directory / "background.js").read_text()
        assert plistlib.loads(info.read_bytes())["CFBundleURLTypes"] == [{"CFBundleURLSchemes": ["feinotes"]}]
        assert list(resources.iterdir()) == [directory], "Setup is built into the Fei Notes app"
assert len(ids) == 1, "Bundled extension ID must survive a version update"

print("extension package checks passed")

#!/usr/bin/env python3
"""Check the inbox, app receipt and native messaging frame handling."""

import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from unittest.mock import patch

HOST = Path(__file__).resolve().parents[1] / "host" / "feinotes_clip_host.py"
sys.path.insert(0, str(HOST.parent))
import feinotes_clip_host as host


def main():
    with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, FEI_NOTES_CLIP_INBOX=tmp):
        inbox = Path(tmp)
        payload = {"version": 1, "mode": "article", "title": "验收样文",
                   "url": "https://ex.test/clip/sample", "html": "<h1>验收样文</h1><p>hello</p>"}

        def receive(clip_id):
            body = inbox / f"{clip_id}.json"
            assert body.stat().st_mode & 0o777 == 0o600
            assert json.loads(body.read_bytes()) == payload
            body.with_suffix(".receipt").write_text('{"ok":true,"result":"link-fallback"}')

        with patch.object(host, "open_clip", receive):
            assert host.handle(payload) == {"ok": True, "result": "link-fallback"}
        assert not list(inbox.iterdir())

        paste = {"version": 1, "mode": "paste", "title": "Pasted content", "url": "", "html": "<b>hello</b>"}
        assert json.loads(host.normalize(paste)) == paste

        with patch.object(host, "open_clip", side_effect=OSError("launch failed")):
            try:
                host.handle(payload)
            except OSError:
                pass
            else:
                raise AssertionError("expected failed launch to be surfaced")
        assert not list(inbox.iterdir())

        invalid = json.dumps(payload | {"url": "javascript:alert(1)"}).encode()
        frame = struct.pack("=I", len(invalid)) + invalid
        output = subprocess.run([sys.executable, str(HOST)], input=frame, capture_output=True, check=True).stdout
        assert struct.unpack("=I", output[:4])[0] == len(output) - 4
        assert json.loads(output[4:]) == {"ok": False, "error": "unsupported clip URL"}
        assert not list(inbox.iterdir())

    print("native host tests passed")


if __name__ == "__main__":
    main()

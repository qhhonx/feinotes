#!/usr/bin/env python3
"""Send a Chromium clip to the macOS app and wait for its import receipt."""

from __future__ import annotations

import argparse
import json
import os
import struct
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from urllib.parse import urlsplit

CLIP_LIMIT = 32 * 1024 * 1024
TITLE_LIMIT = 500
URL_LIMIT = 8 * 1024
MODES = {"article", "selection", "link", "paste"}


def inbox_dir() -> Path:
    override = os.environ.get("FEI_NOTES_CLIP_INBOX")
    return Path(override) if override else Path.home() / "Library/Application Support/Fei Notes/Clip Inbox"


def normalize(payload: dict) -> bytes:
    if payload.get("version", 1) != 1:
        raise ValueError("unsupported clip version")
    mode = payload.get("mode")
    if mode not in MODES:
        raise ValueError("clip mode missing")
    title = payload.get("title", "")
    url = payload.get("url", "")
    html = payload.get("html", "")
    if not all(isinstance(s, str) for s in (title, url, html)):
        raise ValueError("clip fields must be strings")
    url = url.strip()
    parsed = urlsplit(url)
    web_url = (parsed.scheme in {"http", "https"} and parsed.hostname
               and len(url.encode("utf-8")) <= URL_LIMIT and not any(ord(c) < 32 or ord(c) == 127 for c in url))
    if (mode == "paste" and url) or (mode != "paste" and not web_url):
        raise ValueError("unsupported clip URL")
    body = {"version": 1, "mode": mode, "title": title.strip()[:TITLE_LIMIT],
            "url": url, "html": "" if mode == "link" else html}
    data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    if len(data) > CLIP_LIMIT:
        raise ValueError("clip is too large")
    return data


def write_clip(data: bytes) -> tuple[str, Path]:
    clip_id = str(uuid.uuid4())
    folder = inbox_dir()
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    path = folder / f"{clip_id}.json"
    tmp = tempfile.NamedTemporaryFile(dir=folder, prefix=".", delete=False)
    temp = Path(tmp.name)
    try:
        with tmp:
            tmp.write(data)
        temp.replace(path)
    finally:
        temp.unlink(missing_ok=True)
    return clip_id, path


def open_clip(clip_id: str) -> None:
    app = os.environ.get("FEI_NOTES_CLIP_APP")
    args = ["/usr/bin/open"]
    if app:
        args.extend(["-a", app])
    args.append(f"feinotes://clip/{clip_id}")
    launched = subprocess.run(args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, timeout=5)
    if launched.returncode != 0:
        raise RuntimeError("无法启动支持剪存的飞记：" + launched.stderr.strip())


def handle(payload: dict) -> dict:
    clip_id, path = write_clip(normalize(payload))
    receipt = path.with_suffix(".receipt")
    try:
        open_clip(clip_id)
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            try:
                return json.loads(receipt.read_bytes())
            except FileNotFoundError:
                time.sleep(0.05)
        raise RuntimeError("飞记没有确认此次剪存。请检查当前打开的是支持剪存的飞记版本。")
    finally:
        path.unlink(missing_ok=True)
        receipt.unlink(missing_ok=True)


def read_native() -> dict | None:
    raw = sys.stdin.buffer.read(4)
    if not raw:
        return None
    if len(raw) != 4:
        raise ValueError("invalid native message header")
    (length,) = struct.unpack("=I", raw)
    if not 0 < length <= CLIP_LIMIT:
        raise ValueError("native message is too large")
    data = sys.stdin.buffer.read(length)
    if len(data) != length:
        raise ValueError("incomplete native message")
    return json.loads(data)


def write_native(msg: dict) -> None:
    data = json.dumps(msg, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(struct.pack("=I", len(data)))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()


def main() -> int:
    parser = argparse.ArgumentParser(description="飞记剪存 native host")
    parser.add_argument("--file", type=Path, help="read a clip JSON file and open it in Fei Notes")
    parser.add_argument("--json", help="clip JSON on the command line")
    args, _ = parser.parse_known_args()
    manual = args.file is not None or args.json is not None
    try:
        msg = json.loads(args.file.read_bytes() if args.file else args.json) if manual else read_native()
        if msg is None:
            return 0
        reply = handle(msg)
    except (subprocess.SubprocessError, OSError) as exc:
        reply = {"ok": False, "error": f"无法把剪存交给飞记：{exc}"}
    except Exception as exc:
        reply = {"ok": False, "error": str(exc)}
    if manual:
        print(json.dumps(reply, ensure_ascii=False))
        return 0 if reply.get("ok") else 1
    write_native(reply)
    return 0


if __name__ == "__main__":
    sys.exit(main())

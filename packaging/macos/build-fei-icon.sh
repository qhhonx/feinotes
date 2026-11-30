#!/bin/sh
# SPDX-License-Identifier: MIT
# Package the same Fei Notes artwork for release and local preview bundles.
set -eu

destination=${1:?Expected the destination .icns path}
source_dir=$(cd "$(dirname "$0")" && pwd)
python3 - "$source_dir/fei-notes.png" "$destination" <<'PY'
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

source, destination = sys.argv[1:]
# ICNS PNG representations include the standard and Retina point sizes.
sizes = ((b"icp4", 16), (b"icp5", 32), (b"ic11", 32), (b"ic12", 64),
         (b"ic07", 128), (b"ic08", 256), (b"ic13", 256), (b"ic09", 512),
         (b"ic14", 512), (b"ic10", 1024))

with tempfile.TemporaryDirectory() as tmp:
    pngs = {}
    for size in sorted(set(size for _, size in sizes)):
        png = Path(tmp) / f"icon-{size}.png"
        subprocess.run(["/usr/bin/sips", "-z", str(size), str(size), source, "--out", str(png)],
                       stdout=subprocess.DEVNULL, check=True)
        pngs[size] = png.read_bytes()

def header(tag, size):
    return struct.pack(">4sI", tag, size + 8)

entries = [(header(tag, len(pngs[size])), pngs[size]) for tag, size in sizes]
index = b"".join(item for item, _ in entries)
payload = header(b"TOC ", len(index)) + index + b"".join(item + png for item, png in entries)
Path(destination).write_bytes(header(b"icns", len(payload)) + payload)
PY

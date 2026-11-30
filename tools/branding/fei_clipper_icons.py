#!/usr/bin/env python3
"""Generate Chromium icons from the Fei Notes app icon. Requires Pillow."""

import argparse
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "packaging/macos/fei-notes.png"
OUTPUT = ROOT / "extensions/fei-notes-clipper/icons"
SIZES = (16, 32, 48, 128)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare the committed icons with the source")
    args = parser.parse_args()
    with Image.open(SOURCE) as image:
        source = image.convert("RGBA")
    for size in SIZES:
        path = OUTPUT / f"fei-notes-{size}.png"
        icon = source.resize((size, size), Image.Resampling.LANCZOS)
        icon.info.clear()
        if args.check:
            with Image.open(path) as existing:
                if (existing.size != icon.size or existing.mode != icon.mode
                        or existing.tobytes() != icon.tobytes() or existing.info):
                    raise SystemExit(f"Regenerate {path.relative_to(ROOT)} with {Path(__file__).relative_to(ROOT)}")
        else:
            icon.save(path, optimize=True)


if __name__ == "__main__":
    main()

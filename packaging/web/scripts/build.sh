#!/bin/bash
set -euo pipefail
web="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$web/../.." && pwd)"
bindgen="${WASM_BINDGEN:-wasm-bindgen}"
cd "$repo"
expected="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/"/,"",$3); print $3; exit}' Cargo.lock)"
if [[ "$("$bindgen" --version)" != "wasm-bindgen $expected" ]]; then
  printf 'Set WASM_BINDGEN to wasm-bindgen-cli %s\n' "$expected" >&2
  exit 1
fi
profile="${FEINOTES_WEB_PROFILE:-web}"
target="${CARGO_TARGET_DIR:-target}"
rustup run "${FEINOTES_RUST_TOOLCHAIN:-1.99.1}" cargo build --locked --target wasm32-unknown-unknown \
  --features web-sync --bin quiet_md --profile "$profile" "$@"
"$bindgen" --target web --no-typescript --remove-name-section --out-name feinotes --out-dir "$web/www/wasm" \
  "$target/wasm32-unknown-unknown/$profile/quiet_md.wasm"
python3 "$web/scripts/prepare-static.py"

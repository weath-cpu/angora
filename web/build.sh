#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

cargo build --release --target wasm32-unknown-unknown --lib
cp target/wasm32-unknown-unknown/release/angora.wasm web/angora.wasm
printf 'wrote %s\n' "$root/web/angora.wasm"

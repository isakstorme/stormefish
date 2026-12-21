#!/usr/bin/env bash
# Builds Stormefish for the browser: target/wasm/stormefish.wasm, plus
# stormefish-worker.js, a Web Worker that runs it. Copy both next to a board
# page; see wasm/src/lib.rs for the interface.
#
#   scripts/build_wasm.sh             builds into target/wasm/
#   scripts/build_wasm.sh <directory> also copies both files there
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd -P)
out_dir=${1:-}
[[ -n $out_dir ]] && out_dir=$(mkdir -p "$out_dir" && cd "$out_dir" && pwd -P)
cd "$project"

rustup target list --installed 2>/dev/null | grep -q '^wasm32-unknown-unknown$' ||
    rustup target add wasm32-unknown-unknown
# The search recurses deeply; give it a larger stack than the 1 MB default.
RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-zstack-size=8388608" \
    cargo build --release --quiet --target wasm32-unknown-unknown \
    --manifest-path wasm/Cargo.toml --target-dir target/wasm-build
mkdir -p target/wasm
cp target/wasm-build/wasm32-unknown-unknown/release/stormefish_wasm.wasm target/wasm/stormefish.wasm
cp wasm/stormefish-worker.js target/wasm/
echo "Built target/wasm/stormefish.wasm ($(du -h target/wasm/stormefish.wasm | cut -f1)) from $(git describe --always --dirty)"
if [[ -n $out_dir ]]; then
    cp target/wasm/stormefish.wasm target/wasm/stormefish-worker.js "$out_dir/"
    echo "Copied to $out_dir"
fi

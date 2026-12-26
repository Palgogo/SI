#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Production build never enables the trace-test feature.
cargo build --locked --target wasm32-unknown-unknown --release --lib
wasm-bindgen --version | grep -Fx 'wasm-bindgen 0.2.131'
mkdir -p dist/pkg tmp/fixtures
cp static/* dist/
wasm-bindgen --target web --out-dir dist/pkg target/wasm32-unknown-unknown/release/si_wasm.wasm
python3 tools/fixtures.py tmp/fixtures
cp tmp/fixtures/host-text.siq dist/demo.siq
# Explicitly reject a trace-test binding in the production JavaScript.
if grep -q 'fixture_traces' dist/pkg/si_wasm.js; then echo 'Raw trace test API escaped into production'; exit 1; fi
printf 'Offline demo generated in web-preview/dist\n'

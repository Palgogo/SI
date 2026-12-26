#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p tmp/trace tmp/fixtures
python3 tools/fixtures.py tmp/fixtures
# Native reference tests (same code and source goldens).
cargo test --locked --all-features
# Actual WASM runtime gets its own test-only glue, never shipped with demo.
cargo build --locked --target wasm32-unknown-unknown --release --lib --features trace-test
wasm-bindgen --target nodejs --out-dir tmp/trace target/wasm32-unknown-unknown/release/si_wasm.wasm
node tools/test-trace.cjs tmp/trace/si_wasm.js tmp/fixtures

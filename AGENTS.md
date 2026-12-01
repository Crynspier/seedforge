# SeedForge Agent Guide

Concise repository guardrails for AI coding agents and contributors.

## Core Invariants
- **Bit-exact VM parity**: `decoders/seedforge.h` (C99), `decoders/seedforge.glsl` (GLSL ES 3.00), `decoders/seedforge.wgsl` (WGSL), `wasm/src/lib.rs` (no_std Wasm), and `encoder/src/main.rs` must agree on the 13 opcodes and `.sfg` v1 wire format (`24 + 6 * num_ops` bytes).
- **Wasm budget**: `wasm/target/wasm32-unknown-unknown/release/seedforge_wasm.wasm` must stay under 8,192 bytes (`#![no_std]`).
- **Modular demo**: Keep `demo/index.html`, `demo/styles.css`, `demo/app.js`, and `demo/encoder_worker.js` separate. Never inline base64 Wasm blobs into HTML; run `python tools/build_demo.py` to sync `seedforge.glsl`, `seedforge.wasm`, and `presets.json`.
- **Off-main-thread encoding**: Keep the 28-feature evolutionary inverse encoder inside `demo/encoder_worker.js`.
- **Safety & hygiene**: Never add `.unwrap()` in CLI paths (`encoder/src/main.rs` returns `Result<(), String>`), handle WebGL2 null/context-loss gracefully, revoke all `URL.createObjectURL` handles, and avoid empty `catch {}` blocks.

## Verification Commands
```sh
cppcheck --enable=warning,performance,portability --error-exitcode=1 include/ decoders/ tests/
gcc -std=c99 -Wall -Wextra -Werror -Wpedantic -fanalyzer -O2 tests/test_seedforge.c -lm -o build/test_seedforge && ./build/test_seedforge
(cd encoder && cargo test && cargo clippy --all-targets -- -D warnings)
(cd wasm && cargo test && cargo clippy --target wasm32-unknown-unknown -- -D warnings && cargo build --release --target wasm32-unknown-unknown)
python tools/build_demo.py
ruff check .
biome lint demo/
htmlhint demo/index.html
```

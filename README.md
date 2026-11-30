# SeedForge

**Asymmetric inverse-procedural micro-codec compiling tileable textures into 64–256 byte deterministic bytecode programs (`.sfg`) with a `6.1 KB` zero-dependency PBR decoder.**

**[Live Interactive Studio & URL-Hash Gallery](https://crynspier.github.io/seedforge/)**

Instead of shipping megabytes of static PNG/WebP tiling textures that blur under magnification, `SeedForge` fits a compact, fixed-ISA procedural bytecode program on the 2D torus $\mathbb{T}^2 = [0, 1)^2$. Every `.sfg` file decodes cleanly at **infinite resolution** into seamlessly tileable **Albedo, Height, Roughness, and Tangent-Space Normal** maps—and fits inside a shareable `#sfg=...` URL hash with zero backend storage.

## Highlights

- **Tiny `.sfg` v1 binary format ([spec/SFG_FORMAT.md](spec/SFG_FORMAT.md))**: 8-instruction materials are **72 bytes** (~96 URL-safe Base64 characters; **>21,000× smaller** than a raw 1024×1024 RGB texture).
- **Zero-dependency cross-platform decoders**:
  - `decoders/seedforge.h` — Single-header C99 (`#define SEEDFORGE_IMPLEMENTATION`), zero heap allocations.
  - `decoders/seedforge.glsl` & `decoders/seedforge.wgsl` — Drop-in WebGL2 / WebGPU fragment decoders.
  - `demo/seedforge.wasm` — **`6,219 bytes` (6.07 KB) `no_std` WebAssembly binary**.
- **Hybrid inverse encoder (`encoder/`)**: Zero-dependency native Rust CLI (`seedforge`) using a 28-feature multi-scale perceptual descriptor (luminance quantiles, periodic Sobel anisotropy, pyramid variances, spatial autocorrelations) + 10 canonical procedural skeletons + adaptive `(1+λ)` evolutionary optimization. Includes `python/seedforge_cli.py` for direct PNG/JPG/WebP I/O.
- **Interactive WebGL2 + Wasm studio (`demo/index.html`)**: Inspect 10 built-in 72-byte materials, zoom up to **800% with zero pixelation**, toggle **Lit PBR / Albedo / Normal / Roughness**, drop any tileable photo to watch it evolve live in-browser, inspect the 72-byte hex dump, and copy shareable `#sfg=...` URLs.

## Quick Start

Requires the Rust toolchain for `encoder/`. Using `python/seedforge_cli.py` for PNG/JPG/WebP I/O also requires Python 3 with Pillow (`pip install pillow`); the native `seedforge` CLI accepts `.ppm` inputs directly and supports `presets <out_dir>`.

```bash
# Build zero-dependency native Rust encoder CLI
cd encoder && cargo build --release && cd ..

# Install Pillow for the Python PNG/JPG/WebP wrapper
pip install pillow

# Encode any PNG/JPG/WebP tileable texture into a 72-byte .sfg program
python python/seedforge_cli.py encode rock.png -o rock.sfg --iters 140

# Inspect bytecode disassembly, hex dump & URL hash
./encoder/target/release/seedforge inspect rock.sfg

# Decode at any resolution with derived tangent-space Normal map
python python/seedforge_cli.py decode rock.sfg -o rock_1k.png --size 1024 --normal rock_normal.png
```

## Quick Start (C99 Decoder)

```c
#define SEEDFORGE_IMPLEMENTATION
#include "decoders/seedforge.h"

sfg_program prog;
if (sfg_parse(sfg_bytes, sfg_len, &prog)) {
    sfg_sample pbr;
    sfg_eval_pbr(&prog, u, v, 1.0f / 512.0f, &pbr);
    /* Use pbr.r/g/b (Albedo), pbr.nx/ny/nz (Normal), pbr.roughness, pbr.height */
}
```

## Verified Metrics

| Metric | Measured Result |
| :--- | :--- |
| **Compiled Wasm decoder (`no_std`)** | **6,219 bytes (6.07 KB)** |
| **Encoded `.sfg` material size** | **72 bytes** (8 toroidal VM ops + 4-stop PBR palette) |
| **Inverse encode speed (Rust CLI)** | **~0.7 s** per material (256×256 input, 100 iters) |
| **Toroidal wrap & roundtrip** | **10 / 10** presets bit-exact `.sfg` roundtrip & seamless across $\mathbb{T}^2$ (C99); Wasm decode verified in CI |

## Build & Verify

```bash
# Run C99 roundtrip and seamless toroidal wrap test suite (CMake 3.16+ & C99 compiler)
cmake -S . -B build && cmake --build build && ctest --test-dir build --output-on-failure

# Build the no_std Wasm decoder (requires: rustup target add wasm32-unknown-unknown)
cd wasm && cargo build --release --target wasm32-unknown-unknown && cd ..
cp wasm/target/wasm32-unknown-unknown/release/seedforge_wasm.wasm demo/seedforge.wasm

# Bundle the standalone interactive studio into demo/index.html (Python 3 stdlib)
python tools/build_demo.py
```

## License

MIT — see [LICENSE](LICENSE).

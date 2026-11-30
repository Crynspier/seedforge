# SeedForge — Asymmetric Inverse-Procedural Micro-Codec for Infinite-Resolution Tileable Textures

## 1. Name and Concept
**`SeedForge`** is an **asymmetric, inverse-procedural micro-codec** for tileable organic textures and heightmaps (stone, bark, rust, terrain, clouds, fabric). An offline encoder analyzes a target raster image (e.g., a 1024×1024 PNG) and compiles it into a **64-to-256-byte deterministic bytecode program** (`.sfg`). A **< 4 KB zero-dependency decoder** (CPU or GLSL/WGSL) executes that bytecode to synthesize a perceptually matched, **seamlessly tileable, infinite-resolution** texture—plus optional derived normal and roughness maps.

---

## 2. Originality & Competitive Verification
* **Verification Date:** November 30, 2026
* **Qualification Status:** **QUALIFIES — Condition 1 (No meaningful existing equivalent)**

### Existing Projects Discovered
1. **`yiwei-hu/SVBRDF-Proceduralization`** (`https://github.com/yiwei-hu/SVBRDF-Proceduralization`, SIGGRAPH 2022)
   * **Status:** Academic research codebase.
   * **Overlap:** Inverse procedural modeling of material maps.
   * **Difference:** Semi-automatic Python/PyTorch pipeline requiring manual strokes and heavy desktop dependencies; does not compile to a 64–256 byte bytecode format with a < 4 KB standalone decoder.
2. **Procedural Material Generation with Large Vision-Language Models** (arXiv:2501.18623, Feb 2025)
   * **Status:** Recent academic research.
   * **Overlap:** Automated procedural material generation.
   * **Difference:** Uses massive Vision-Language Models to generate high-level node graphs, not a lightweight statistical/differentiable compiler targeting a tiny fixed-ISA bytecode VM.
3. **`KhronosGroup/glTF#1889` (`IKEA_procedural_images`, Oct 2020)** & **`MatthewLacerda2/rusty` (`Snyder`, Nov 2026)**
   * **Status:** Specification discussion / active forward texture graph baker.
   * **Overlap:** Declarative procedural texture recipes.
   * **Difference:** Forward authoring systems (artists or agents write Lua/JSON DAGs by hand) rather than an inverse raster-to-bytecode micro-codec.
4. **NVIDIA Neural Texture Compression (NTC, 2023)**
   * **Status:** Active research/SDK.
   * **Overlap:** Ultra-compact texture compression.
   * **Difference:** Uses neural networks (MLPs) requiring megabytes of shared weights and GPU tensor math, not a < 4 KB deterministic math VM.

### Why `SeedForge` Is Different
It intentionally abandons pixel-exact reconstruction and neural weights in favor of **compiling a raster sample into a tiny, fixed-ISA procedural shader bytecode** (domain-warped noise, Gabor kernels, Voronoi cellular fields) optimized against multi-scale spectral/structural texture statistics.

---

## 3. Purpose and Usefulness
* **Problem solved:** Game assets, web 3D scenes, and embedded UIs spend megabytes downloading repetitive tiling textures that still blur when zoomed in. `SeedForge` shrinks a 2 MB seamless material down to ~150 bytes while making it resolution-independent.
* **Target audience:** WebGL/WebGPU developers (instant zero-bandwidth 3D scenes), mobile/indie game devs, procedural world generators, and size-constrained embedded graphics teams.

---

## 4. Technical Approach
1. **Micro-VM ISA (~16 Opcodes):** A fixed-register (4 scalar/float2D registers) bytecode VM containing only **periodic (toroidally tileable)** primitives:
   * Toroidal Simplex/Gradient noise, Worley/Voronoi distance ($F_1, F_2 - F_1$), anisotropic Gabor noise, domain-warp (`regA = eval(p + k * regB)`), contrast/bias curves, and a 4-stop cosine/LUT color ramp.
   * Because every primitive operates on $\mathbb{T}^2 = [0, 1)^2$ with integer frequencies, **seamless tiling is guaranteed by construction**.
2. **Offline Differentiable / Evolutionary Encoder:**
   * Given a target image $I$, compute a lightweight multi-scale perceptual descriptor (2D FFT radial/angular power spectrum + Sobel gradient histogram + LAB color moments + 3-level wavelet subband correlations).
   * Use a hybrid beam search / structural template library (20–30 canonical skeletons: layered fBm, cellular cracks, anisotropic streaks, spotted patterns) followed by **CMA-ES or autodiff gradient descent** to tune the ~20–40 continuous opcode parameters.
   * Quantize parameters to 8-bit/12-bit fixed point and pack into a 64–256 byte `.sfg` binary.

---

## 5. Recommended Technology
* **Decoder (runtime):** **C99** (~350 lines) + **GLSL/WGSL** (~200 lines) + **Wasm** (~4 KB). Zero dependencies.
* **Encoder (offline compiler):** **Rust** (SIMD + optional `wgpu` compute shaders) or **Python + JAX/PyTorch** for the initial prototype.
* **Why this stack:** Decoupling the heavy offline encoder from the microscopic runtime maximizes capability-per-byte where it actually ships to end users.

---

## 6. Resource Requirements
*Assumptions: 12-instruction `.sfg` program, 512×512 CPU decode or arbitrary-resolution GPU decode.*

| Metric | Realistic Estimate | Aspirational Target |
| :--- | :--- | :--- |
| **Decoder source code** | 400–600 lines (~15 KB) | Under 250 lines (~8 KB) |
| **Decoder compressed (brotli/gzip)** | 3–6 KB | Under 2 KB |
| **Decoder compiled binary / Wasm** | 5–10 KB | Under 4 KB |
| **Encoded texture size (`.sfg`)** | 96–256 bytes | 64–128 bytes |
| **Decoder RAM (GPU / scanline CPU)** | < 4 KB (pointwise) | < 1 KB (pointwise-only profile) |
| **Encoder runtime (offline)** | 10–60 seconds per texture (GPU) | Under 5 seconds |
| **Decoder speed** | < 2 ms at 1024×1024 on integrated GPU | Real-time per-fragment evaluation |

---

## 7. Demonstration
A web page where visitors can:
* **Drop any tileable photo** (or pick from 12 built-in materials) and watch the encoder evolve a candidate program live.
* **Inspect the resulting ~128-byte hex dump** side-by-side with the original 1.5 MB PNG, zoom smoothly to 800% with zero pixelation, and toggle **Albedo / Normal / Roughness** views derived from the same bytecode.
* Copy a **URL hash** containing the entire texture encoded in Base64 (~180 characters) to share it instantly with no backend storage.

---

## 8. Distribution
* Open-source CLI encoder (`seedforge encode rock.png -o rock.sfg`).
* Tiny drop-in decoders (`seedforge.h`, `seedforge.wgsl`, `seedforge.wasm`).
* Shareable URL-hash texture gallery hosted statically on GitHub Pages.

---

## 9. Development Difficulty & MVP
* **Complexity:** High on the encoder side (optimization & perceptual loss design); very low on the decoder side.
* **Hardest components:** Designing a fast, non-neural perceptual texture similarity metric that captures *structure* (cracks, veins, directionality) rather than just average color and frequency power.
* **Minimum Viable Prototype (MVP):** A fixed 8-opcode pointwise VM (toroidal fBm + Voronoi + domain warp + 4-color palette = ~48 bytes of parameters) with a Python/JAX differentiable encoder that fits grayscale heightmaps and exports `.sfg` files decoded by a 200-line C/Wasm viewer.

---

## 10. Long-Term Potential
High viral and practical appeal: a **URL-shareable 128-byte infinite-resolution texture format** immediately resonates with WebGL/Three.js developers, indie studios targeting tiny web builds, and procedural-generation communities.
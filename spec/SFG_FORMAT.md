# SeedForge Binary Format Specification (`.sfg` v1)

A `.sfg` file is a compact, deterministic, fixed-ISA bytecode program (typically **64–160 bytes**) that synthesizes a seamlessly tileable, infinite-resolution PBR texture (**Albedo**, **Height**, **Normal**, and **Roughness**) on the 2D torus $\mathbb{T}^2 = [0, 1)^2$.

## Binary Layout (Little-Endian)

| Offset | Size | Field | Description |
| :--- | :--- | :--- | :--- |
| `0` | 4 B | `magic` | ASCII `"SFG1"` (`0x53 0x46 0x47 0x31`) |
| `4` | 1 B | `version` | Format version (`1`) |
| `5` | 1 B | `num_ops` | Number of 6-byte VM instructions (`1..24`) |
| `6` | 1 B | `normal_strength` | Quantized normal bump strength `0..255` $\mapsto [0.0, 4.0]$ |
| `7` | 1 B | `flags` | Bits 0..1: `height_reg` (0..3); Bit 2: `invert_roughness` |
| `8` | 12 B | `palette[4][3]` | 4 RGB8 color ramp stops |
| `20` | 4 B | `ramp_meta[4]` | `[stop1_pos, stop2_pos, rough_min, rough_max]` (each `u8 / 255`) |
| `24` | `6 * num_ops` B | `ops[]` | Instruction stream (6 bytes per opcode) |

Total size = `24 + 6 * num_ops` bytes (e.g., 8 ops = **72 bytes**, 12 ops = **96 bytes**, 16 ops = **120 bytes**).

## Instruction Encoding (6 Bytes)

| Byte | Name | Meaning |
| :--- | :--- | :--- |
| `0` | `op` | Opcode ID (`1..14`) |
| `1` | `dst_src_mode` | `dst = b & 3`, `src = (b >> 2) & 3`, `mode = (b >> 4) & 3` (`0=SET, 1=ADD, 2=MUL, 3=LERP50`) |
| `2..5` | `p0..p3` | 4 unsigned 8-bit opcode parameters (`0..255`) |

## Opcodes (All Strictly Periodic on $\mathbb{T}^2$)

| ID | Mnemonic | Parameters `(p0, p1, p2, p3)` | Behavior |
| :---: | :--- | :--- | :--- |
| `1` | `FBM` | `fx, fy, oct_seed, persist` | Toroidal periodic gradient-value fBm (`oct = 1 + (p2 & 3)`, `seed = p2 >> 2`) |
| `2` | `RIDGED` | `fx, fy, oct_seed, persist` | Toroidal ridged multifractal (`1 - |2n - 1|`) |
| `3` | `WORLEY_F1` | `fx, fy, jitter, seed` | Toroidal Voronoi $F_1$ distance |
| `4` | `WORLEY_EDGE` | `fx, fy, jitter, seed` | Toroidal Voronoi $F_2 - F_1$ crack/cell border field |
| `5` | `GABOR` | `fx, fy, angle_bw, seed` | Periodic anisotropic oriented wavelet noise (`angle = (p2 & 15) * pi/16`) |
| `6` | `WAVE` | `kx, ky, phase, sharp` | Periodic directional bands / wood rings |
| `7` | `BRICK` | `fx, fy, mortar, stagger` | Periodic staggered brick/stone grid |
| `8` | `WARP` | `amp_x, amp_y, angle, unused` | Domain warp: `(u, v) += amp * (R[src]-0.5, R[(src+1)&3]-0.5)` |
| `9` | `WARP_RESET` | `unused` | Reset `(u, v)` to base `(u0, v0)` |
| `10` | `REMAP` | `bias, gain, lo, hi` | Smooth contrast/bias & range remap on `R[dst]` |
| `11` | `BLEND` | `blend_op, weight, unused, unused` | Combine `R[dst]` and `R[src]` (`0=lerp, 1=add, 2=mul, 3=min, 4=max, 5=absdiff`) |
| `12` | `THRESH` | `edge0, edge1, invert, band` | Smoothstep threshold / vein isolation on `R[dst]` |
| `13` | `MICRO` | `fx, fy, seed, gain` | High-frequency toroidal surface grain / pores |

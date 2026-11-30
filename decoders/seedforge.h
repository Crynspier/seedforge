/*
 * SeedForge — Zero-Dependency <4 KB Micro-VM Decoder for Infinite-Resolution
 * Seamless Tileable Procedural PBR Textures (.sfg v1 format)
 *
 * Single-header C99 library. Zero heap allocations, zero external dependencies.
 * Evaluates 64-to-256-byte .sfg bytecode programs on the 2D torus T^2 = [0,1)^2
 * to produce seamless Albedo, Height, Roughness, and Tangent-Space Normal maps
 * at arbitrary resolution.
 *
 * Usage:
 *   #define SEEDFORGE_IMPLEMENTATION
 *   #include "seedforge.h"
 *
 * License: MIT
 */
#ifndef SEEDFORGE_H
#define SEEDFORGE_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifndef SFG_API
#define SFG_API
#endif

#define SFG_MAX_OPS 24
#define SFG_HEADER_SIZE 24

enum {
    SFG_OP_NOP         = 0,
    SFG_OP_FBM         = 1,
    SFG_OP_RIDGED      = 2,
    SFG_OP_WORLEY_F1   = 3,
    SFG_OP_WORLEY_EDGE = 4,
    SFG_OP_GABOR       = 5,
    SFG_OP_WAVE        = 6,
    SFG_OP_BRICK       = 7,
    SFG_OP_WARP        = 8,
    SFG_OP_WARP_RESET  = 9,
    SFG_OP_REMAP       = 10,
    SFG_OP_BLEND       = 11,
    SFG_OP_THRESH      = 12,
    SFG_OP_MICRO       = 13
};

typedef struct {
    uint8_t op;
    uint8_t dst_src_mode;
    uint8_t p0, p1, p2, p3;
} sfg_op;

typedef struct {
    uint8_t num_ops;
    uint8_t height_reg;
    uint8_t invert_roughness;
    float   normal_strength;
    float   palette[4][3];  /* RGB in [0, 1] */
    float   stop1_pos;
    float   stop2_pos;
    float   rough_min;
    float   rough_max;
    sfg_op  ops[SFG_MAX_OPS];
} sfg_program;

typedef struct {
    float r, g, b;       /* Albedo [0, 1] */
    float height;        /* Height [0, 1] */
    float roughness;     /* Roughness [0, 1] */
    float nx, ny, nz;    /* Unit tangent-space normal */
} sfg_sample;

/* Parse binary .sfg bytecode buffer into sfg_program. Returns 1 on success, 0 if invalid. */
SFG_API int sfg_parse(const uint8_t *bytes, size_t len, sfg_program *out);

/* Serialize sfg_program back into compact binary .sfg bytes. Returns bytes written (0 on err). */
SFG_API size_t sfg_serialize(const sfg_program *prog, uint8_t *out_bytes, size_t max_len);

/* Evaluate albedo, height, and roughness at continuous toroidal coordinate (u, v). */
SFG_API void sfg_eval_point(const sfg_program *prog, float u, float v, sfg_sample *out);

/* Evaluate full PBR sample including finite-difference tangent-space normal at step eps. */
SFG_API void sfg_eval_pbr(const sfg_program *prog, float u, float v, float eps, sfg_sample *out);

/* Render an entire W x H tileable RGB8 albedo image (and optional RGB8 normal / U8 roughness). */
SFG_API void sfg_render_tile(const sfg_program *prog, int width, int height,
                             uint8_t *out_albedo_rgb,
                             uint8_t *out_normal_rgb,
                             uint8_t *out_roughness_u8);

#ifdef __cplusplus
}
#endif

#ifdef SEEDFORGE_IMPLEMENTATION

#include <math.h>

#ifndef SFG_PI
#define SFG_PI 3.14159265358979323846f
#endif

static inline float sfg_clamp(float x, float lo, float hi) {
    return x < lo ? lo : (x > hi ? hi : x);
}

static inline float sfg_fract(float x) {
    return x - floorf(x);
}

static inline float sfg_lerp(float a, float b, float t) {
    return a + (b - a) * t;
}

static inline float sfg_smoothstep(float e0, float e1, float x) {
    float t = sfg_clamp((x - e0) / (e1 - e0 + 1e-6f), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}

static inline int sfg_imod(int x, int m) {
    int r = x % m;
    return r < 0 ? r + m : r;
}

static inline uint32_t sfg_hash3(int x, int y, int seed) {
    uint32_t h = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u + (uint32_t)seed * 1442695041u;
    h = (h ^ (h >> 13)) * 1274126177u;
    return h ^ (h >> 16);
}

static inline float sfg_hash_f(int x, int y, int seed) {
    return (float)(sfg_hash3(x, y, seed) & 0x00ffffffu) * (1.0f / 16777216.0f);
}

/* Toroidal periodic value-gradient noise on [0,1)^2 with integer periods (px, py) */
static float sfg_periodic_noise(float u, float v, int px, int py, int seed) {
    if (px < 1) px = 1;
    if (py < 1) py = 1;
    float x = sfg_fract(u) * (float)px;
    float y = sfg_fract(v) * (float)py;
    int ix = (int)floorf(x);
    int iy = (int)floorf(y);
    float fx = x - (float)ix;
    float fy = y - (float)iy;
    float sx = fx * fx * fx * (fx * (fx * 6.0f - 15.0f) + 10.0f);
    float sy = fy * fy * fy * (fy * (fy * 6.0f - 15.0f) + 10.0f);

    int x0 = sfg_imod(ix, px), x1 = sfg_imod(ix + 1, px);
    int y0 = sfg_imod(iy, py), y1 = sfg_imod(iy + 1, py);

    float n00 = sfg_hash_f(x0, y0, seed);
    float n10 = sfg_hash_f(x1, y0, seed);
    float n01 = sfg_hash_f(x0, y1, seed);
    float n11 = sfg_hash_f(x1, y1, seed);
    return sfg_lerp(sfg_lerp(n00, n10, sx), sfg_lerp(n01, n11, sx), sy);
}

static float sfg_eval_fbm(float u, float v, int fx, int fy, int octs, int seed, float persist, int ridged) {
    float sum = 0.0f, amp = 1.0f, norm = 0.0f;
    int px = fx < 1 ? 1 : fx;
    int py = fy < 1 ? 1 : fy;
    for (int o = 0; o < octs; ++o) {
        float n = sfg_periodic_noise(u, v, px, py, seed + o * 31);
        if (ridged) {
            n = 1.0f - fabsf(2.0f * n - 1.0f);
            n = n * n;
        }
        sum += amp * n;
        norm += amp;
        amp *= persist;
        px *= 2;
        py *= 2;
    }
    return sum / (norm + 1e-6f);
}

static void sfg_eval_worley(float u, float v, int fx, int fy, float jitter, int seed,
                            float *out_f1, float *out_f2) {
    if (fx < 1) fx = 1;
    if (fy < 1) fy = 1;
    float x = sfg_fract(u) * (float)fx;
    float y = sfg_fract(v) * (float)fy;
    int ix = (int)floorf(x);
    int iy = (int)floorf(y);
    float f1 = 10.0f, f2 = 10.0f;
    for (int dy = -1; dy <= 1; ++dy) {
        for (int dx = -1; dx <= 1; ++dx) {
            int cx = sfg_imod(ix + dx, fx);
            int cy = sfg_imod(iy + dy, fy);
            float ox = 0.5f + (sfg_hash_f(cx, cy, seed) - 0.5f) * jitter;
            float oy = 0.5f + (sfg_hash_f(cx, cy, seed + 17) - 0.5f) * jitter;
            float rx = (float)(ix + dx) + ox - x;
            float ry = (float)(iy + dy) + oy - y;
            float d = sqrtf(rx * rx + ry * ry);
            if (d < f1) { f2 = f1; f1 = d; }
            else if (d < f2) { f2 = d; }
        }
    }
    *out_f1 = sfg_clamp(f1, 0.0f, 1.0f);
    *out_f2 = sfg_clamp(f2, 0.0f, 1.5f);
}

/* Periodic anisotropic oriented Gabor-like noise */
static float sfg_eval_gabor(float u, float v, int fx, int fy, float angle, float bw, int seed) {
    if (fx < 1) fx = 1;
    if (fy < 1) fy = 1;
    float x = sfg_fract(u) * (float)fx;
    float y = sfg_fract(v) * (float)fy;
    int ix = (int)floorf(x);
    int iy = (int)floorf(y);
    float ca = cosf(angle), sa = sinf(angle);
    float freq = (2.0f + 4.0f * bw) * SFG_PI;
    float acc = 0.0f, wsum = 0.0f;
    for (int dy = -1; dy <= 1; ++dy) {
        for (int dx = -1; dx <= 1; ++dx) {
            int cx = sfg_imod(ix + dx, fx);
            int cy = sfg_imod(iy + dy, fy);
            float ox = sfg_hash_f(cx, cy, seed);
            float oy = sfg_hash_f(cx, cy, seed + 23);
            float ph = sfg_hash_f(cx, cy, seed + 53) * 2.0f * SFG_PI;
            float rx = x - ((float)(ix + dx) + ox);
            float ry = y - ((float)(iy + dy) + oy);
            float env = expf(-3.2f * (rx * rx + ry * ry));
            float proj = rx * ca + ry * sa;
            acc += env * cosf(proj * freq + ph);
            wsum += env;
        }
    }
    return sfg_clamp(0.5f + 0.5f * (acc / (wsum + 0.15f)), 0.0f, 1.0f);
}

static float sfg_eval_brick(float u, float v, int fx, int fy, float mortar, float stagger) {
    if (fx < 1) fx = 1;
    if (fy < 1) fy = 1;
    float y = sfg_fract(v) * (float)fy;
    int row = sfg_imod((int)floorf(y), fy);
    float x = sfg_fract(u) * (float)fx + ((row & 1) ? stagger : 0.0f);
    float gx = sfg_fract(x);
    float gy = sfg_fract(y);
    float mx = mortar * 0.5f;
    float my = mortar * 0.5f * ((float)fy / (float)fx);
    float ex = sfg_smoothstep(0.0f, mx + 0.01f, gx) * sfg_smoothstep(0.0f, mx + 0.01f, 1.0f - gx);
    float ey = sfg_smoothstep(0.0f, my + 0.01f, gy) * sfg_smoothstep(0.0f, my + 0.01f, 1.0f - gy);
    float cell_var = 0.78f + 0.22f * sfg_hash_f(sfg_imod((int)floorf(x), fx), row, 91);
    return ex * ey * cell_var;
}

SFG_API int sfg_parse(const uint8_t *bytes, size_t len, sfg_program *out) {
    if (!bytes || !out || len < SFG_HEADER_SIZE) return 0;
    if (bytes[0] != 'S' || bytes[1] != 'F' || bytes[2] != 'G' || bytes[3] != '1') return 0;
    if (bytes[4] != 1) return 0;
    uint8_t nops = bytes[5];
    if (nops < 1 || nops > SFG_MAX_OPS) return 0;
    if (len < (size_t)(SFG_HEADER_SIZE + (int)nops * 6)) return 0;

    out->num_ops = nops;
    out->normal_strength = (float)bytes[6] * (4.0f / 255.0f);
    out->height_reg = bytes[7] & 3u;
    out->invert_roughness = (bytes[7] >> 2) & 1u;

    for (int s = 0; s < 4; ++s) {
        out->palette[s][0] = (float)bytes[8 + s * 3 + 0] * (1.0f / 255.0f);
        out->palette[s][1] = (float)bytes[8 + s * 3 + 1] * (1.0f / 255.0f);
        out->palette[s][2] = (float)bytes[8 + s * 3 + 2] * (1.0f / 255.0f);
    }
    out->stop1_pos = sfg_clamp((float)bytes[20] * (1.0f / 255.0f), 0.05f, 0.90f);
    out->stop2_pos = sfg_clamp((float)bytes[21] * (1.0f / 255.0f), out->stop1_pos + 0.04f, 0.96f);
    out->rough_min = (float)bytes[22] * (1.0f / 255.0f);
    out->rough_max = (float)bytes[23] * (1.0f / 255.0f);

    for (int i = 0; i < (int)nops; ++i) {
        const uint8_t *p = bytes + SFG_HEADER_SIZE + i * 6;
        out->ops[i].op = p[0];
        out->ops[i].dst_src_mode = p[1];
        out->ops[i].p0 = p[2];
        out->ops[i].p1 = p[3];
        out->ops[i].p2 = p[4];
        out->ops[i].p3 = p[5];
    }
    return 1;
}

SFG_API size_t sfg_serialize(const sfg_program *prog, uint8_t *out_bytes, size_t max_len) {
    if (!prog || !out_bytes || prog->num_ops < 1 || prog->num_ops > SFG_MAX_OPS) return 0;
    size_t need = (size_t)(SFG_HEADER_SIZE + (int)prog->num_ops * 6);
    if (max_len < need) return 0;

    out_bytes[0] = 'S'; out_bytes[1] = 'F'; out_bytes[2] = 'G'; out_bytes[3] = '1';
    out_bytes[4] = 1;
    out_bytes[5] = prog->num_ops;
    out_bytes[6] = (uint8_t)sfg_clamp(prog->normal_strength * (255.0f / 4.0f) + 0.5f, 0.0f, 255.0f);
    out_bytes[7] = (uint8_t)((prog->height_reg & 3u) | ((prog->invert_roughness & 1u) << 2));

    for (int s = 0; s < 4; ++s) {
        for (int c = 0; c < 3; ++c) {
            out_bytes[8 + s * 3 + c] = (uint8_t)sfg_clamp(prog->palette[s][c] * 255.0f + 0.5f, 0.0f, 255.0f);
        }
    }
    out_bytes[20] = (uint8_t)sfg_clamp(prog->stop1_pos * 255.0f + 0.5f, 1.0f, 240.0f);
    out_bytes[21] = (uint8_t)sfg_clamp(prog->stop2_pos * 255.0f + 0.5f, 2.0f, 250.0f);
    out_bytes[22] = (uint8_t)sfg_clamp(prog->rough_min * 255.0f + 0.5f, 0.0f, 255.0f);
    out_bytes[23] = (uint8_t)sfg_clamp(prog->rough_max * 255.0f + 0.5f, 0.0f, 255.0f);

    for (int i = 0; i < (int)prog->num_ops; ++i) {
        uint8_t *p = out_bytes + SFG_HEADER_SIZE + i * 6;
        p[0] = prog->ops[i].op;
        p[1] = prog->ops[i].dst_src_mode;
        p[2] = prog->ops[i].p0;
        p[3] = prog->ops[i].p1;
        p[4] = prog->ops[i].p2;
        p[5] = prog->ops[i].p3;
    }
    return need;
}

static inline void sfg_write_reg(float reg[4], int dst, int mode, float val) {
    if (mode == 0) reg[dst] = val;
    else if (mode == 1) reg[dst] = sfg_clamp(reg[dst] + val, 0.0f, 1.0f);
    else if (mode == 2) reg[dst] = sfg_clamp(reg[dst] * val, 0.0f, 1.0f);
    else reg[dst] = 0.5f * (reg[dst] + val);
}

static void sfg_run_vm(const sfg_program *prog, float u0, float v0, float reg[4]) {
    reg[0] = 0.0f; reg[1] = 0.0f; reg[2] = 0.0f; reg[3] = 0.0f;
    float u = sfg_fract(u0), v = sfg_fract(v0);

    for (int i = 0; i < (int)prog->num_ops; ++i) {
        sfg_op ins = prog->ops[i];
        int dst  = ins.dst_src_mode & 3;
        int src  = (ins.dst_src_mode >> 2) & 3;
        int mode = (ins.dst_src_mode >> 4) & 3;

        switch (ins.op) {
            case SFG_OP_FBM:
            case SFG_OP_RIDGED: {
                int fx = 1 + (ins.p0 & 31);
                int fy = 1 + (ins.p1 & 31);
                int octs = 1 + (ins.p2 & 3);
                int seed = (ins.p2 >> 2) + 1;
                float persist = 0.25f + 0.55f * ((float)ins.p3 * (1.0f / 255.0f));
                float val = sfg_eval_fbm(u, v, fx, fy, octs, seed, persist, ins.op == SFG_OP_RIDGED);
                sfg_write_reg(reg, dst, mode, val);
                break;
            }
            case SFG_OP_WORLEY_F1:
            case SFG_OP_WORLEY_EDGE: {
                int fx = 1 + (ins.p0 & 31);
                int fy = 1 + (ins.p1 & 31);
                float jitter = (float)ins.p2 * (1.0f / 255.0f);
                int seed = (int)ins.p3 + 1;
                float f1, f2;
                sfg_eval_worley(u, v, fx, fy, jitter, seed, &f1, &f2);
                float val = (ins.op == SFG_OP_WORLEY_F1) ? f1 : sfg_clamp((f2 - f1) * 1.4f, 0.0f, 1.0f);
                sfg_write_reg(reg, dst, mode, val);
                break;
            }
            case SFG_OP_GABOR: {
                int fx = 1 + (ins.p0 & 31);
                int fy = 1 + (ins.p1 & 31);
                float ang = (float)(ins.p2 & 15) * (SFG_PI / 16.0f);
                float bw  = (float)(ins.p2 >> 4) * (1.0f / 15.0f);
                int seed = (int)ins.p3 + 1;
                float val = sfg_eval_gabor(u, v, fx, fy, ang, bw, seed);
                sfg_write_reg(reg, dst, mode, val);
                break;
            }
            case SFG_OP_WAVE: {
                int kx = (int)(ins.p0 & 31) - 16;
                int ky = (int)(ins.p1 & 31) - 16;
                if (kx == 0 && ky == 0) kx = 2;
                float phase = (float)ins.p2 * (2.0f * SFG_PI / 255.0f);
                float sharp = 0.5f + 3.5f * ((float)ins.p3 * (1.0f / 255.0f));
                float s = 0.5f + 0.5f * sinf(2.0f * SFG_PI * ((float)kx * u + (float)ky * v) + phase);
                sfg_write_reg(reg, dst, mode, powf(s, sharp));
                break;
            }
            case SFG_OP_BRICK: {
                int fx = 1 + (ins.p0 & 31);
                int fy = 1 + (ins.p1 & 31);
                float mortar = 0.02f + 0.28f * ((float)ins.p2 * (1.0f / 255.0f));
                float stagger = (float)ins.p3 * (1.0f / 255.0f);
                float val = sfg_eval_brick(u, v, fx, fy, mortar, stagger);
                sfg_write_reg(reg, dst, mode, val);
                break;
            }
            case SFG_OP_WARP: {
                float ax = ((float)ins.p0 * (1.0f / 255.0f)) * 0.45f;
                float ay = ((float)ins.p1 * (1.0f / 255.0f)) * 0.45f;
                float r1 = reg[src] - 0.5f;
                float r2 = reg[(src + 1) & 3] - 0.5f;
                u = sfg_fract(u + ax * r1);
                v = sfg_fract(v + ay * r2);
                break;
            }
            case SFG_OP_WARP_RESET: {
                u = sfg_fract(u0);
                v = sfg_fract(v0);
                break;
            }
            case SFG_OP_REMAP: {
                float bias = 0.1f + 0.8f * ((float)ins.p0 * (1.0f / 255.0f));
                float gain = 0.2f + 3.0f * ((float)ins.p1 * (1.0f / 255.0f));
                float lo = (float)ins.p2 * (1.0f / 255.0f);
                float hi = (float)ins.p3 * (1.0f / 255.0f);
                float x = sfg_clamp((reg[dst] - bias) * gain + 0.5f, 0.0f, 1.0f);
                reg[dst] = sfg_lerp(lo, hi, x);
                break;
            }
            case SFG_OP_BLEND: {
                float w = (float)ins.p1 * (1.0f / 255.0f);
                float a = reg[dst], b = reg[src];
                float res = a;
                switch (ins.p0 & 7) {
                    case 0: res = sfg_lerp(a, b, w); break;
                    case 1: res = sfg_clamp(a + w * b, 0.0f, 1.0f); break;
                    case 2: res = sfg_lerp(a, a * b, w); break;
                    case 3: res = sfg_lerp(a, a < b ? a : b, w); break;
                    case 4: res = sfg_lerp(a, a > b ? a : b, w); break;
                    case 5: res = sfg_lerp(a, fabsf(a - b), w); break;
                    default: res = sfg_lerp(a, 1.0f - (1.0f - a) * (1.0f - b), w); break;
                }
                reg[dst] = sfg_clamp(res, 0.0f, 1.0f);
                break;
            }
            case SFG_OP_THRESH: {
                float e0 = (float)ins.p0 * (1.0f / 255.0f);
                float e1 = (float)ins.p1 * (1.0f / 255.0f);
                if (e1 <= e0 + 0.01f) e1 = e0 + 0.02f;
                float val = sfg_smoothstep(e0, e1, reg[dst]);
                if (ins.p2 & 1) val = 1.0f - val;
                if (ins.p3 & 1) val = 4.0f * val * (1.0f - val);
                reg[dst] = sfg_clamp(val, 0.0f, 1.0f);
                break;
            }
            case SFG_OP_MICRO: {
                int fx = 8 + (ins.p0 & 63);
                int fy = 8 + (ins.p1 & 63);
                int seed = (int)ins.p2 + 7;
                float amp = (float)ins.p3 * (0.4f / 255.0f);
                float n = sfg_periodic_noise(u, v, fx, fy, seed) - 0.5f;
                reg[dst] = sfg_clamp(reg[dst] + amp * n, 0.0f, 1.0f);
                break;
            }
            default:
                break;
        }
    }
}

static void sfg_palette_eval(const sfg_program *prog, float t, float rgb[3]) {
    t = sfg_clamp(t, 0.0f, 1.0f);
    float s1 = prog->stop1_pos, s2 = prog->stop2_pos;
    int i0, i1;
    float f;
    if (t < s1) {
        i0 = 0; i1 = 1; f = t / (s1 + 1e-6f);
    } else if (t < s2) {
        i0 = 1; i1 = 2; f = (t - s1) / (s2 - s1 + 1e-6f);
    } else {
        i0 = 2; i1 = 3; f = (t - s2) / (1.0f - s2 + 1e-6f);
    }
    for (int c = 0; c < 3; ++c) {
        rgb[c] = sfg_lerp(prog->palette[i0][c], prog->palette[i1][c], f);
    }
}

SFG_API void sfg_eval_point(const sfg_program *prog, float u, float v, sfg_sample *out) {
    float reg[4];
    sfg_run_vm(prog, u, v, reg);
    float rgb[3];
    sfg_palette_eval(prog, reg[0], rgb);
    float h = sfg_clamp(reg[prog->height_reg & 3], 0.0f, 1.0f);
    float rt = prog->invert_roughness ? (1.0f - h) : h;
    out->r = rgb[0];
    out->g = rgb[1];
    out->b = rgb[2];
    out->height = h;
    out->roughness = sfg_clamp(sfg_lerp(prog->rough_min, prog->rough_max, rt), 0.04f, 1.0f);
    out->nx = 0.0f; out->ny = 0.0f; out->nz = 1.0f;
}

SFG_API void sfg_eval_pbr(const sfg_program *prog, float u, float v, float eps, sfg_sample *out) {
    sfg_eval_point(prog, u, v, out);
    float rx[4], ry[4];
    sfg_run_vm(prog, u + eps, v, rx);
    sfg_run_vm(prog, u, v + eps, ry);
    int hr = prog->height_reg & 3;
    float dhdx = (rx[hr] - out->height) / (eps + 1e-6f);
    float dhdy = (ry[hr] - out->height) / (eps + 1e-6f);
    float nx = -dhdx * prog->normal_strength * 0.04f;
    float ny = -dhdy * prog->normal_strength * 0.04f;
    float nz = 1.0f;
    float inv = 1.0f / sqrtf(nx * nx + ny * ny + nz * nz);
    out->nx = nx * inv;
    out->ny = ny * inv;
    out->nz = nz * inv;
}

SFG_API void sfg_render_tile(const sfg_program *prog, int width, int height,
                             uint8_t *out_albedo_rgb,
                             uint8_t *out_normal_rgb,
                             uint8_t *out_roughness_u8) {
    float eps_u = 1.0f / (float)width;
    for (int y = 0; y < height; ++y) {
        float v = ((float)y + 0.5f) / (float)height;
        for (int x = 0; x < width; ++x) {
            float u = ((float)x + 0.5f) / (float)width;
            sfg_sample s;
            if (out_normal_rgb) sfg_eval_pbr(prog, u, v, eps_u, &s);
            else sfg_eval_point(prog, u, v, &s);
            size_t idx = (size_t)(y * width + x);
            if (out_albedo_rgb) {
                out_albedo_rgb[idx * 3 + 0] = (uint8_t)sfg_clamp(s.r * 255.0f + 0.5f, 0.0f, 255.0f);
                out_albedo_rgb[idx * 3 + 1] = (uint8_t)sfg_clamp(s.g * 255.0f + 0.5f, 0.0f, 255.0f);
                out_albedo_rgb[idx * 3 + 2] = (uint8_t)sfg_clamp(s.b * 255.0f + 0.5f, 0.0f, 255.0f);
            }
            if (out_normal_rgb) {
                out_normal_rgb[idx * 3 + 0] = (uint8_t)sfg_clamp((s.nx * 0.5f + 0.5f) * 255.0f + 0.5f, 0.0f, 255.0f);
                out_normal_rgb[idx * 3 + 1] = (uint8_t)sfg_clamp((s.ny * 0.5f + 0.5f) * 255.0f + 0.5f, 0.0f, 255.0f);
                out_normal_rgb[idx * 3 + 2] = (uint8_t)sfg_clamp((s.nz * 0.5f + 0.5f) * 255.0f + 0.5f, 0.0f, 255.0f);
            }
            if (out_roughness_u8) {
                out_roughness_u8[idx] = (uint8_t)sfg_clamp(s.roughness * 255.0f + 0.5f, 0.0f, 255.0f);
            }
        }
    }
}

#endif /* SEEDFORGE_IMPLEMENTATION */
#endif /* SEEDFORGE_H */

#define SEEDFORGE_IMPLEMENTATION
#include "../decoders/seedforge.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <time.h>

static uint8_t *read_file(const char *path, size_t *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0) { fclose(f); return NULL; }
    uint8_t *buf = (uint8_t *)malloc((size_t)sz);
    if (!buf) { fclose(f); return NULL; }
    if (fread(buf, 1, (size_t)sz, f) != (size_t)sz) { free(buf); fclose(f); return NULL; }
    fclose(f);
    *out_len = (size_t)sz;
    return buf;
}

static int test_preset(const char *name) {
    char path[256];
    snprintf(path, sizeof(path), "benchmarks/presets/%s.sfg", name);
    size_t len = 0;
    uint8_t *raw = read_file(path, &len);
    if (!raw) {
        fprintf(stderr, "FAIL: cannot open %s\n", path);
        return 0;
    }
    sfg_program prog;
    if (!sfg_parse(raw, len, &prog)) {
        fprintf(stderr, "FAIL: sfg_parse failed on %s\n", path);
        free(raw);
        return 0;
    }

    /* 1. Verify bit-exact roundtrip serialization */
    uint8_t rt[256];
    size_t rt_len = sfg_serialize(&prog, rt, sizeof(rt));
    if (rt_len != len || memcmp(raw, rt, len) != 0) {
        fprintf(stderr, "FAIL: serialize roundtrip mismatch on %s\n", name);
        free(raw);
        return 0;
    }

    /* 2. Verify strict toroidal periodicity across integer wraps! */
    for (int i = 0; i < 64; ++i) {
        float u = (float)i * 0.015625f + 0.003f;
        float v = (float)((i * 7) & 63) * 0.015625f + 0.007f;
        sfg_sample a, b, c;
        sfg_eval_pbr(&prog, u, v, 1.0f / 256.0f, &a);
        sfg_eval_pbr(&prog, u + 1.0f, v + 2.0f, 1.0f / 256.0f, &b);
        sfg_eval_pbr(&prog, u - 3.0f, v + 5.0f, 1.0f / 256.0f, &c);
        float alb_diff = fabsf(a.r - b.r) + fabsf(a.g - b.g) + fabsf(a.b - b.b) +
                         fabsf(a.r - c.r) + fabsf(a.height - c.height);
        float nrm_diff = fabsf(a.nx - b.nx) + fabsf(a.ny - b.ny);
        if (alb_diff > 1e-4f || nrm_diff > 2e-3f || !isfinite(a.r) || !isfinite(a.nx)) {
            fprintf(stderr, "FAIL: toroidal wrap seam on %s (alb=%.6f, nrm=%.6f)\n", name, alb_diff, nrm_diff);
            free(raw);
            return 0;
        }
        float nlen = sqrtf(a.nx * a.nx + a.ny * a.ny + a.nz * a.nz);
        if (fabsf(nlen - 1.0f) > 1e-3f) {
            fprintf(stderr, "FAIL: non-unit normal on %s (len=%.4f)\n", name, nlen);
            free(raw);
            return 0;
        }
    }
    free(raw);
    return 1;
}

int main(void) {
    printf("=== SeedForge C99 Decoder Test Suite ===\n");
    static const char *PRESETS[10] = {
        "granite_fbm", "warped_marble", "cracked_voronoi", "anisotropic_bark",
        "gabor_fabric", "pitted_rust", "staggered_brick", "cellular_pebbles",
        "rippled_sand", "cumulus_clouds"
    };
    for (int i = 0; i < 10; ++i) {
        if (!test_preset(PRESETS[i])) return 1;
    }
    printf("[PASS] All 10 .sfg presets parsed, roundtripped bit-exact, and passed toroidal wrap tests!\n");

    /* Benchmark 256x256 full PBR tile decode */
    size_t len = 0;
    uint8_t *raw = read_file("benchmarks/presets/warped_marble.sfg", &len);
    sfg_program prog;
    sfg_parse(raw, len, &prog);
    const int W = 256;
    uint8_t *alb = (uint8_t *)malloc((size_t)(W * W * 3));
    uint8_t *nrm = (uint8_t *)malloc((size_t)(W * W * 3));
    uint8_t *rgh = (uint8_t *)malloc((size_t)(W * W));
    if (!alb || !nrm || !rgh) {
        fprintf(stderr, "FAIL: out of memory allocating render buffers\n");
        free(alb); free(nrm); free(rgh); free(raw);
        return 1;
    }
    clock_t t0 = clock();
    sfg_render_tile(&prog, W, W, alb, nrm, rgh);
    double ms = 1000.0 * (double)(clock() - t0) / (double)CLOCKS_PER_SEC;
    printf("[BENCH] 256x256 full PBR (Albedo+Normal+Roughness) CPU decode: %.1f ms (sfg=%zu B)\n", ms, len);

    /* Print checksum sample for cross-checking against Wasm decoder */
    printf("[SAMPLE] warped_marble pixel(64,64) RGB=(%u,%u,%u) N=(%u,%u,%u) R=%u\n",
           alb[(64 * W + 64) * 3 + 0], alb[(64 * W + 64) * 3 + 1], alb[(64 * W + 64) * 3 + 2],
           nrm[(64 * W + 64) * 3 + 0], nrm[(64 * W + 64) * 3 + 1], nrm[(64 * W + 64) * 3 + 2],
           rgh[64 * W + 64]);

    free(alb); free(nrm); free(rgh); free(raw);
    printf("ALL SEEDFORGE C99 TESTS PASSED!\n");
    return 0;
}

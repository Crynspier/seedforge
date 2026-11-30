// SeedForge GLSL ES 3.00 / OpenGL 3.3+ Infinite-Resolution .sfg v1 Decoder
// Bit-exact periodic VM matching decoders/seedforge.h.
// Pass up to 24 instructions via uniform uvec4 u_sfg_ops[24] (packed as:
//   x = op, y = dst_src_mode, z = (p0 | (p1<<8)), w = (p2 | (p3<<8)))
// and palette via u_sfg_pal[4], u_sfg_meta = vec4(stop1, stop2, rough_min, rough_max),
// u_sfg_cfg = ivec4(num_ops, height_reg, invert_roughness, normal_strength_x100).

const float SFG_PI = 3.14159265359;

int sfg_imod(int x, int m) {
    int r = x % m;
    return r < 0 ? r + m : r;
}

uint sfg_hash3(int x, int y, int seed) {
    uint h = uint(x) * 374761393u + uint(y) * 668265263u + uint(seed) * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return h ^ (h >> 16u);
}

float sfg_hash_f(int x, int y, int seed) {
    return float(sfg_hash3(x, y, seed) & 0x00ffffffu) * (1.0 / 16777216.0);
}

float sfg_periodic_noise(vec2 uv, int px, int py, int seed) {
    px = max(px, 1); py = max(py, 1);
    vec2 p = fract(uv) * vec2(float(px), float(py));
    ivec2 ip = ivec2(floor(p));
    vec2 f = p - vec2(ip);
    vec2 s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    int x0 = sfg_imod(ip.x, px), x1 = sfg_imod(ip.x + 1, px);
    int y0 = sfg_imod(ip.y, py), y1 = sfg_imod(ip.y + 1, py);
    float n00 = sfg_hash_f(x0, y0, seed);
    float n10 = sfg_hash_f(x1, y0, seed);
    float n01 = sfg_hash_f(x0, y1, seed);
    float n11 = sfg_hash_f(x1, y1, seed);
    return mix(mix(n00, n10, s.x), mix(n01, n11, s.x), s.y);
}

float sfg_eval_fbm(vec2 uv, int fx, int fy, int octs, int seed, float persist, bool ridged) {
    float sum = 0.0, amp = 1.0, norm = 0.0;
    int px = max(fx, 1), py = max(fy, 1);
    for (int o = 0; o < 4; o++) {
        if (o >= octs) break;
        float n = sfg_periodic_noise(uv, px, py, seed + o * 31);
        if (ridged) { n = 1.0 - abs(2.0 * n - 1.0); n = n * n; }
        sum += amp * n; norm += amp; amp *= persist;
        px *= 2; py *= 2;
    }
    return sum / (norm + 1e-6);
}

vec2 sfg_eval_worley(vec2 uv, int fx, int fy, float jitter, int seed) {
    fx = max(fx, 1); fy = max(fy, 1);
    vec2 p = fract(uv) * vec2(float(fx), float(fy));
    ivec2 ip = ivec2(floor(p));
    float f1 = 10.0, f2 = 10.0;
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            int cx = sfg_imod(ip.x + dx, fx);
            int cy = sfg_imod(ip.y + dy, fy);
            vec2 o = vec2(0.5) + (vec2(sfg_hash_f(cx, cy, seed), sfg_hash_f(cx, cy, seed + 17)) - 0.5) * jitter;
            vec2 r = vec2(ip + ivec2(dx, dy)) + o - p;
            float d = length(r);
            if (d < f1) { f2 = f1; f1 = d; }
            else if (d < f2) { f2 = d; }
        }
    }
    return vec2(clamp(f1, 0.0, 1.0), clamp(f2, 0.0, 1.5));
}

float sfg_eval_gabor(vec2 uv, int fx, int fy, float angle, float bw, int seed) {
    fx = max(fx, 1); fy = max(fy, 1);
    vec2 p = fract(uv) * vec2(float(fx), float(fy));
    ivec2 ip = ivec2(floor(p));
    vec2 dir = vec2(cos(angle), sin(angle));
    float freq = (2.0 + 4.0 * bw) * SFG_PI;
    float acc = 0.0, wsum = 0.0;
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            int cx = sfg_imod(ip.x + dx, fx);
            int cy = sfg_imod(ip.y + dy, fy);
            vec2 o = vec2(sfg_hash_f(cx, cy, seed), sfg_hash_f(cx, cy, seed + 23));
            float ph = sfg_hash_f(cx, cy, seed + 53) * 2.0 * SFG_PI;
            vec2 r = p - (vec2(ip + ivec2(dx, dy)) + o);
            float env = exp(-3.2 * dot(r, r));
            acc += env * cos(dot(r, dir) * freq + ph);
            wsum += env;
        }
    }
    return clamp(0.5 + 0.5 * (acc / (wsum + 0.15)), 0.0, 1.0);
}

float sfg_eval_brick(vec2 uv, int fx, int fy, float mortar, float stagger) {
    fx = max(fx, 1); fy = max(fy, 1);
    float y = fract(uv.y) * float(fy);
    int row = sfg_imod(int(floor(y)), fy);
    float x = fract(uv.x) * float(fx) + (((row & 1) != 0) ? stagger : 0.0);
    float gx = fract(x), gy = fract(y);
    float mx = mortar * 0.5;
    float my = mortar * 0.5 * (float(fy) / float(fx));
    float ex = smoothstep(0.0, mx + 0.01, gx) * smoothstep(0.0, mx + 0.01, 1.0 - gx);
    float ey = smoothstep(0.0, my + 0.01, gy) * smoothstep(0.0, my + 0.01, 1.0 - gy);
    float cvar = 0.78 + 0.22 * sfg_hash_f(sfg_imod(int(floor(x)), fx), row, 91);
    return ex * ey * cvar;
}

float sfg_get_reg(vec4 r, int idx) {
    if (idx == 0) return r.x;
    if (idx == 1) return r.y;
    if (idx == 2) return r.z;
    return r.w;
}

vec4 sfg_set_reg(vec4 r, int dst, int mode, float val) {
    float cur = sfg_get_reg(r, dst);
    float nv = val;
    if (mode == 1) nv = clamp(cur + val, 0.0, 1.0);
    else if (mode == 2) nv = clamp(cur * val, 0.0, 1.0);
    else if (mode == 3) nv = 0.5 * (cur + val);
    if (dst == 0) r.x = nv;
    else if (dst == 1) r.y = nv;
    else if (dst == 2) r.z = nv;
    else r.w = nv;
    return r;
}

vec4 sfg_run_vm(vec2 uv0, int num_ops, uvec4 ops[24]) {
    vec4 reg = vec4(0.0);
    vec2 uv = fract(uv0);
    for (int i = 0; i < 24; i++) {
        if (i >= num_ops) break;
        int op = int(ops[i].x);
        int dsm = int(ops[i].y);
        int p0 = int(ops[i].z & 255u);
        int p1 = int((ops[i].z >> 8u) & 255u);
        int p2 = int(ops[i].w & 255u);
        int p3 = int((ops[i].w >> 8u) & 255u);
        int dst = dsm & 3;
        int src = (dsm >> 2) & 3;
        int mode = (dsm >> 4) & 3;

        if (op == 1 || op == 2) {
            float persist = 0.25 + 0.55 * (float(p3) / 255.0);
            float v = sfg_eval_fbm(uv, 1 + (p0 & 31), 1 + (p1 & 31), 1 + (p2 & 3), (p2 >> 2) + 1, persist, op == 2);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 3 || op == 4) {
            vec2 f12 = sfg_eval_worley(uv, 1 + (p0 & 31), 1 + (p1 & 31), float(p2) / 255.0, p3 + 1);
            float v = (op == 3) ? f12.x : clamp((f12.y - f12.x) * 1.4, 0.0, 1.0);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 5) {
            float v = sfg_eval_gabor(uv, 1 + (p0 & 31), 1 + (p1 & 31), float(p2 & 15) * (SFG_PI / 16.0), float(p2 >> 4) / 15.0, p3 + 1);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 6) {
            int kx = (p0 & 31) - 16, ky = (p1 & 31) - 16;
            if (kx == 0 && ky == 0) kx = 2;
            float s = 0.5 + 0.5 * sin(2.0 * SFG_PI * (float(kx) * uv.x + float(ky) * uv.y) + float(p2) * (2.0 * SFG_PI / 255.0));
            reg = sfg_set_reg(reg, dst, mode, pow(s, 0.5 + 3.5 * float(p3) / 255.0));
        } else if (op == 7) {
            float v = sfg_eval_brick(uv, 1 + (p0 & 31), 1 + (p1 & 31), 0.02 + 0.28 * float(p2) / 255.0, float(p3) / 255.0);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 8) {
            vec2 amp = vec2(float(p0), float(p1)) * (0.45 / 255.0);
            uv = fract(uv + amp * (vec2(sfg_get_reg(reg, src), sfg_get_reg(reg, (src + 1) & 3)) - 0.5));
        } else if (op == 9) {
            uv = fract(uv0);
        } else if (op == 10) {
            float bias = 0.1 + 0.8 * float(p0) / 255.0;
            float gain = 0.2 + 3.0 * float(p1) / 255.0;
            float x = clamp((sfg_get_reg(reg, dst) - bias) * gain + 0.5, 0.0, 1.0);
            reg = sfg_set_reg(reg, dst, 0, mix(float(p2) / 255.0, float(p3) / 255.0, x));
        } else if (op == 11) {
            float w = float(p1) / 255.0;
            float a = sfg_get_reg(reg, dst), b = sfg_get_reg(reg, src);
            int bop = p0 & 7;
            float res = mix(a, b, w);
            if (bop == 1) res = clamp(a + w * b, 0.0, 1.0);
            else if (bop == 2) res = mix(a, a * b, w);
            else if (bop == 3) res = mix(a, min(a, b), w);
            else if (bop == 4) res = mix(a, max(a, b), w);
            else if (bop == 5) res = mix(a, abs(a - b), w);
            else if (bop >= 6) res = mix(a, 1.0 - (1.0 - a) * (1.0 - b), w);
            reg = sfg_set_reg(reg, dst, 0, clamp(res, 0.0, 1.0));
        } else if (op == 12) {
            float e0 = float(p0) / 255.0, e1 = max(e0 + 0.02, float(p1) / 255.0);
            float v = smoothstep(e0, e1, sfg_get_reg(reg, dst));
            if ((p2 & 1) != 0) v = 1.0 - v;
            if ((p3 & 1) != 0) v = 4.0 * v * (1.0 - v);
            reg = sfg_set_reg(reg, dst, 0, clamp(v, 0.0, 1.0));
        } else if (op == 13) {
            float n = sfg_periodic_noise(uv, 8 + (p0 & 63), 8 + (p1 & 63), p2 + 7) - 0.5;
            reg = sfg_set_reg(reg, dst, 0, clamp(sfg_get_reg(reg, dst) + (float(p3) * 0.4 / 255.0) * n, 0.0, 1.0));
        }
    }
    return reg;
}

vec3 sfg_palette(float t, vec3 pal[4], float s1, float s2) {
    t = clamp(t, 0.0, 1.0);
    if (t < s1) return mix(pal[0], pal[1], t / (s1 + 1e-6));
    if (t < s2) return mix(pal[1], pal[2], (t - s1) / (s2 - s1 + 1e-6));
    return mix(pal[2], pal[3], (t - s2) / (1.0 - s2 + 1e-6));
}

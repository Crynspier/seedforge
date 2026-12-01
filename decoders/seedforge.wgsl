// SeedForge WGSL (WebGPU) Infinite-Resolution .sfg v1 Decoder
// Bit-exact periodic VM matching decoders/seedforge.h.

const SFG_PI: f32 = 3.14159265359;

struct SfgUniforms {
    pal0: vec4<f32>,
    pal1: vec4<f32>,
    pal2: vec4<f32>,
    pal3: vec4<f32>,
    meta: vec4<f32>, // stop1, stop2, rough_min, rough_max
    cfg: vec4<i32>,  // num_ops, height_reg, invert_rough, normal_strength_x100
    ops: array<vec4<u32>, 24>,
};

fn sfg_imod(x: i32, m: i32) -> i32 {
    let r = x % m;
    return select(r, r + m, r < 0);
}

fn sfg_hash3(x: i32, y: i32, seed: i32) -> u32 {
    var h = u32(x) * 374761393u + u32(y) * 668265263u + u32(seed) * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return h ^ (h >> 16u);
}

fn sfg_hash_f(x: i32, y: i32, seed: i32) -> f32 {
    return f32(sfg_hash3(x, y, seed) & 0x00ffffffu) * (1.0 / 16777216.0);
}

fn sfg_periodic_noise(uv: vec2<f32>, px_in: i32, py_in: i32, seed: i32) -> f32 {
    let px = max(px_in, 1);
    let py = max(py_in, 1);
    let p = fract(uv) * vec2<f32>(f32(px), f32(py));
    let ip = vec2<i32>(floor(p));
    let f = p - vec2<f32>(ip);
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let x0 = sfg_imod(ip.x, px); let x1 = sfg_imod(ip.x + 1, px);
    let y0 = sfg_imod(ip.y, py); let y1 = sfg_imod(ip.y + 1, py);
    let n00 = sfg_hash_f(x0, y0, seed);
    let n10 = sfg_hash_f(x1, y0, seed);
    let n01 = sfg_hash_f(x0, y1, seed);
    let n11 = sfg_hash_f(x1, y1, seed);
    return mix(mix(n00, n10, s.x), mix(n01, n11, s.x), s.y);
}

fn sfg_eval_fbm(uv: vec2<f32>, fx: i32, fy: i32, octs: i32, seed: i32, persist: f32, ridged: bool) -> f32 {
    var sum = 0.0; var amp = 1.0; var norm = 0.0;
    var px = max(fx, 1); var py = max(fy, 1);
    for (var o = 0; o < 4; o++) {
        if (o >= octs) { break; }
        var n = sfg_periodic_noise(uv, px, py, seed + o * 31);
        if (ridged) { n = 1.0 - abs(2.0 * n - 1.0); n = n * n; }
        sum += amp * n; norm += amp; amp *= persist;
        px *= 2; py *= 2;
    }
    return sum / (norm + 1e-6);
}

fn sfg_eval_worley(uv: vec2<f32>, fx_in: i32, fy_in: i32, jitter: f32, seed: i32) -> vec2<f32> {
    let fx = max(fx_in, 1); let fy = max(fy_in, 1);
    let p = fract(uv) * vec2<f32>(f32(fx), f32(fy));
    let ip = vec2<i32>(floor(p));
    var f1 = 10.0; var f2 = 10.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let cx = sfg_imod(ip.x + dx, fx);
            let cy = sfg_imod(ip.y + dy, fy);
            let o = vec2<f32>(0.5) + (vec2<f32>(sfg_hash_f(cx, cy, seed), sfg_hash_f(cx, cy, seed + 17)) - 0.5) * jitter;
            let r = vec2<f32>(ip + vec2<i32>(dx, dy)) + o - p;
            let d = length(r);
            if (d < f1) { f2 = f1; f1 = d; }
            else if (d < f2) { f2 = d; }
        }
    }
    return vec2<f32>(clamp(f1, 0.0, 1.0), clamp(f2, 0.0, 1.5));
}

fn sfg_eval_gabor(uv: vec2<f32>, fx_in: i32, fy_in: i32, angle: f32, bw: f32, seed: i32) -> f32 {
    let fx = max(fx_in, 1); let fy = max(fy_in, 1);
    let p = fract(uv) * vec2<f32>(f32(fx), f32(fy));
    let ip = vec2<i32>(floor(p));
    let dir = vec2<f32>(cos(angle), sin(angle));
    let freq = (2.0 + 4.0 * bw) * SFG_PI;
    var acc = 0.0; var wsum = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let cx = sfg_imod(ip.x + dx, fx);
            let cy = sfg_imod(ip.y + dy, fy);
            let o = vec2<f32>(sfg_hash_f(cx, cy, seed), sfg_hash_f(cx, cy, seed + 23));
            let ph = sfg_hash_f(cx, cy, seed + 53) * 2.0 * SFG_PI;
            let r = p - (vec2<f32>(ip + vec2<i32>(dx, dy)) + o);
            let env = exp(-3.2 * dot(r, r));
            acc += env * cos(dot(r, dir) * freq + ph);
            wsum += env;
        }
    }
    return clamp(0.5 + 0.5 * (acc / (wsum + 0.15)), 0.0, 1.0);
}

fn sfg_eval_brick(uv: vec2<f32>, fx_in: i32, fy_in: i32, mortar: f32, stagger: f32) -> f32 {
    let fx = max(fx_in, 1); let fy = max(fy_in, 1);
    let y = fract(uv.y) * f32(fy);
    let row = sfg_imod(i32(floor(y)), fy);
    let x = fract(uv.x) * f32(fx) + select(0.0, stagger, (row & 1) != 0);
    let gx = fract(x); let gy = fract(y);
    let mx = mortar * 0.5;
    let my = mortar * 0.5 * (f32(fy) / f32(fx));
    let ex = smoothstep(0.0, mx + 0.01, gx) * smoothstep(0.0, mx + 0.01, 1.0 - gx);
    let ey = smoothstep(0.0, my + 0.01, gy) * smoothstep(0.0, my + 0.01, 1.0 - gy);
    let cvar = 0.78 + 0.22 * sfg_hash_f(sfg_imod(i32(floor(x)), fx), row, 91);
    return ex * ey * cvar;
}

fn sfg_get_reg(r: vec4<f32>, idx: i32) -> f32 {
    if (idx == 0) { return r.x; }
    if (idx == 1) { return r.y; }
    if (idx == 2) { return r.z; }
    return r.w;
}

fn sfg_set_reg(r: vec4<f32>, dst: i32, mode: i32, val: f32) -> vec4<f32> {
    let cur = sfg_get_reg(r, dst);
    var nv = val;
    if (mode == 1) { nv = clamp(cur + val, 0.0, 1.0); }
    else if (mode == 2) { nv = clamp(cur * val, 0.0, 1.0); }
    else if (mode == 3) { nv = 0.5 * (cur + val); }
    var out = r;
    if (dst == 0) { out.x = nv; }
    else if (dst == 1) { out.y = nv; }
    else if (dst == 2) { out.z = nv; }
    else { out.w = nv; }
    return out;
}

fn sfg_run_vm(uv0: vec2<f32>, u: SfgUniforms) -> vec4<f32> {
    var reg = vec4<f32>(0.0);
    var uv = fract(uv0);
    for (var i = 0; i < 24; i++) {
        if (i >= u.cfg.x) { break; }
        let ins = u.ops[i];
        let op = i32(ins.x);
        let dsm = i32(ins.y);
        let p0 = i32(ins.z & 255u);
        let p1 = i32((ins.z >> 8u) & 255u);
        let p2 = i32(ins.w & 255u);
        let p3 = i32((ins.w >> 8u) & 255u);
        let dst = dsm & 3;
        let src = (dsm >> 2) & 3;
        let mode = (dsm >> 4) & 3;

        if (op == 1 || op == 2) {
            let persist = 0.25 + 0.55 * (f32(p3) / 255.0);
            let v = sfg_eval_fbm(uv, 1 + (p0 & 31), 1 + (p1 & 31), 1 + (p2 & 3), (p2 >> 2) + 1, persist, op == 2);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 3 || op == 4) {
            let f12 = sfg_eval_worley(uv, 1 + (p0 & 31), 1 + (p1 & 31), f32(p2) / 255.0, p3 + 1);
            let v = select(clamp((f12.y - f12.x) * 1.4, 0.0, 1.0), f12.x, op == 3);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 5) {
            let v = sfg_eval_gabor(uv, 1 + (p0 & 31), 1 + (p1 & 31), f32(p2 & 15) * (SFG_PI / 16.0), f32(p2 >> 4) / 15.0, p3 + 1);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 6) {
            var kx = (p0 & 31) - 16; let ky = (p1 & 31) - 16;
            if (kx == 0 && ky == 0) { kx = 2; }
            let s = 0.5 + 0.5 * sin(2.0 * SFG_PI * (f32(kx) * uv.x + f32(ky) * uv.y) + f32(p2) * (2.0 * SFG_PI / 255.0));
            reg = sfg_set_reg(reg, dst, mode, pow(s, 0.5 + 3.5 * f32(p3) / 255.0));
        } else if (op == 7) {
            let v = sfg_eval_brick(uv, 1 + (p0 & 31), 1 + (p1 & 31), 0.02 + 0.28 * f32(p2) / 255.0, f32(p3) / 255.0);
            reg = sfg_set_reg(reg, dst, mode, v);
        } else if (op == 8) {
            let amp = vec2<f32>(f32(p0), f32(p1)) * (0.45 / 255.0);
            uv = fract(uv + amp * (vec2<f32>(sfg_get_reg(reg, src), sfg_get_reg(reg, (src + 1) & 3)) - 0.5));
        } else if (op == 9) {
            uv = fract(uv0);
        } else if (op == 10) {
            let bias = 0.1 + 0.8 * f32(p0) / 255.0;
            let gain = 0.2 + 3.0 * f32(p1) / 255.0;
            let x = clamp((sfg_get_reg(reg, dst) - bias) * gain + 0.5, 0.0, 1.0);
            reg = sfg_set_reg(reg, dst, 0, mix(f32(p2) / 255.0, f32(p3) / 255.0, x));
        } else if (op == 11) {
            let w = f32(p1) / 255.0;
            let a = sfg_get_reg(reg, dst); let b = sfg_get_reg(reg, src);
            let bop = p0 & 7;
            var res = mix(a, b, w);
            if (bop == 1) { res = clamp(a + w * b, 0.0, 1.0); }
            else if (bop == 2) { res = mix(a, a * b, w); }
            else if (bop == 3) { res = mix(a, min(a, b), w); }
            else if (bop == 4) { res = mix(a, max(a, b), w); }
            else if (bop == 5) { res = mix(a, abs(a - b), w); }
            else if (bop >= 6) { res = mix(a, 1.0 - (1.0 - a) * (1.0 - b), w); }
            reg = sfg_set_reg(reg, dst, 0, clamp(res, 0.0, 1.0));
        } else if (op == 12) {
            let e0 = f32(p0) / 255.0; let e1 = max(e0 + 0.02, f32(p1) / 255.0);
            var v = smoothstep(e0, e1, sfg_get_reg(reg, dst));
            if ((p2 & 1) != 0) { v = 1.0 - v; }
            if ((p3 & 1) != 0) { v = 4.0 * v * (1.0 - v); }
            reg = sfg_set_reg(reg, dst, 0, clamp(v, 0.0, 1.0));
        } else if (op == 13) {
            let n = sfg_periodic_noise(uv, 8 + (p0 & 63), 8 + (p1 & 63), p2 + 7) - 0.5;
            reg = sfg_set_reg(reg, dst, 0, clamp(sfg_get_reg(reg, dst) + (f32(p3) * 0.4 / 255.0) * n, 0.0, 1.0));
        }
    }
    return reg;
}

fn sfg_palette(t_in: f32, u: SfgUniforms) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let s1 = u.meta.x;
    let s2 = u.meta.y;
    if (t < s1) {
        return mix(u.pal0.rgb, u.pal1.rgb, t / (s1 + 1e-6));
    }
    if (t < s2) {
        return mix(u.pal1.rgb, u.pal2.rgb, (t - s1) / (s2 - s1 + 1e-6));
    }
    return mix(u.pal2.rgb, u.pal3.rgb, (t - s2) / (1.0 - s2 + 1e-6));
}

struct SfgPbrSample {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    roughness: f32,
    height: f32,
};

fn sfg_eval_pbr(uv: vec2<f32>, eps: f32, u: SfgUniforms) -> SfgPbrSample {
    let reg = sfg_run_vm(uv, u);
    let albedo = sfg_palette(reg.x, u);
    let h = clamp(sfg_get_reg(reg, u.cfg.y), 0.0, 1.0);
    let rt = select(h, 1.0 - h, u.cfg.z != 0);
    let roughness = clamp(mix(u.meta.z, u.meta.w, rt), 0.04, 1.0);
    let hx = sfg_get_reg(sfg_run_vm(uv + vec2<f32>(eps, 0.0), u), u.cfg.y);
    let hy = sfg_get_reg(sfg_run_vm(uv + vec2<f32>(0.0, eps), u), u.cfg.y);
    let nstr = f32(u.cfg.w) * 0.0004;
    let normal = normalize(vec3<f32>(-((hx - h) / eps) * nstr, -((hy - h) / eps) * nstr, 1.0));
    return SfgPbrSample(albedo, normal, roughness, h);
}

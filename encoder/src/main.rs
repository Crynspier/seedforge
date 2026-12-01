use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

const PI: f32 = std::f32::consts::PI;
const EVAL_N: usize = 48; // Fast 48x48 perceptual evaluation grid for evolutionary fitting

#[derive(Clone, Copy, Debug)]
struct Op {
    op: u8,
    dsm: u8,
    p0: u8,
    p1: u8,
    p2: u8,
    p3: u8,
}

#[derive(Clone, Debug)]
struct Program {
    normal_strength: u8,
    flags: u8,
    palette: [[u8; 3]; 4],
    ramp_meta: [u8; 4], // stop1, stop2, rough_min, rough_max
    ops: Vec<Op>,
}

impl Program {
    fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(24 + self.ops.len() * 6);
        out.extend_from_slice(b"SFG1");
        out.push(1);
        out.push(self.ops.len() as u8);
        out.push(self.normal_strength);
        out.push(self.flags);
        for slot in &self.palette {
            out.extend_from_slice(slot);
        }
        out.extend_from_slice(&self.ramp_meta);
        for op in &self.ops {
            out.extend_from_slice(&[op.op, op.dsm, op.p0, op.p1, op.p2, op.p3]);
        }
        out
    }

    fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() < 24 || &b[0..4] != b"SFG1" || b[4] != 1 {
            return Err("Invalid .sfg header".into());
        }
        let nops = b[5] as usize;
        if !(1..=24).contains(&nops) || b.len() < 24 + nops * 6 {
            return Err("Invalid .sfg opcode count or truncated file".into());
        }
        let mut palette = [[0u8; 3]; 4];
        for (s, slot) in palette.iter_mut().enumerate() {
            *slot = [b[8 + s * 3], b[9 + s * 3], b[10 + s * 3]];
        }
        let ramp_meta = [b[20], b[21], b[22], b[23]];
        let mut ops = Vec::with_capacity(nops);
        for i in 0..nops {
            let p = &b[24 + i * 6..24 + (i + 1) * 6];
            ops.push(Op { op: p[0], dsm: p[1], p0: p[2], p1: p[3], p2: p[4], p3: p[5] });
        }
        Ok(Self { normal_strength: b[6], flags: b[7], palette, ramp_meta, ops })
    }
}

// ---- Exact VM Evaluator (matches decoders/seedforge.h bit-for-bit) ----
#[inline]
fn imod(x: i32, m: i32) -> i32 {
    let r = x % m;
    if r < 0 { r + m } else { r }
}
#[inline]
fn hash_f(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393)
        .wrapping_add((y as u32).wrapping_mul(668265263))
        .wrapping_add((seed as u32).wrapping_mul(1442695041));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0x00ff_ffff) as f32 * (1.0 / 16777216.0)
}
#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0 + 1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn periodic_noise(u: f32, v: f32, px: i32, py: i32, seed: i32) -> f32 {
    let px = px.max(1);
    let py = py.max(1);
    let x = u.rem_euclid(1.0) * px as f32;
    let y = v.rem_euclid(1.0) * py as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let sx = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let sy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let x0 = imod(ix, px); let x1 = imod(ix + 1, px);
    let y0 = imod(iy, py); let y1 = imod(iy + 1, py);
    let a = hash_f(x0, y0, seed) + (hash_f(x1, y0, seed) - hash_f(x0, y0, seed)) * sx;
    let b = hash_f(x0, y1, seed) + (hash_f(x1, y1, seed) - hash_f(x0, y1, seed)) * sx;
    a + (b - a) * sy
}
struct FbmSpec {
    fx: i32,
    fy: i32,
    octs: i32,
    seed: i32,
    persist: f32,
    ridged: bool,
}

fn eval_fbm(u: f32, v: f32, spec: FbmSpec) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0f32, 1.0f32, 0.0f32);
    let (mut px, mut py) = (spec.fx.max(1), spec.fy.max(1));
    for o in 0..spec.octs {
        let mut n = periodic_noise(u, v, px, py, spec.seed + o * 31);
        if spec.ridged {
            n = 1.0 - (2.0 * n - 1.0).abs();
            n *= n;
        }
        sum += amp * n;
        norm += amp;
        amp *= spec.persist;
        px *= 2;
        py *= 2;
    }
    sum / (norm + 1e-6)
}
fn eval_worley(u: f32, v: f32, fx: i32, fy: i32, jitter: f32, seed: i32) -> (f32, f32) {
    let (fx, fy) = (fx.max(1), fy.max(1));
    let x = u.rem_euclid(1.0) * fx as f32;
    let y = v.rem_euclid(1.0) * fy as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let (mut f1, mut f2) = (10.0f32, 10.0f32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = imod(ix + dx, fx);
            let cy = imod(iy + dy, fy);
            let ox = 0.5 + (hash_f(cx, cy, seed) - 0.5) * jitter;
            let oy = 0.5 + (hash_f(cx, cy, seed + 17) - 0.5) * jitter;
            let rx = (ix + dx) as f32 + ox - x;
            let ry = (iy + dy) as f32 + oy - y;
            let d = (rx * rx + ry * ry).sqrt();
            if d < f1 { f2 = f1; f1 = d; } else if d < f2 { f2 = d; }
        }
    }
    (f1.clamp(0.0, 1.0), f2.clamp(0.0, 1.5))
}
fn eval_gabor(u: f32, v: f32, fx: i32, fy: i32, angle: f32, bw: f32, seed: i32) -> f32 {
    let (fx, fy) = (fx.max(1), fy.max(1));
    let x = u.rem_euclid(1.0) * fx as f32;
    let y = v.rem_euclid(1.0) * fy as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let (sa, ca) = angle.sin_cos();
    let freq = (2.0 + 4.0 * bw) * PI;
    let (mut acc, mut wsum) = (0.0f32, 0.0f32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = imod(ix + dx, fx);
            let cy = imod(iy + dy, fy);
            let ox = hash_f(cx, cy, seed);
            let oy = hash_f(cx, cy, seed + 23);
            let ph = hash_f(cx, cy, seed + 53) * 2.0 * PI;
            let rx = x - ((ix + dx) as f32 + ox);
            let ry = y - ((iy + dy) as f32 + oy);
            let env = (-3.2 * (rx * rx + ry * ry)).exp();
            acc += env * ((rx * ca + ry * sa) * freq + ph).cos();
            wsum += env;
        }
    }
    (0.5 + 0.5 * (acc / (wsum + 0.15))).clamp(0.0, 1.0)
}
fn eval_brick(u: f32, v: f32, fx: i32, fy: i32, mortar: f32, stagger: f32) -> f32 {
    let (fx, fy) = (fx.max(1), fy.max(1));
    let y = v.rem_euclid(1.0) * fy as f32;
    let row = imod(y.floor() as i32, fy);
    let x = u.rem_euclid(1.0) * fx as f32 + if (row & 1) != 0 { stagger } else { 0.0 };
    let (gx, gy) = (x.rem_euclid(1.0), y.rem_euclid(1.0));
    let mx = mortar * 0.5;
    let my = mortar * 0.5 * (fy as f32 / fx as f32);
    let ex = smoothstep(0.0, mx + 0.01, gx) * smoothstep(0.0, mx + 0.01, 1.0 - gx);
    let ey = smoothstep(0.0, my + 0.01, gy) * smoothstep(0.0, my + 0.01, 1.0 - gy);
    ex * ey * (0.78 + 0.22 * hash_f(imod(x.floor() as i32, fx), row, 91))
}

fn run_vm(prog: &Program, u0: f32, v0: f32) -> [f32; 4] {
    let mut reg = [0.0f32; 4];
    let (mut u, mut v) = (u0.rem_euclid(1.0), v0.rem_euclid(1.0));
    for ins in &prog.ops {
        let dst = (ins.dsm & 3) as usize;
        let src = ((ins.dsm >> 2) & 3) as usize;
        let mode = (ins.dsm >> 4) & 3;
        let write = |r: &mut [f32; 4], val: f32| match mode {
            0 => r[dst] = val,
            1 => r[dst] = (r[dst] + val).clamp(0.0, 1.0),
            2 => r[dst] = (r[dst] * val).clamp(0.0, 1.0),
            _ => r[dst] = 0.5 * (r[dst] + val),
        };
        match ins.op {
            1 | 2 => {
                let persist = 0.25 + 0.55 * (ins.p3 as f32 / 255.0);
                let val = eval_fbm(
                    u,
                    v,
                    FbmSpec {
                        fx: 1 + (ins.p0 & 31) as i32,
                        fy: 1 + (ins.p1 & 31) as i32,
                        octs: 1 + (ins.p2 & 3) as i32,
                        seed: (ins.p2 >> 2) as i32 + 1,
                        persist,
                        ridged: ins.op == 2,
                    },
                );
                write(&mut reg, val);
            }
            3 | 4 => {
                let (f1, f2) = eval_worley(u, v, 1 + (ins.p0 & 31) as i32, 1 + (ins.p1 & 31) as i32,
                                           ins.p2 as f32 / 255.0, ins.p3 as i32 + 1);
                let val = if ins.op == 3 { f1 } else { ((f2 - f1) * 1.4).clamp(0.0, 1.0) };
                write(&mut reg, val);
            }
            5 => {
                let val = eval_gabor(u, v, 1 + (ins.p0 & 31) as i32, 1 + (ins.p1 & 31) as i32,
                                     (ins.p2 & 15) as f32 * (PI / 16.0), (ins.p2 >> 4) as f32 / 15.0, ins.p3 as i32 + 1);
                write(&mut reg, val);
            }
            6 => {
                let mut kx = (ins.p0 & 31) as i32 - 16;
                let ky = (ins.p1 & 31) as i32 - 16;
                if kx == 0 && ky == 0 { kx = 2; }
                let s = 0.5 + 0.5 * (2.0 * PI * (kx as f32 * u + ky as f32 * v) + ins.p2 as f32 * (2.0 * PI / 255.0)).sin();
                write(&mut reg, s.powf(0.5 + 3.5 * ins.p3 as f32 / 255.0));
            }
            7 => {
                let val = eval_brick(u, v, 1 + (ins.p0 & 31) as i32, 1 + (ins.p1 & 31) as i32,
                                     0.02 + 0.28 * ins.p2 as f32 / 255.0, ins.p3 as f32 / 255.0);
                write(&mut reg, val);
            }
            8 => {
                let ax = (ins.p0 as f32 / 255.0) * 0.45;
                let ay = (ins.p1 as f32 / 255.0) * 0.45;
                u = (u + ax * (reg[src] - 0.5)).rem_euclid(1.0);
                v = (v + ay * (reg[(src + 1) & 3] - 0.5)).rem_euclid(1.0);
            }
            9 => { u = u0.rem_euclid(1.0); v = v0.rem_euclid(1.0); }
            10 => {
                let bias = 0.1 + 0.8 * (ins.p0 as f32 / 255.0);
                let gain = 0.2 + 3.0 * (ins.p1 as f32 / 255.0);
                let x = ((reg[dst] - bias) * gain + 0.5).clamp(0.0, 1.0);
                let lo = ins.p2 as f32 / 255.0;
                let hi = ins.p3 as f32 / 255.0;
                reg[dst] = lo + (hi - lo) * x;
            }
            11 => {
                let w = ins.p1 as f32 / 255.0;
                let (a, b) = (reg[dst], reg[src]);
                let res = match ins.p0 & 7 {
                    0 => a + (b - a) * w,
                    1 => (a + w * b).clamp(0.0, 1.0),
                    2 => a + (a * b - a) * w,
                    3 => a + (a.min(b) - a) * w,
                    4 => a + (a.max(b) - a) * w,
                    5 => a + ((a - b).abs() - a) * w,
                    _ => a + ((1.0 - (1.0 - a) * (1.0 - b)) - a) * w,
                };
                reg[dst] = res.clamp(0.0, 1.0);
            }
            12 => {
                let e0 = ins.p0 as f32 / 255.0;
                let e1 = (ins.p1 as f32 / 255.0).max(e0 + 0.02);
                let mut val = smoothstep(e0, e1, reg[dst]);
                if (ins.p2 & 1) != 0 { val = 1.0 - val; }
                if (ins.p3 & 1) != 0 { val = 4.0 * val * (1.0 - val); }
                reg[dst] = val.clamp(0.0, 1.0);
            }
            13 => {
                let n = periodic_noise(u, v, 8 + (ins.p0 & 63) as i32, 8 + (ins.p1 & 63) as i32, ins.p2 as i32 + 7) - 0.5;
                reg[dst] = (reg[dst] + (ins.p3 as f32 * 0.4 / 255.0) * n).clamp(0.0, 1.0);
            }
            _ => {}
        }
    }
    reg
}

fn eval_palette(prog: &Program, t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let s1 = (prog.ramp_meta[0] as f32 / 255.0).clamp(0.05, 0.90);
    let s2 = (prog.ramp_meta[1] as f32 / 255.0).clamp(s1 + 0.04, 0.96);
    let (i0, i1, f) = if t < s1 { (0, 1, t / (s1 + 1e-6)) }
                      else if t < s2 { (1, 2, (t - s1) / (s2 - s1 + 1e-6)) }
                      else { (2, 3, (t - s2) / (1.0 - s2 + 1e-6)) };
    let mut rgb = [0.0f32; 3];
    for (c, out_c) in rgb.iter_mut().enumerate() {
        let a = prog.palette[i0][c] as f32 / 255.0;
        let b = prog.palette[i1][c] as f32 / 255.0;
        *out_c = a + (b - a) * f;
    }
    rgb
}

// ---- PPM P6 Image I/O (zero external dependencies) ----
struct ImageRgb { w: usize, h: usize, data: Vec<u8> }

fn read_ppm(path: &str) -> Result<ImageRgb, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed reading {}: {}", path, e))?;
    let mut i = 0usize;
    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len() {
            if bytes[*idx] == b'#' {
                while *idx < bytes.len() && bytes[*idx] != b'\n' { *idx += 1; }
            } else if bytes[*idx].is_ascii_whitespace() {
                *idx += 1;
            } else { break; }
        }
    };
    let next_tok = |idx: &mut usize| -> Result<String, String> {
        skip_ws(idx);
        let start = *idx;
        while *idx < bytes.len() && !bytes[*idx].is_ascii_whitespace() { *idx += 1; }
        String::from_utf8(bytes[start..*idx].to_vec()).map_err(|_| "Bad PPM header".into())
    };
    let magic = next_tok(&mut i)?;
    if magic != "P6" { return Err(format!("Expected P6 PPM, got {}", magic)); }
    let w: usize = next_tok(&mut i)?.parse().map_err(|_| "Bad width")?;
    let h: usize = next_tok(&mut i)?.parse().map_err(|_| "Bad height")?;
    let _maxv: usize = next_tok(&mut i)?.parse().map_err(|_| "Bad maxval")?;
    if w == 0 || h == 0 {
        return Err("PPM dimensions must be non-zero".into());
    }
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| "PPM dimensions overflow".to_string())?;
    if i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    if bytes.len() < i + expected { return Err("Truncated PPM data".into()); }
    Ok(ImageRgb { w, h, data: bytes[i..i + expected].to_vec() })
}

fn write_ppm(path: &str, w: usize, h: usize, rgb: &[u8]) -> Result<(), String> {
    let mut f = fs::File::create(path).map_err(|e| format!("Create {} failed: {}", path, e))?;
    write!(f, "P6\n{} {}\n255\n", w, h).map_err(|e| e.to_string())?;
    f.write_all(rgb).map_err(|e| e.to_string())
}

// ---- Multi-Scale Perceptual Texture Descriptor (28 features) ----
// Captures tone quantiles, radial & angular spectral bands, Sobel gradient
// statistics, anisotropy, and multi-scale variance/skewness/kurtosis.
fn compute_descriptor(luma: &[f32], n: usize) -> [f32; 28] {
    let mut feat = [0.0f32; 28];
    let len = (n * n) as f32;

    // 1. Luminance quantiles (8 features: 5%, 15%, 30%, 50%, 70%, 85%, 95%, std)
    let mut sorted = luma.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let qs = [0.05, 0.15, 0.30, 0.50, 0.70, 0.85, 0.95];
    for (k, &q) in qs.iter().enumerate() {
        feat[k] = sorted[((q * (len - 1.0)) as usize).min(sorted.len() - 1)];
    }
    let mean: f32 = luma.iter().sum::<f32>() / len;
    let mut m2 = 0.0f32; let mut m3 = 0.0f32; let mut m4 = 0.0f32;
    for &v in luma {
        let d = v - mean;
        let d2 = d * d;
        m2 += d2; m3 += d2 * d; m4 += d2 * d2;
    }
    let var = m2 / len;
    let std = var.sqrt().max(1e-4);
    feat[7] = std * 3.0;
    feat[8] = ((m3 / len) / (std * std * std)).clamp(-3.0, 3.0) * 0.3;
    feat[9] = (((m4 / len) / (var * var + 1e-6)) - 3.0).clamp(-3.0, 6.0) * 0.15;

    // 2. Periodic Sobel gradients & anisotropy (6 features)
    let mut gx_sum = 0.0f32; let mut gy_sum = 0.0f32;
    let mut gmag = Vec::with_capacity(n * n);
    let mut lap_e = 0.0f32;
    for y in 0..n {
        let ym = (y + n - 1) % n; let yp = (y + 1) % n;
        for x in 0..n {
            let xm = (x + n - 1) % n; let xp = (x + 1) % n;
            let c = luma[y * n + x];
            let gx = luma[y * n + xp] - luma[y * n + xm];
            let gy = luma[yp * n + x] - luma[ym * n + x];
            let lap = 4.0 * c - luma[y * n + xm] - luma[y * n + xp] - luma[ym * n + x] - luma[yp * n + x];
            gx_sum += gx.abs();
            gy_sum += gy.abs();
            lap_e += lap * lap;
            gmag.push((gx * gx + gy * gy).sqrt());
        }
    }
    gmag.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    feat[10] = (gx_sum / len) * 4.0;
    feat[11] = (gy_sum / len) * 4.0;
    feat[12] = gmag[(0.50 * len) as usize] * 4.0;
    feat[13] = gmag[(0.90 * len) as usize] * 2.5;
    feat[14] = (lap_e / len).sqrt() * 3.0;
    feat[15] = (gx_sum - gy_sum) / (gx_sum + gy_sum + 1e-4);

    // 3. Multi-scale box-filter pyramid variances (4 features: 2x, 4x, 8x, 16x)
    let mut cur = luma.to_vec();
    let mut cn = n;
    for lvl in 0..4 {
        let nn = cn / 2;
        if nn < 2 { break; }
        let mut next = vec![0.0f32; nn * nn];
        for y in 0..nn {
            for x in 0..nn {
                next[y * nn + x] = 0.25 * (
                    cur[(2*y)*cn + 2*x] + cur[(2*y)*cn + 2*x+1] +
                    cur[(2*y+1)*cn + 2*x] + cur[(2*y+1)*cn + 2*x+1]
                );
            }
        }
        let nm: f32 = next.iter().sum::<f32>() / (nn * nn) as f32;
        let nv: f32 = next.iter().map(|&v| (v - nm)*(v - nm)).sum::<f32>() / (nn * nn) as f32;
        feat[16 + lvl] = nv.sqrt() * 3.5;
        cur = next;
        cn = nn;
    }

    // 4. Autocorrelation lags across horizontal, vertical, diagonal, and medium scales (8 features)
    let lags: [(usize, usize); 8] = [(1,0),(0,1),(2,0),(0,2),(4,0),(0,4),(3,3),(3, n-3)];
    let inv_var = 1.0 / (var + 1e-4);
    for (k, &(dx, dy)) in lags.iter().enumerate() {
        let mut acc = 0.0f32;
        for y in 0..n {
            let y2 = (y + dy) % n;
            for x in 0..n {
                let x2 = (x + dx) % n;
                acc += (luma[y * n + x] - mean) * (luma[y2 * n + x2] - mean);
            }
        }
        feat[20 + k] = (acc / len) * inv_var;
    }
    feat
}

fn descriptor_loss(a: &[f32; 28], b: &[f32; 28]) -> f32 {
    let mut s = 0.0f32;
    for i in 0..28 {
        let w = if i < 7 {
            1.4
        } else if (10..16).contains(&i) {
            1.6
        } else if i >= 20 {
            1.3
        } else {
            1.1
        };
        let d = a[i] - b[i];
        s += w * d * d;
    }
    s
}

fn extract_palette(img: &ImageRgb) -> [[u8; 3]; 4] {
    let mut pix: Vec<(f32, [u8; 3])> = Vec::with_capacity(img.w * img.h);
    for i in 0..(img.w * img.h) {
        let r = img.data[i * 3];
        let g = img.data[i * 3 + 1];
        let b = img.data[i * 3 + 2];
        let l = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        pix.push((l, [r, g, b]));
    }
    pix.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let n = pix.len();
    let bands = [(0.02, 0.12), (0.28, 0.42), (0.58, 0.72), (0.88, 0.98)];
    let mut pal = [[0u8; 3]; 4];
    for (s, &(lo, hi)) in bands.iter().enumerate() {
        let i0 = ((lo * n as f32) as usize).min(n - 1);
        let i1 = ((hi * n as f32) as usize).max(i0 + 1).min(n);
        let mut acc = [0.0f64; 3];
        for p in &pix[i0..i1] {
            acc[0] += p.1[0] as f64;
            acc[1] += p.1[1] as f64;
            acc[2] += p.1[2] as f64;
        }
        let cnt = (i1 - i0) as f64;
        pal[s] = [(acc[0] / cnt) as u8, (acc[1] / cnt) as u8, (acc[2] / cnt) as u8];
    }
    pal
}

fn downsample_luma(img: &ImageRgb, n: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; n * n];
    for y in 0..n {
        let sy = (y * img.h) / n;
        for x in 0..n {
            let sx = (x * img.w) / n;
            let idx = (sy * img.w + sx) * 3;
            let r = img.data[idx] as f32 / 255.0;
            let g = img.data[idx + 1] as f32 / 255.0;
            let b = img.data[idx + 2] as f32 / 255.0;
            out[y * n + x] = 0.299 * r + 0.587 * g + 0.114 * b;
        }
    }
    out
}

fn eval_program_luma(prog: &Program, n: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; n * n];
    let inv = 1.0 / n as f32;
    for y in 0..n {
        let v = (y as f32 + 0.5) * inv;
        for x in 0..n {
            let u = (x as f32 + 0.5) * inv;
            let reg = run_vm(prog, u, v);
            let rgb = eval_palette(prog, reg[0]);
            out[y * n + x] = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
        }
    }
    out
}

// ---- 10 Canonical Procedural Material Skeletons ----
fn dsm(dst: u8, src: u8, mode: u8) -> u8 { (dst & 3) | ((src & 3) << 2) | ((mode & 3) << 4) }

fn canonical_skeletons(pal: [[u8; 3]; 4]) -> Vec<(&'static str, Program)> {
    vec![
        ("granite_fbm", Program {
            normal_strength: 110, flags: 0, palette: pal, ramp_meta: [85, 175, 130, 235],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 3, p1: 3, p2: (2<<2)|2, p3: 140 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 5, p1: 5, p2: (7<<2)|2, p3: 135 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 48, p1: 48, p2: 0, p3: 0 },
                Op { op: 1,  dsm: dsm(0,0,0), p0: 4, p1: 4, p2: (11<<2)|3, p3: 155 },
                Op { op: 2,  dsm: dsm(1,0,0), p0: 6, p1: 6, p2: (15<<2)|2, p3: 120 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 0, p1: 75, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 28, p1: 28, p2: 9, p3: 70 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 128, p1: 115, p2: 12, p3: 245 },
            ],
        }),
        ("warped_marble", Program {
            normal_strength: 55, flags: 0, palette: pal, ramp_meta: [65, 165, 35, 120],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 2, p1: 2, p2: (3<<2)|3, p3: 155 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 3, p1: 3, p2: (9<<2)|3, p3: 145 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 145, p1: 120, p2: 0, p3: 0 },
                Op { op: 6,  dsm: dsm(0,0,0), p0: 19, p1: 18, p2: 30, p3: 28 },
                Op { op: 2,  dsm: dsm(1,0,0), p0: 4, p1: 4, p2: (5<<2)|3, p3: 150 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 2, p1: 130, p2: 0, p3: 0 },
                Op { op: 12, dsm: dsm(0,0,0), p0: 18, p1: 175, p2: 0, p3: 0 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 115, p1: 115, p2: 20, p3: 248 },
            ],
        }),
        ("cracked_voronoi", Program {
            normal_strength: 185, flags: 4, palette: pal, ramp_meta: [55, 165, 140, 245],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 4, p1: 4, p2: (4<<2)|2, p3: 120 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 4, p1: 4, p2: (8<<2)|2, p3: 120 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 42, p1: 42, p2: 0, p3: 0 },
                Op { op: 4,  dsm: dsm(0,0,0), p0: 5, p1: 5, p2: 220, p3: 14 },
                Op { op: 12, dsm: dsm(0,0,0), p0: 18, p1: 90, p2: 0, p3: 0 },
                Op { op: 1,  dsm: dsm(1,0,0), p0: 8, p1: 8, p2: (12<<2)|2, p3: 140 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 2, p1: 85, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 24, p1: 24, p2: 5, p3: 60 },
            ],
        }),
        ("anisotropic_bark", Program {
            normal_strength: 155, flags: 0, palette: pal, ramp_meta: [75, 170, 160, 245],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 2, p1: 6, p2: (1<<2)|3, p3: 145 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 3, p1: 1, p2: (6<<2)|2, p3: 125 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 75, p1: 25, p2: 0, p3: 0 },
                Op { op: 2,  dsm: dsm(0,0,0), p0: 9, p1: 2, p2: (13<<2)|3, p3: 155 },
                Op { op: 6,  dsm: dsm(1,0,0), p0: 22, p1: 16, p2: 10, p3: 65 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 0, p1: 90, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 36, p1: 12, p2: 11, p3: 65 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 126, p1: 125, p2: 10, p3: 242 },
            ],
        }),
        ("gabor_fabric", Program {
            normal_strength: 85, flags: 0, palette: pal, ramp_meta: [85, 175, 175, 245],
            ops: vec![
                Op { op: 5,  dsm: dsm(0,0,0), p0: 12, p1: 12, p2: 6 << 4, p3: 4 },
                Op { op: 5,  dsm: dsm(1,0,0), p0: 12, p1: 12, p2: (6<<4)|8, p3: 19 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 0, p1: 128, p2: 0, p3: 0 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 3, p1: 3, p2: (5<<2)|2, p3: 110 },
                Op { op: 11, dsm: dsm(0,2,0), p0: 0, p1: 55, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 32, p1: 32, p2: 3, p3: 45 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 128, p1: 110, p2: 15, p3: 240 },
                Op { op: 9,  dsm: 0, p0: 0, p1: 0, p2: 0, p3: 0 },
            ],
        }),
        ("pitted_rust", Program {
            normal_strength: 140, flags: 4, palette: pal, ramp_meta: [70, 165, 110, 245],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 3, p1: 3, p2: (2<<2)|3, p3: 165 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 5, p1: 5, p2: (10<<2)|2, p3: 150 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 65, p1: 65, p2: 0, p3: 0 },
                Op { op: 3,  dsm: dsm(0,0,0), p0: 7, p1: 7, p2: 235, p3: 21 },
                Op { op: 1,  dsm: dsm(1,0,0), p0: 6, p1: 6, p2: (17<<2)|3, p3: 170 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 0, p1: 140, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 40, p1: 40, p2: 29, p3: 115 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 132, p1: 130, p2: 8, p3: 248 },
            ],
        }),
        ("staggered_brick", Program {
            normal_strength: 175, flags: 4, palette: pal, ramp_meta: [55, 155, 150, 240],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 5, p1: 5, p2: (3<<2)|2, p3: 110 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 5, p1: 5, p2: (7<<2)|2, p3: 110 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 14, p1: 14, p2: 0, p3: 0 },
                Op { op: 7,  dsm: dsm(0,0,0), p0: 3, p1: 7, p2: 60, p3: 128 },
                Op { op: 1,  dsm: dsm(1,0,0), p0: 9, p1: 9, p2: (14<<2)|2, p3: 145 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 2, p1: 90, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 28, p1: 28, p2: 19, p3: 75 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 120, p1: 115, p2: 10, p3: 245 },
            ],
        }),
        ("cellular_pebbles", Program {
            normal_strength: 165, flags: 0, palette: pal, ramp_meta: [65, 165, 90, 210],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 4, p1: 4, p2: (6<<2)|2, p3: 110 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 4, p1: 4, p2: (9<<2)|2, p3: 110 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 28, p1: 28, p2: 0, p3: 0 },
                Op { op: 3,  dsm: dsm(0,0,0), p0: 7, p1: 7, p2: 230, p3: 33 },
                Op { op: 12, dsm: dsm(0,0,0), p0: 5, p1: 190, p2: 1, p3: 0 },
                Op { op: 4,  dsm: dsm(1,0,0), p0: 7, p1: 7, p2: 230, p3: 33 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 2, p1: 140, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 30, p1: 30, p2: 12, p3: 45 },
            ],
        }),
        ("rippled_sand", Program {
            normal_strength: 120, flags: 0, palette: pal, ramp_meta: [85, 175, 150, 235],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 2, p1: 3, p2: (2<<2)|2, p3: 125 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 3, p1: 2, p2: (5<<2)|2, p3: 125 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 68, p1: 52, p2: 0, p3: 0 },
                Op { op: 6,  dsm: dsm(0,0,0), p0: 16, p1: 24, p2: 0, p3: 40 },
                Op { op: 5,  dsm: dsm(1,0,0), p0: 4, p1: 10, p2: (4<<4)|8, p3: 11 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 0, p1: 90, p2: 0, p3: 0 },
                Op { op: 13, dsm: dsm(0,0,0), p0: 48, p1: 48, p2: 15, p3: 55 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 128, p1: 105, p2: 20, p3: 240 },
            ],
        }),
        ("cumulus_clouds", Program {
            normal_strength: 30, flags: 0, palette: pal, ramp_meta: [90, 180, 210, 250],
            ops: vec![
                Op { op: 1,  dsm: dsm(1,0,0), p0: 2, p1: 2, p2: (1<<2)|3, p3: 140 },
                Op { op: 1,  dsm: dsm(2,0,0), p0: 2, p1: 2, p2: (4<<2)|3, p3: 140 },
                Op { op: 8,  dsm: dsm(0,1,0), p0: 80, p1: 80, p2: 0, p3: 0 },
                Op { op: 1,  dsm: dsm(0,0,0), p0: 2, p1: 2, p2: (8<<2)|3, p3: 155 },
                Op { op: 1,  dsm: dsm(1,0,0), p0: 4, p1: 4, p2: (12<<2)|3, p3: 145 },
                Op { op: 11, dsm: dsm(0,1,0), p0: 6, p1: 110, p2: 0, p3: 0 },
                Op { op: 12, dsm: dsm(0,0,0), p0: 65, p1: 220, p2: 0, p3: 0 },
                Op { op: 10, dsm: dsm(0,0,0), p0: 128, p1: 100, p2: 10, p3: 250 },
            ],
        }),
    ]
}

// Deterministic xorshift64 PRNG
struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next_u64() % ((hi - lo + 1) as u64)) as i32
    }
}

fn mutate_program(base: &Program, rng: &mut Rng, sigma: f32) -> Program {
    let mut p = base.clone();
    let step = (sigma * 55.0).max(2.0) as i32;
    let n_muts = rng.range(1, 4);
    for _ in 0..n_muts {
        if rng.range(0, 8) == 0 {
            // Mutate palette stop positions slightly
            let idx = rng.range(0, 1) as usize;
            let delta = rng.range(-step, step);
            p.ramp_meta[idx] = (p.ramp_meta[idx] as i32 + delta).clamp(15, 240) as u8;
            if p.ramp_meta[1] <= p.ramp_meta[0] + 12 {
                p.ramp_meta[1] = (p.ramp_meta[0] as i32 + 16).min(248) as u8;
            }
            continue;
        }
        let oi = rng.range(0, (p.ops.len() - 1) as i32) as usize;
        let op = &mut p.ops[oi];
        if op.op == 9 { continue; }
        let param = rng.range(0, 3);
        let target = match param { 0 => &mut op.p0, 1 => &mut op.p1, 2 => &mut op.p2, _ => &mut op.p3 };
        let delta = if (op.op <= 5 || op.op == 7) && param <= 1 {
            // Frequency parameter: smaller integer delta in [0..24]
            rng.range(-3, 3)
        } else {
            rng.range(-step, step)
        };
        let max_v = if (op.op <= 5 || op.op == 7) && param <= 1 { 24 } else { 255 };
        *target = (*target as i32 + delta).clamp(0, max_v) as u8;
    }
    p
}

fn encode_image(img: &ImageRgb, iters: usize) -> (Program, &'static str, f32) {
    let pal = extract_palette(img);
    let target_luma = downsample_luma(img, EVAL_N);
    let target_desc = compute_descriptor(&target_luma, EVAL_N);

    // Stage 1: Screen all 10 canonical skeletons
    let skeletons = canonical_skeletons(pal);
    let mut ranked: Vec<(f32, &'static str, Program)> = Vec::new();
    for (name, prog) in skeletons {
        let cand_luma = eval_program_luma(&prog, EVAL_N);
        let loss = descriptor_loss(&target_desc, &compute_descriptor(&cand_luma, EVAL_N));
        ranked.push((loss, name, prog));
    }
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // Stage 2: Adaptive (1 + 4) Evolution Strategy on top 2 skeletons
    let mut best_loss = ranked[0].0;
    let mut best_name = ranked[0].1;
    let mut best_prog = ranked[0].2.clone();
    let mut rng = Rng(0x5eed_f046_e123_4567);

    let per_skel = (iters / 2).max(20);
    for (init_loss, cur_name, init_prog) in ranked.iter().take(2) {
        let mut cur_loss = *init_loss;
        let mut cur_prog = init_prog.clone();
        let mut sigma = 1.0f32;
        for _gen in 0..per_skel {
            let mut improved = false;
            for _child in 0..4 {
                let cand = mutate_program(&cur_prog, &mut rng, sigma);
                let luma = eval_program_luma(&cand, EVAL_N);
                let loss = descriptor_loss(&target_desc, &compute_descriptor(&luma, EVAL_N));
                if loss < cur_loss {
                    cur_loss = loss;
                    cur_prog = cand;
                    improved = true;
                }
            }
            if improved { sigma = (sigma * 1.12).min(1.4); }
            else { sigma = (sigma * 0.94).max(0.08); }
        }
        if cur_loss < best_loss {
            best_loss = cur_loss;
            best_name = cur_name;
            best_prog = cur_prog;
        }
    }
    (best_prog, best_name, best_loss)
}

fn base64_encode(data: &[u8]) -> String {
    const TBL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        if i + 1 < data.len() { out.push(TBL[((n >> 6) & 63) as usize] as char); }
        if i + 2 < data.len() { out.push(TBL[(n & 63) as usize] as char); }
        i += 3;
    }
    out
}

fn op_name(op: u8) -> &'static str {
    match op {
        1 => "FBM", 2 => "RIDGED", 3 => "WORLEY_F1", 4 => "WORLEY_EDGE",
        5 => "GABOR", 6 => "WAVE", 7 => "BRICK", 8 => "WARP",
        9 => "WARP_RESET", 10 => "REMAP", 11 => "BLEND", 12 => "THRESH", 13 => "MICRO",
        _ => "NOP",
    }
}

fn cmd_encode(args: &[String]) -> Result<(), String> {
    if args.len() < 5 || args[3] != "-o" {
        return Err("Usage: seedforge encode <in.ppm> -o <out.sfg> [--iters N]".into());
    }
    let in_path = &args[2];
    let out_path = &args[4];
    let mut iters = 120usize;
    for i in 5..args.len() {
        if args[i] == "--iters" && i + 1 < args.len() {
            iters = args[i + 1]
                .parse()
                .map_err(|_| format!("Invalid --iters value: {}", args[i + 1]))?;
        }
    }
    let t0 = Instant::now();
    let img = read_ppm(in_path)?;
    let (prog, skel, loss) = encode_image(&img, iters);
    let bytes = prog.to_bytes();
    fs::write(out_path, &bytes).map_err(|e| format!("Failed writing {}: {}", out_path, e))?;
    let raw_bytes = img.w * img.h * 3;
    println!(
        "Encoded {} ({}x{}, {} B raw) -> {} ({} B, {:.0}x ratio)",
        in_path,
        img.w,
        img.h,
        raw_bytes,
        out_path,
        bytes.len(),
        raw_bytes as f64 / bytes.len() as f64
    );
    println!(
        "  Best skeleton: {} | Perceptual loss: {:.4} | Time: {:.2} s",
        skel,
        loss,
        t0.elapsed().as_secs_f64()
    );
    println!("  URL hash     : #sfg={}", base64_encode(&bytes));
    Ok(())
}

fn render_decoded_maps(prog: &Program, size: usize, want_normal: bool) -> (Vec<u8>, Vec<u8>) {
    let mut albedo = vec![0u8; size * size * 3];
    let mut normal = if want_normal { vec![0u8; size * size * 3] } else { Vec::new() };
    let eps = 1.0 / size as f32;
    let hreg = (prog.flags & 3) as usize;
    let nstr = prog.normal_strength as f32 * (4.0 / 255.0);
    for y in 0..size {
        let v = (y as f32 + 0.5) * eps;
        for x in 0..size {
            let u = (x as f32 + 0.5) * eps;
            let reg = run_vm(prog, u, v);
            let rgb = eval_palette(prog, reg[0]);
            let idx = (y * size + x) * 3;
            albedo[idx] = (rgb[0] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            albedo[idx + 1] = (rgb[1] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            albedo[idx + 2] = (rgb[2] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            if want_normal {
                let hx = run_vm(prog, u + eps, v)[hreg];
                let hy = run_vm(prog, u, v + eps)[hreg];
                let nx = -((hx - reg[hreg]) / eps) * nstr * 0.04;
                let ny = -((hy - reg[hreg]) / eps) * nstr * 0.04;
                let inv = 1.0 / (nx * nx + ny * ny + 1.0).sqrt();
                normal[idx] = ((nx * inv * 0.5 + 0.5) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                normal[idx + 1] = ((ny * inv * 0.5 + 0.5) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                normal[idx + 2] = ((inv * 0.5 + 0.5) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    (albedo, normal)
}

fn cmd_decode(args: &[String]) -> Result<(), String> {
    if args.len() < 5 || args[3] != "-o" {
        return Err("Usage: seedforge decode <in.sfg> -o <out.ppm> [--size 512] [--normal n.ppm]".into());
    }
    let bytes = fs::read(&args[2]).map_err(|e| format!("Failed reading {}: {}", args[2], e))?;
    let prog = Program::from_bytes(&bytes)?;
    let mut size = 512usize;
    let mut norm_path: Option<String> = None;
    for i in 5..args.len() {
        if args[i] == "--size" && i + 1 < args.len() {
            size = args[i + 1]
                .parse()
                .map_err(|_| format!("Invalid --size value: {}", args[i + 1]))?;
        }
        if args[i] == "--normal" && i + 1 < args.len() {
            norm_path = Some(args[i + 1].clone());
        }
    }
    if size == 0 || size > 8192 {
        return Err(format!("--size must be in 1..=8192, got {}", size));
    }
    let (albedo, normal) = render_decoded_maps(&prog, size, norm_path.is_some());
    write_ppm(&args[4], size, size, &albedo)?;
    if let Some(np) = norm_path {
        write_ppm(&np, size, size, &normal)?;
    }
    println!(
        "Decoded {} ({} B) -> {} ({}x{})",
        args[2],
        bytes.len(),
        args[4],
        size,
        size
    );
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<(), String> {
    if args.len() < 3 {
        return Err("Usage: seedforge inspect <input.sfg>".into());
    }
    let bytes = fs::read(&args[2]).map_err(|e| format!("Failed reading {}: {}", args[2], e))?;
    let prog = Program::from_bytes(&bytes)?;
    println!(
        "SeedForge v1 Program: {} ({} bytes, {} ops)",
        args[2],
        bytes.len(),
        prog.ops.len()
    );
    println!("URL Hash: #sfg={}", base64_encode(&bytes));
    print!("Hex     :");
    for (i, b) in bytes.iter().enumerate() {
        if i % 16 == 0 {
            print!("\n  {:04x}: ", i);
        }
        print!("{:02x} ", b);
    }
    println!("\nInstructions:");
    for (i, op) in prog.ops.iter().enumerate() {
        println!(
            "  {:02}: {:12} dst=R{} src=R{} mode={} params=[{}, {}, {}, {}]",
            i,
            op_name(op.op),
            op.dsm & 3,
            (op.dsm >> 2) & 3,
            (op.dsm >> 4) & 3,
            op.p0,
            op.p1,
            op.p2,
            op.p3
        );
    }
    Ok(())
}

fn cmd_presets(args: &[String]) -> Result<(), String> {
    if args.len() < 3 {
        return Err("Usage: seedforge presets <out_dir>".into());
    }
    let dir = Path::new(&args[2]);
    fs::create_dir_all(dir).map_err(|e| format!("Failed creating {}: {}", dir.display(), e))?;
    let palettes: [(&str, [[u8; 3]; 4]); 10] = [
        ("granite_fbm", [[42, 44, 48], [95, 98, 104], [152, 155, 158], [215, 212, 206]]),
        ("warped_marble", [[62, 66, 74], [138, 142, 148], [212, 210, 206], [246, 244, 240]]),
        ("cracked_voronoi", [[24, 20, 18], [78, 64, 52], [132, 108, 86], [176, 148, 118]]),
        ("anisotropic_bark", [[34, 22, 14], [74, 48, 30], [116, 78, 50], [158, 116, 80]]),
        ("gabor_fabric", [[38, 52, 72], [64, 86, 118], [108, 134, 168], [168, 188, 214]]),
        ("pitted_rust", [[48, 24, 18], [118, 46, 22], [178, 86, 34], [216, 138, 62]]),
        ("staggered_brick", [[56, 52, 48], [132, 58, 42], [168, 76, 52], [196, 104, 74]]),
        ("cellular_pebbles", [[36, 38, 40], [86, 92, 98], [144, 148, 146], [198, 194, 184]]),
        ("rippled_sand", [[132, 104, 70], [176, 144, 100], [212, 182, 134], [238, 216, 174]]),
        ("cumulus_clouds", [[48, 96, 158], [112, 158, 208], [198, 216, 236], [248, 250, 255]]),
    ];
    for (idx, (name, pal)) in palettes.iter().enumerate() {
        let skels = canonical_skeletons(*pal);
        let bytes = skels[idx].1.to_bytes();
        let out_file = dir.join(format!("{}.sfg", name));
        fs::write(&out_file, &bytes)
            .map_err(|e| format!("Failed writing {}: {}", out_file.display(), e))?;
        println!(
            "Wrote {:24} ({} bytes) #sfg={}",
            out_file.display(),
            bytes.len(),
            base64_encode(&bytes)
        );
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(
            "SeedForge v1.0 — Asymmetric Inverse-Procedural Micro-Codec\n\
             Usage:\n  \
             seedforge encode <input.ppm> -o <out.sfg> [--iters 120]\n  \
             seedforge decode <input.sfg> -o <albedo.ppm> [--size 512] [--normal norm.ppm]\n  \
             seedforge inspect <input.sfg>\n  \
             seedforge presets <out_dir>"
                .into(),
        );
    }
    match args[1].as_str() {
        "encode" => cmd_encode(args),
        "decode" => cmd_decode(args),
        "inspect" => cmd_inspect(args),
        "presets" => cmd_presets(args),
        other => Err(format!("Unknown command: {}", other)),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if let Err(err) = run(&args) {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_roundtrip_and_validation() {
        let pal = [[20, 30, 40], [80, 90, 100], [150, 160, 170], [220, 230, 240]];
        let skels = canonical_skeletons(pal);
        let bytes = skels[0].1.to_bytes();
        assert_eq!(bytes.len(), 72);
        let parsed = Program::from_bytes(&bytes).expect("valid .sfg must parse");
        assert_eq!(parsed.to_bytes(), bytes);
        assert!(Program::from_bytes(&bytes[..20]).is_err());
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(Program::from_bytes(&bad).is_err());
    }

    #[test]
    fn encode_image_produces_valid_72_byte_program() {
        let n = 48usize;
        let mut data = vec![0u8; n * n * 3];
        for y in 0..n {
            for x in 0..n {
                let s = (((x as f32 * 0.4).sin() * (y as f32 * 0.4).cos()) * 0.5 + 0.5) * 220.0;
                let idx = (y * n + x) * 3;
                data[idx] = s as u8;
                data[idx + 1] = (s * 0.85) as u8;
                data[idx + 2] = (s * 0.7) as u8;
            }
        }
        let img = ImageRgb { w: n, h: n, data };
        let (prog, _skel, loss) = encode_image(&img, 40);
        let bytes = prog.to_bytes();
        assert_eq!(bytes.len(), 72);
        assert!(loss.is_finite() && loss >= 0.0);
        let (albedo, normal) = render_decoded_maps(&prog, 16, true);
        assert_eq!(albedo.len(), 16 * 16 * 3);
        assert_eq!(normal.len(), 16 * 16 * 3);
    }

    #[test]
    fn base64_url_encoding_is_unpadded() {
        assert_eq!(base64_encode(b"SFG1"), "U0ZHMQ");
        assert_eq!(base64_encode(&[0xfb, 0xff]), "-_8");
    }
}

#![no_std]

use core::f32::consts::{LN_2, LOG2_E, PI};

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

const MAX_SFG_BYTES: usize = 256;
const MAX_PIXELS: usize = 256 * 256;

#[inline]
fn floorf(x: f32) -> f32 {
    let i = x as i32;
    if (i as f32) > x {
        (i - 1) as f32
    } else {
        i as f32
    }
}

#[inline]
fn fract(x: f32) -> f32 {
    x - floorf(x)
}

#[inline]
fn absf(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

#[inline]
fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0 + 1e-6), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sqrtf(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1fc0_0000);
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    y = 0.5 * (y + x / y);
    0.5 * (y + x / y)
}

#[inline]
fn expf(x: f32) -> f32 {
    let xc = clamp(x, -20.0, 20.0);
    let k = (xc * LOG2_E + if xc >= 0.0 { 0.5 } else { -0.5 }) as i32;
    let r = xc - (k as f32) * LN_2;
    let p = 1.0
        + r * (1.0 + r * (0.5 + r * (0.16666667 + r * (0.04166667 + r * 0.00833333))));
    p * f32::from_bits(((k + 127) as u32) << 23)
}

#[inline]
fn ln_approx(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) as i32) - 127;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    (e as f32) * LN_2 + 2.0 * t * (1.0 + t2 * (0.33333334 + t2 * 0.2))
}

#[inline]
fn powf(a: f32, b: f32) -> f32 {
    if a <= 1e-6 {
        0.0
    } else {
        expf(b * ln_approx(a))
    }
}

#[inline]
fn sin_cos(mut x: f32) -> (f32, f32) {
    let two_pi = 2.0 * PI;
    x -= ((x / two_pi) as i32 as f32) * two_pi;
    if x > PI {
        x -= two_pi;
    }
    if x < -PI {
        x += two_pi;
    }
    let mut sc = 1.0;
    if x > 0.5 * PI {
        x = PI - x;
        sc = -1.0;
    } else if x < -0.5 * PI {
        x = -PI - x;
        sc = -1.0;
    }
    let x2 = x * x;
    let s = x * (1.0 + x2 * (-0.16666667 + x2 * (0.008333333 - x2 * 0.0001984127)));
    let c = sc * (1.0 + x2 * (-0.5 + x2 * (0.041666668 - x2 * 0.0013888889)));
    (s, c)
}

#[inline]
fn imod(x: i32, m: i32) -> i32 {
    let r = x % m;
    if r < 0 { r + m } else { r }
}

#[inline]
fn hash_f(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374761393)
        .wrapping_add((y as u32).wrapping_mul(668265263))
        .wrapping_add((seed as u32).wrapping_mul(1442695041));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0x00ff_ffff) as f32 * (1.0 / 16777216.0)
}

fn periodic_noise(u: f32, v: f32, px: i32, py: i32, seed: i32) -> f32 {
    let px = px.max(1);
    let py = py.max(1);
    let x = fract(u) * (px as f32);
    let y = fract(v) * (py as f32);
    let ix = floorf(x) as i32;
    let iy = floorf(y) as i32;
    let fx = x - (ix as f32);
    let fy = y - (iy as f32);
    let sx = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
    let sy = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
    let x0 = imod(ix, px);
    let x1 = imod(ix + 1, px);
    let y0 = imod(iy, py);
    let y1 = imod(iy + 1, py);
    lerp(
        lerp(hash_f(x0, y0, seed), hash_f(x1, y0, seed), sx),
        lerp(hash_f(x0, y1, seed), hash_f(x1, y1, seed), sx),
        sy,
    )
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
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut px = spec.fx.max(1);
    let mut py = spec.fy.max(1);
    for o in 0..spec.octs {
        let mut n = periodic_noise(u, v, px, py, spec.seed + o * 31);
        if spec.ridged {
            n = 1.0 - absf(2.0 * n - 1.0);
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
    let fx = fx.max(1);
    let fy = fy.max(1);
    let x = fract(u) * (fx as f32);
    let y = fract(v) * (fy as f32);
    let ix = floorf(x) as i32;
    let iy = floorf(y) as i32;
    let mut f1 = 10.0;
    let mut f2 = 10.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = imod(ix + dx, fx);
            let cy = imod(iy + dy, fy);
            let ox = 0.5 + (hash_f(cx, cy, seed) - 0.5) * jitter;
            let oy = 0.5 + (hash_f(cx, cy, seed + 17) - 0.5) * jitter;
            let rx = ((ix + dx) as f32) + ox - x;
            let ry = ((iy + dy) as f32) + oy - y;
            let d = sqrtf(rx * rx + ry * ry);
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (clamp(f1, 0.0, 1.0), clamp(f2, 0.0, 1.5))
}

fn eval_gabor(u: f32, v: f32, fx: i32, fy: i32, angle: f32, bw: f32, seed: i32) -> f32 {
    let fx = fx.max(1);
    let fy = fy.max(1);
    let x = fract(u) * (fx as f32);
    let y = fract(v) * (fy as f32);
    let ix = floorf(x) as i32;
    let iy = floorf(y) as i32;
    let (sa, ca) = sin_cos(angle);
    let freq = (2.0 + 4.0 * bw) * PI;
    let mut acc = 0.0;
    let mut wsum = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = imod(ix + dx, fx);
            let cy = imod(iy + dy, fy);
            let ox = hash_f(cx, cy, seed);
            let oy = hash_f(cx, cy, seed + 23);
            let ph = hash_f(cx, cy, seed + 53) * 2.0 * PI;
            let rx = x - (((ix + dx) as f32) + ox);
            let ry = y - (((iy + dy) as f32) + oy);
            let env = expf(-3.2 * (rx * rx + ry * ry));
            let (_, cv) = sin_cos((rx * ca + ry * sa) * freq + ph);
            acc += env * cv;
            wsum += env;
        }
    }
    clamp(0.5 + 0.5 * (acc / (wsum + 0.15)), 0.0, 1.0)
}

fn eval_brick(u: f32, v: f32, fx: i32, fy: i32, mortar: f32, stagger: f32) -> f32 {
    let fx = fx.max(1);
    let fy = fy.max(1);
    let y = fract(v) * (fy as f32);
    let row = imod(floorf(y) as i32, fy);
    let x = fract(u) * (fx as f32) + if (row & 1) != 0 { stagger } else { 0.0 };
    let gx = fract(x);
    let gy = fract(y);
    let mx = mortar * 0.5;
    let my = mortar * 0.5 * (fy as f32 / fx as f32);
    let ex = smoothstep(0.0, mx + 0.01, gx) * smoothstep(0.0, mx + 0.01, 1.0 - gx);
    let ey = smoothstep(0.0, my + 0.01, gy) * smoothstep(0.0, my + 0.01, 1.0 - gy);
    ex * ey * (0.78 + 0.22 * hash_f(imod(floorf(x) as i32, fx), row, 91))
}

fn write_reg(reg: &mut [f32; 4], dst: usize, mode: u8, val: f32) {
    match mode {
        0 => reg[dst] = val,
        1 => reg[dst] = clamp(reg[dst] + val, 0.0, 1.0),
        2 => reg[dst] = clamp(reg[dst] * val, 0.0, 1.0),
        _ => reg[dst] = 0.5 * (reg[dst] + val),
    }
}

fn run_vm(buf: &[u8], nops: usize, u0: f32, v0: f32) -> [f32; 4] {
    let mut reg = [0.0_f32; 4];
    let mut u = fract(u0);
    let mut v = fract(v0);
    for i in 0..nops {
        let base = 24 + i * 6;
        let op = buf[base];
        let dsm = buf[base + 1];
        let p0 = buf[base + 2];
        let p1 = buf[base + 3];
        let p2 = buf[base + 4];
        let p3 = buf[base + 5];
        let dst = (dsm & 3) as usize;
        let src = ((dsm >> 2) & 3) as usize;
        let mode = (dsm >> 4) & 3;
        match op {
            1 | 2 => {
                let val = eval_fbm(
                    u,
                    v,
                    FbmSpec {
                        fx: 1 + (p0 & 31) as i32,
                        fy: 1 + (p1 & 31) as i32,
                        octs: 1 + (p2 & 3) as i32,
                        seed: (p2 >> 2) as i32 + 1,
                        persist: 0.25 + 0.55 * (p3 as f32 / 255.0),
                        ridged: op == 2,
                    },
                );
                write_reg(&mut reg, dst, mode, val);
            }
            3 | 4 => {
                let (f1, f2) = eval_worley(
                    u,
                    v,
                    1 + (p0 & 31) as i32,
                    1 + (p1 & 31) as i32,
                    p2 as f32 / 255.0,
                    p3 as i32 + 1,
                );
                let val = if op == 3 {
                    f1
                } else {
                    clamp((f2 - f1) * 1.4, 0.0, 1.0)
                };
                write_reg(&mut reg, dst, mode, val);
            }
            5 => {
                let val = eval_gabor(
                    u,
                    v,
                    1 + (p0 & 31) as i32,
                    1 + (p1 & 31) as i32,
                    ((p2 & 15) as f32) * (PI / 16.0),
                    ((p2 >> 4) as f32) / 15.0,
                    p3 as i32 + 1,
                );
                write_reg(&mut reg, dst, mode, val);
            }
            6 => {
                let mut kx = (p0 & 31) as i32 - 16;
                let ky = (p1 & 31) as i32 - 16;
                if kx == 0 && ky == 0 {
                    kx = 2;
                }
                let (sv, _) = sin_cos(
                    2.0 * PI * ((kx as f32) * u + (ky as f32) * v)
                        + (p2 as f32) * (2.0 * PI / 255.0),
                );
                write_reg(
                    &mut reg,
                    dst,
                    mode,
                    powf(0.5 + 0.5 * sv, 0.5 + 3.5 * (p3 as f32 / 255.0)),
                );
            }
            7 => {
                let val = eval_brick(
                    u,
                    v,
                    1 + (p0 & 31) as i32,
                    1 + (p1 & 31) as i32,
                    0.02 + 0.28 * (p2 as f32 / 255.0),
                    p3 as f32 / 255.0,
                );
                write_reg(&mut reg, dst, mode, val);
            }
            8 => {
                let ax = (p0 as f32 / 255.0) * 0.45;
                let ay = (p1 as f32 / 255.0) * 0.45;
                u = fract(u + ax * (reg[src] - 0.5));
                v = fract(v + ay * (reg[(src + 1) & 3] - 0.5));
            }
            9 => {
                u = fract(u0);
                v = fract(v0);
            }
            10 => {
                let bias = 0.1 + 0.8 * (p0 as f32 / 255.0);
                let gain = 0.2 + 3.0 * (p1 as f32 / 255.0);
                let x = clamp((reg[dst] - bias) * gain + 0.5, 0.0, 1.0);
                reg[dst] = lerp(p2 as f32 / 255.0, p3 as f32 / 255.0, x);
            }
            11 => {
                let w = p1 as f32 / 255.0;
                let a = reg[dst];
                let b = reg[src];
                let res = match p0 & 7 {
                    0 => lerp(a, b, w),
                    1 => clamp(a + w * b, 0.0, 1.0),
                    2 => lerp(a, a * b, w),
                    3 => lerp(a, if a < b { a } else { b }, w),
                    4 => lerp(a, if a > b { a } else { b }, w),
                    5 => lerp(a, absf(a - b), w),
                    _ => lerp(a, 1.0 - (1.0 - a) * (1.0 - b), w),
                };
                reg[dst] = clamp(res, 0.0, 1.0);
            }
            12 => {
                let e0 = p0 as f32 / 255.0;
                let mut e1 = p1 as f32 / 255.0;
                if e1 <= e0 + 0.01 {
                    e1 = e0 + 0.02;
                }
                let mut val = smoothstep(e0, e1, reg[dst]);
                if (p2 & 1) != 0 {
                    val = 1.0 - val;
                }
                if (p3 & 1) != 0 {
                    val = 4.0 * val * (1.0 - val);
                }
                reg[dst] = clamp(val, 0.0, 1.0);
            }
            13 => {
                let n = periodic_noise(
                    u,
                    v,
                    8 + (p0 & 63) as i32,
                    8 + (p1 & 63) as i32,
                    p2 as i32 + 7,
                ) - 0.5;
                reg[dst] = clamp(reg[dst] + (p3 as f32 * 0.4 / 255.0) * n, 0.0, 1.0);
            }
            _ => {}
        }
    }
    reg
}

static mut SFG_BUF: [u8; MAX_SFG_BYTES] = [0; MAX_SFG_BYTES];
static mut RGBA_OUT: [u8; MAX_PIXELS * 4] = [0; MAX_PIXELS * 4];

#[no_mangle]
pub extern "C" fn sfg_input_ptr() -> *mut u8 {
    core::ptr::addr_of_mut!(SFG_BUF) as *mut u8
}

#[no_mangle]
pub extern "C" fn sfg_output_ptr() -> *const u8 {
    core::ptr::addr_of!(RGBA_OUT) as *const u8
}

#[no_mangle]
pub extern "C" fn sfg_decode_rgba(len: i32, size: i32, channel: i32) -> i32 {
    unsafe {
        let buf = &*core::ptr::addr_of!(SFG_BUF);
        let len = len as usize;
        if len < 24 || &buf[0..4] != b"SFG1" || buf[4] != 1 {
            return 0;
        }
        let nops = buf[5] as usize;
        if !(1..=24).contains(&nops) || len < 24 + nops * 6 {
            return 0;
        }
        let s = clamp(size as f32, 4.0, 256.0) as usize;
        let hreg = (buf[7] & 3) as usize;
        let inv_r = ((buf[7] >> 2) & 1) != 0;
        let n_str = (buf[6] as f32) * (4.0 / 255.0);
        let s1 = clamp(buf[20] as f32 / 255.0, 0.05, 0.90);
        let s2 = clamp(buf[21] as f32 / 255.0, s1 + 0.04, 0.96);
        let rmin = buf[22] as f32 / 255.0;
        let rmax = buf[23] as f32 / 255.0;

        let out = core::ptr::addr_of_mut!(RGBA_OUT) as *mut u8;
        let eps = 1.0 / (s as f32);

        for y in 0..s {
            let v = (y as f32 + 0.5) * eps;
            for x in 0..s {
                let u = (x as f32 + 0.5) * eps;
                let reg = run_vm(buf, nops, u, v);
                let idx = (y * s + x) * 4;
                if channel == 0 {
                    let t = clamp(reg[0], 0.0, 1.0);
                    let (i0, i1, f) = if t < s1 {
                        (0, 1, t / (s1 + 1e-6))
                    } else if t < s2 {
                        (1, 2, (t - s1) / (s2 - s1 + 1e-6))
                    } else {
                        (2, 3, (t - s2) / (1.0 - s2 + 1e-6))
                    };
                    for c in 0..3 {
                        let c0 = buf[8 + i0 * 3 + c] as f32;
                        let c1 = buf[8 + i1 * 3 + c] as f32;
                        *out.add(idx + c) = clamp(lerp(c0, c1, f) + 0.5, 0.0, 255.0) as u8;
                    }
                } else if channel == 1 {
                    let h0 = reg[hreg];
                    let hx = run_vm(buf, nops, u + eps, v)[hreg];
                    let hy = run_vm(buf, nops, u, v + eps)[hreg];
                    let nx = -((hx - h0) / eps) * n_str * 0.04;
                    let ny = -((hy - h0) / eps) * n_str * 0.04;
                    let inv = 1.0 / sqrtf(nx * nx + ny * ny + 1.0);
                    *out.add(idx) = clamp((nx * inv * 0.5 + 0.5) * 255.0 + 0.5, 0.0, 255.0) as u8;
                    *out.add(idx + 1) =
                        clamp((ny * inv * 0.5 + 0.5) * 255.0 + 0.5, 0.0, 255.0) as u8;
                    *out.add(idx + 2) = clamp((inv * 0.5 + 0.5) * 255.0 + 0.5, 0.0, 255.0) as u8;
                } else if channel == 2 {
                    let h = clamp(reg[hreg], 0.0, 1.0);
                    let rt = if inv_r { 1.0 - h } else { h };
                    let rv = clamp(lerp(rmin, rmax, rt) * 255.0 + 0.5, 10.0, 255.0) as u8;
                    *out.add(idx) = rv;
                    *out.add(idx + 1) = rv;
                    *out.add(idx + 2) = rv;
                } else {
                    let hv = clamp(reg[hreg] * 255.0 + 0.5, 0.0, 255.0) as u8;
                    *out.add(idx) = hv;
                    *out.add(idx + 1) = hv;
                    *out.add(idx + 2) = hv;
                }
                *out.add(idx + 3) = 255;
            }
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toroidal_wrap_is_seamless() {
        let mut sfg = [0u8; 30];
        sfg[0..4].copy_from_slice(b"SFG1");
        sfg[4] = 1;
        sfg[5] = 1;
        sfg[20] = 85;
        sfg[21] = 175;
        sfg[24..30].copy_from_slice(&[1, 0, 4, 4, 10, 140]);
        let a = run_vm(&sfg, 1, 0.25, 0.75);
        let b = run_vm(&sfg, 1, 1.25, 3.75);
        assert!(absf(a[0] - b[0]) < 1e-5);
    }

    #[test]
    fn rejects_invalid_header() {
        unsafe {
            let p = sfg_input_ptr();
            *p = b'X';
        }
        assert_eq!(sfg_decode_rgba(30, 16, 0), 0);
    }
}

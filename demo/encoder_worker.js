// SeedForge Web Worker: runs 28-feature perceptual descriptor + (1+4) ES off the main thread.
// Uses the same 7 KB no_std seedforge.wasm decoder as the native C99/Rust pipeline.

const EVAL_N = 48;
let wasm = null;
let activeJobId = 0;

function b64UrlDecode(str) {
  let s = str.replace(/-/g, "+").replace(/_/g, "/");
  while (s.length % 4) s += "=";
  const bin = atob(s);
  const u8 = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
  return u8;
}

function evalWasmLuma48(bytes) {
  new Uint8Array(wasm.memory.buffer, wasm.sfg_input_ptr(), bytes.length).set(bytes);
  wasm.sfg_decode_rgba(bytes.length, EVAL_N, 0);
  const rgba = new Uint8Array(wasm.memory.buffer, wasm.sfg_output_ptr(), EVAL_N * EVAL_N * 4);
  const luma = new Float32Array(EVAL_N * EVAL_N);
  for (let i = 0; i < EVAL_N * EVAL_N; i++) {
    luma[i] = (0.299 * rgba[i * 4] + 0.587 * rgba[i * 4 + 1] + 0.114 * rgba[i * 4 + 2]) / 255;
  }
  return luma;
}

// Full 28-feature perceptual descriptor matching encoder/src/main.rs
function computeDescriptor28(luma) {
  const n = EVAL_N;
  const len = n * n;
  const feat = new Float32Array(28);

  // 1. Luminance quantiles + central moments (10 features)
  const sorted = Float32Array.from(luma).sort();
  const qs = [0.05, 0.15, 0.3, 0.5, 0.7, 0.85, 0.95];
  for (let k = 0; k < qs.length; k++) {
    feat[k] = sorted[Math.min(len - 1, Math.floor(qs[k] * (len - 1)))];
  }
  let mean = 0;
  for (let i = 0; i < len; i++) mean += luma[i];
  mean /= len;
  let m2 = 0;
  let m3 = 0;
  let m4 = 0;
  for (let i = 0; i < len; i++) {
    const d = luma[i] - mean;
    const d2 = d * d;
    m2 += d2;
    m3 += d2 * d;
    m4 += d2 * d2;
  }
  const variance = m2 / len;
  const std = Math.max(1e-4, Math.sqrt(variance));
  feat[7] = std * 3.0;
  feat[8] = Math.max(-3, Math.min(3, m3 / len / (std * std * std))) * 0.3;
  feat[9] = Math.max(-3, Math.min(6, m4 / len / (variance * variance + 1e-6) - 3.0)) * 0.15;

  // 2. Periodic Sobel gradients & anisotropy (6 features)
  let gxSum = 0;
  let gySum = 0;
  let lapE = 0;
  const gmag = new Float32Array(len);
  for (let y = 0; y < n; y++) {
    const ym = (y + n - 1) % n;
    const yp = (y + 1) % n;
    for (let x = 0; x < n; x++) {
      const xm = (x + n - 1) % n;
      const xp = (x + 1) % n;
      const c = luma[y * n + x];
      const gx = luma[y * n + xp] - luma[y * n + xm];
      const gy = luma[yp * n + x] - luma[ym * n + x];
      const lap = 4 * c - luma[y * n + xm] - luma[y * n + xp] - luma[ym * n + x] - luma[yp * n + x];
      gxSum += Math.abs(gx);
      gySum += Math.abs(gy);
      lapE += lap * lap;
      gmag[y * n + x] = Math.hypot(gx, gy);
    }
  }
  gmag.sort();
  feat[10] = (gxSum / len) * 4.0;
  feat[11] = (gySum / len) * 4.0;
  feat[12] = gmag[Math.floor(0.5 * len)] * 4.0;
  feat[13] = gmag[Math.floor(0.9 * len)] * 2.5;
  feat[14] = Math.sqrt(lapE / len) * 3.0;
  feat[15] = (gxSum - gySum) / (gxSum + gySum + 1e-4);

  // 3. Multi-scale box-filter pyramid variances (4 features)
  let cur = luma;
  let cn = n;
  for (let lvl = 0; lvl < 4; lvl++) {
    const nn = cn >> 1;
    if (nn < 2) break;
    const next = new Float32Array(nn * nn);
    let nSum = 0;
    for (let y = 0; y < nn; y++) {
      for (let x = 0; x < nn; x++) {
        const val =
          0.25 *
          (cur[2 * y * cn + 2 * x] +
            cur[2 * y * cn + 2 * x + 1] +
            cur[(2 * y + 1) * cn + 2 * x] +
            cur[(2 * y + 1) * cn + 2 * x + 1]);
        next[y * nn + x] = val;
        nSum += val;
      }
    }
    const nm = nSum / (nn * nn);
    let nv = 0;
    for (let i = 0; i < nn * nn; i++) {
      const d = next[i] - nm;
      nv += d * d;
    }
    feat[16 + lvl] = Math.sqrt(nv / (nn * nn)) * 3.5;
    cur = next;
    cn = nn;
  }

  // 4. Autocorrelation lags across horizontal, vertical, diagonal scales (8 features)
  const lags = [
    [1, 0],
    [0, 1],
    [2, 0],
    [0, 2],
    [4, 0],
    [0, 4],
    [3, 3],
    [3, n - 3],
  ];
  const invVar = 1.0 / (variance + 1e-4);
  for (let k = 0; k < lags.length; k++) {
    const [dx, dy] = lags[k];
    let acc = 0;
    for (let y = 0; y < n; y++) {
      const y2 = (y + dy) % n;
      for (let x = 0; x < n; x++) {
        acc += (luma[y * n + x] - mean) * (luma[y2 * n + ((x + dx) % n)] - mean);
      }
    }
    feat[20 + k] = (acc / len) * invVar;
  }
  return feat;
}

function descriptorLoss(a, b) {
  let s = 0;
  for (let i = 0; i < 28; i++) {
    const w = i < 7 ? 1.4 : i >= 10 && i < 16 ? 1.6 : i >= 20 ? 1.3 : 1.1;
    const d = a[i] - b[i];
    s += w * d * d;
  }
  return s;
}

// Deterministic xorshift32 for reproducible browser evolution
function makeRng(seed) {
  let state = seed >>> 0;
  return {
    range(lo, hi) {
      state ^= state << 13;
      state ^= state >>> 17;
      state ^= state << 5;
      return lo + ((state >>> 0) % (hi - lo + 1));
    },
  };
}

function mutateBytes(base, rng, sigma) {
  const cand = new Uint8Array(base);
  const stepSz = Math.max(2, Math.round(sigma * 48));
  const nMut = rng.range(1, 3);
  const nops = cand[5];
  for (let m = 0; m < nMut; m++) {
    if (rng.range(0, 8) === 0) {
      const idx = 20 + rng.range(0, 1);
      cand[idx] = Math.max(15, Math.min(240, cand[idx] + rng.range(-stepSz, stepSz)));
      if (cand[21] <= cand[20] + 12) cand[21] = Math.min(248, cand[20] + 16);
      continue;
    }
    const oi = rng.range(0, nops - 1);
    const op = cand[24 + oi * 6];
    if (op === 9) continue;
    const pIdx = rng.range(0, 3);
    const off = 24 + oi * 6 + 2 + pIdx;
    const isFreq = (op <= 5 || op === 7) && pIdx <= 1;
    const delta = isFreq ? rng.range(-3, 3) : rng.range(-stepSz, stepSz);
    cand[off] = Math.max(0, Math.min(isFreq ? 24 : 255, cand[off] + delta));
  }
  return cand;
}

function runEncodeJob(jobId, luma, palette, presets, totalGens) {
  if (!wasm) {
    self.postMessage({ type: "error", jobId, message: "Wasm decoder not ready in worker." });
    return;
  }
  const targetDesc = computeDescriptor28(luma);
  const ranked = [];
  for (const pr of presets) {
    const cand = b64UrlDecode(pr.b64);
    for (let i = 0; i < 12; i++) cand[8 + i] = palette[i];
    const loss = descriptorLoss(targetDesc, computeDescriptor28(evalWasmLuma48(cand)));
    ranked.push({ loss, label: pr.label, bytes: cand });
  }
  ranked.sort((a, b) => a.loss - b.loss);

  const topTwo = ranked.slice(0, Math.min(2, ranked.length));
  let best = { ...topTwo[0], bytes: new Uint8Array(topTwo[0].bytes) };
  const rng = makeRng(0x5eedf046);
  const perSkel = Math.max(12, Math.floor(totalGens / topTwo.length));
  let completed = 0;

  self.postMessage({
    type: "progress",
    jobId,
    gen: 0,
    total: perSkel * topTwo.length,
    label: best.label,
    loss: best.loss,
    bytes: new Uint8Array(best.bytes),
  });

  for (const skel of topTwo) {
    let curLoss = skel.loss;
    let curBytes = new Uint8Array(skel.bytes);
    let sigma = 1.0;

    for (let g = 1; g <= perSkel; g++) {
      if (jobId !== activeJobId) return;
      let improved = false;
      for (let c = 0; c < 4; c++) {
        const cand = mutateBytes(curBytes, rng, sigma);
        const loss = descriptorLoss(targetDesc, computeDescriptor28(evalWasmLuma48(cand)));
        if (loss < curLoss) {
          curLoss = loss;
          curBytes = cand;
          improved = true;
        }
      }
      sigma = improved ? Math.min(1.35, sigma * 1.12) : Math.max(0.08, sigma * 0.94);
      completed++;
      if (curLoss < best.loss) {
        best = { loss: curLoss, label: skel.label, bytes: new Uint8Array(curBytes) };
      }
      if (completed % 4 === 0 || completed === perSkel * topTwo.length) {
        self.postMessage({
          type: "progress",
          jobId,
          gen: completed,
          total: perSkel * topTwo.length,
          label: best.label,
          loss: best.loss,
          bytes: new Uint8Array(best.bytes),
        });
      }
    }
  }

  if (jobId !== activeJobId) return;
  self.postMessage({
    type: "done",
    jobId,
    label: best.label,
    loss: best.loss,
    bytes: new Uint8Array(best.bytes),
  });
}

self.onmessage = async (ev) => {
  const msg = ev.data;
  if (msg.type === "init") {
    try {
      const { instance } = await WebAssembly.instantiate(msg.wasmBytes);
      wasm = instance.exports;
      self.postMessage({ type: "ready" });
    } catch (err) {
      self.postMessage({ type: "error", message: String(err) });
    }
  } else if (msg.type === "cancel") {
    activeJobId++;
  } else if (msg.type === "encode") {
    activeJobId = msg.jobId;
    runEncodeJob(msg.jobId, msg.luma, msg.palette, msg.presets, msg.totalGens || 64);
  }
};

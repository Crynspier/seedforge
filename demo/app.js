// SeedForge Swatch Folio Frontend: modular WebGL2 PBR decoder + Web Worker inverse encoder.

const OP_NAMES = [
  "NOP",
  "FBM",
  "RIDGED",
  "WORLEY_F1",
  "WORLEY_EDG",
  "GABOR",
  "WAVE",
  "BRICK",
  "WARP",
  "WARP_RST",
  "REMAP",
  "BLEND",
  "THRESH",
  "MICRO",
];

const VS_SOURCE = `#version 300 es
const vec2 P[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
out vec2 v_uv;
void main() {
  gl_Position = vec4(P[gl_VertexID], 0.0, 1.0);
  v_uv = P[gl_VertexID] * 0.5 + 0.5;
}`;

function buildFragmentSource(glslLib) {
  return `#version 300 es
precision highp float;
precision highp int;
in vec2 v_uv;
out vec4 fragColor;

uniform vec2 u_res, u_pan;
uniform float u_scale, u_time;
uniform int u_channel;
uniform vec3 u_pal[4];
uniform vec4 u_meta;
uniform ivec4 u_cfg;
uniform uvec4 u_ops[24];

${glslLib}

void main() {
  float aspect = u_res.x / max(1.0, u_res.y);
  vec2 uv = (v_uv - 0.5) * vec2(aspect, 1.0) * u_scale + u_pan + 0.5;

  vec4 reg = sfg_run_vm(uv, u_cfg.x, u_ops);
  vec3 albedo = sfg_palette(reg.x, u_pal, u_meta.x, u_meta.y);
  float h = clamp(sfg_get_reg(reg, u_cfg.y), 0.0, 1.0);
  float rt = (u_cfg.z != 0) ? (1.0 - h) : h;
  float rough = clamp(mix(u_meta.z, u_meta.w, rt), 0.04, 1.0);

  float eps = max(0.0005, u_scale / max(256.0, u_res.y));
  float hx = sfg_get_reg(sfg_run_vm(uv + vec2(eps, 0.0), u_cfg.x, u_ops), u_cfg.y);
  float hy = sfg_get_reg(sfg_run_vm(uv + vec2(0.0, eps), u_cfg.x, u_ops), u_cfg.y);
  float nstr = float(u_cfg.w) * 0.01 * 0.04;
  vec3 N = normalize(vec3(-((hx - h) / eps) * nstr, -((hy - h) / eps) * nstr, 1.0));

  if (u_channel == 1) {
    fragColor = vec4(albedo, 1.0);
  } else if (u_channel == 2) {
    fragColor = vec4(N * 0.5 + 0.5, 1.0);
  } else if (u_channel == 3) {
    fragColor = vec4(vec3(rough), 1.0);
  } else {
    vec3 L = normalize(vec3(cos(u_time * 0.45) * 0.72, sin(u_time * 0.45) * 0.72, 0.85));
    vec3 V = vec3(0.0, 0.0, 1.0);
    vec3 H = normalize(L + V);
    float diff = max(dot(N, L), 0.0);
    float specPow = mix(96.0, 6.0, rough);
    float spec = pow(max(dot(N, H), 0.0), specPow) * (1.0 - rough * 0.85) * 0.55;
    vec3 col = albedo * (0.24 + 0.82 * diff) + vec3(spec);
    fragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
  }
}`;
}

const canvas = document.getElementById("gl");
const stage = document.getElementById("stage");
const glFallback = document.getElementById("gl-fallback");
const glFallbackMsg = document.getElementById("gl-fallback-msg");

const gl = canvas.getContext("webgl2", { antialias: false });
let glProg = null;
let uniforms = {};
let glslLibrary = "";
let contextLost = false;

let presets = [];
let currentBytes = null;
let currentLabel = "Granite Rock";
let channel = 0;
let zoomPct = 100;
let repeatCount = 2;
let panX = 0;
let panY = 0;

let worker = null;
let workerReady = false;
let jobSeq = 0;
let activePointerId = null;
let lastX = 0;
let lastY = 0;

function b64UrlEncode(u8) {
  let bin = "";
  for (let i = 0; i < u8.length; i++) bin += String.fromCharCode(u8[i]);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function b64UrlDecode(str) {
  let s = str.replace(/-/g, "+").replace(/_/g, "/");
  while (s.length % 4) s += "=";
  const bin = atob(s);
  const u8 = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
  return u8;
}

function rgbHex(r, g, b) {
  return `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

function showFallback(message) {
  glFallbackMsg.textContent = message;
  glFallback.hidden = false;
}

function compileShader(type, src) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(sh) || "Shader compilation failed";
    gl.deleteShader(sh);
    throw new Error(log);
  }
  return sh;
}

function initWebGLProgram() {
  if (!gl || !glslLibrary) return false;
  const vs = compileShader(gl.VERTEX_SHADER, VS_SOURCE);
  const fs = compileShader(gl.FRAGMENT_SHADER, buildFragmentSource(glslLibrary));
  const prog = gl.createProgram();
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(gl.getProgramInfoLog(prog) || "Program link failed");
  }
  glProg = prog;
  gl.useProgram(glProg);
  uniforms = {};
  for (const name of [
    "u_res",
    "u_pan",
    "u_scale",
    "u_time",
    "u_channel",
    "u_pal",
    "u_meta",
    "u_cfg",
    "u_ops",
  ]) {
    uniforms[name] = gl.getUniformLocation(glProg, name);
  }
  glFallback.hidden = true;
  return true;
}

function renderSpecimenInspector(bytes, label) {
  const nops = bytes[5];
  document.getElementById("active-name").textContent = label;
  document.getElementById("size-badge").textContent = `${bytes.length} B`;
  document.getElementById("hex-bytes").textContent = `${bytes.length} bytes`;
  document.getElementById("ops-count").textContent = `${nops} ops`;
  document.getElementById("ratio-badge").textContent =
    `${Math.round((1024 * 1024 * 3) / bytes.length).toLocaleString()}× vs 1K RGB`;

  const palBar = document.getElementById("palette-bar");
  palBar.replaceChildren();
  for (let s = 0; s < 4; s++) {
    const r = bytes[8 + s * 3];
    const g = bytes[9 + s * 3];
    const b = bytes[10 + s * 3];
    const hex = rgbHex(r, g, b);
    const wrap = document.createElement("div");
    wrap.className = "pal-stop";
    const well = document.createElement("div");
    well.className = "pal-well";
    well.style.backgroundColor = hex;
    const code = document.createElement("span");
    code.className = "pal-hex";
    code.textContent = hex;
    wrap.append(well, code);
    palBar.appendChild(wrap);
  }

  const s1 = (bytes[20] / 255).toFixed(2);
  const s2 = (bytes[21] / 255).toFixed(2);
  const rmin = (bytes[22] / 255).toFixed(2);
  const rmax = (bytes[23] / 255).toFixed(2);
  document.getElementById("ramp-readout").textContent =
    `Stops ${s1} / ${s2} · Rough ${rmin}–${rmax}`;

  const lines = [];
  for (let i = 0; i < nops && i < 24; i++) {
    const p = 24 + i * 6;
    const op = bytes[p];
    const dsm = bytes[p + 1];
    const name = (OP_NAMES[op] || `OP${op}`).padEnd(10, " ");
    const dst = dsm & 3;
    const src = (dsm >> 2) & 3;
    const mode = (dsm >> 4) & 3;
    lines.push(
      `${String(i).padStart(2, "0")} ${name} R${dst}←R${src} m${mode} [${bytes[p + 2]},${bytes[p + 3]},${bytes[p + 4]},${bytes[p + 5]}]`,
    );
  }
  document.getElementById("disasm-box").textContent = lines.join("\n");

  let hex = "";
  for (let i = 0; i < bytes.length; i++) {
    hex += bytes[i].toString(16).padStart(2, "0") + ((i + 1) % 12 === 0 ? "\n" : " ");
  }
  document.getElementById("hex-box").textContent = hex.trim();
}

function uploadProgram(bytes, label = currentLabel) {
  if (
    !bytes ||
    bytes.length < 30 ||
    bytes[0] !== 83 ||
    bytes[1] !== 70 ||
    bytes[2] !== 71 ||
    bytes[3] !== 49
  ) {
    return;
  }
  currentBytes = new Uint8Array(bytes);
  currentLabel = label;
  renderSpecimenInspector(currentBytes, label);

  if (!gl || !glProg || contextLost) return;
  const nops = bytes[5];
  const nstr = bytes[6] * (4.0 / 255.0);
  const hreg = bytes[7] & 3;
  const invR = (bytes[7] >> 2) & 1;
  const pal = new Float32Array(12);
  for (let i = 0; i < 12; i++) pal[i] = bytes[8 + i] / 255.0;
  const s1 = Math.min(0.9, Math.max(0.05, bytes[20] / 255.0));
  const s2 = Math.min(0.96, Math.max(s1 + 0.04, bytes[21] / 255.0));
  const rmin = bytes[22] / 255.0;
  const rmax = bytes[23] / 255.0;

  const ops = new Uint32Array(24 * 4);
  for (let i = 0; i < nops && i < 24; i++) {
    const p = 24 + i * 6;
    ops[i * 4 + 0] = bytes[p];
    ops[i * 4 + 1] = bytes[p + 1];
    ops[i * 4 + 2] = bytes[p + 2] | (bytes[p + 3] << 8);
    ops[i * 4 + 3] = bytes[p + 4] | (bytes[p + 5] << 8);
  }
  gl.useProgram(glProg);
  gl.uniform3fv(uniforms.u_pal, pal);
  gl.uniform4f(uniforms.u_meta, s1, s2, rmin, rmax);
  gl.uniform4i(uniforms.u_cfg, nops, hreg, invR, Math.round(nstr * 100));
  gl.uniform4uiv(uniforms.u_ops, ops);
}

function setChannel(nextCh) {
  channel = Math.max(0, Math.min(3, nextCh));
  for (const btn of document.querySelectorAll(".ch-btn")) {
    const active = Number(btn.dataset.ch) === channel;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-pressed", String(active));
  }
}

function setZoom(nextPct) {
  zoomPct = Math.max(50, Math.min(800, Math.round(nextPct / 10) * 10));
  document.getElementById("zoom-slider").value = String(zoomPct);
  document.getElementById("zoom-val").textContent = `${zoomPct}%`;
  document.getElementById("zoom-lbl").textContent = `${zoomPct}%`;
}

function setRepeat(nextRep) {
  repeatCount = Math.max(1, Math.min(4, nextRep));
  document.getElementById("rep-slider").value = String(repeatCount);
  document.getElementById("rep-val").textContent = `${repeatCount}×${repeatCount}`;
  document.getElementById("tile-lbl").textContent = `${repeatCount}×${repeatCount} T²`;
}

function populateSwatches() {
  const list = document.getElementById("presets");
  list.replaceChildren();
  document.getElementById("catalog-count").textContent = `${presets.length} swatches`;
  presets.forEach((p, idx) => {
    const raw = b64UrlDecode(p.b64);
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = idx === 0 ? "swatch-item is-active" : "swatch-item";

    const title = document.createElement("span");
    title.textContent = p.label;

    const chips = document.createElement("span");
    chips.className = "swatch-chips";
    chips.setAttribute("aria-hidden", "true");
    for (let s = 0; s < 4; s++) {
      const chip = document.createElement("span");
      chip.className = "swatch-chip";
      chip.style.backgroundColor = rgbHex(raw[8 + s * 3], raw[9 + s * 3], raw[10 + s * 3]);
      chips.appendChild(chip);
    }

    btn.append(title, chips);
    btn.addEventListener("click", () => {
      cancelWorkerEncode();
      for (const el of list.querySelectorAll(".swatch-item")) el.classList.remove("is-active");
      btn.classList.add("is-active");
      uploadProgram(raw, p.label);
    });
    li.appendChild(btn);
    list.appendChild(li);
  });
}

function extractImageStats(img) {
  const refStrip = document.getElementById("ref-strip");
  const refCanvas = document.getElementById("ref-canvas");
  refStrip.hidden = false;
  refCanvas.getContext("2d").drawImage(img, 0, 0, 56, 56);

  const tmp = document.createElement("canvas");
  tmp.width = 48;
  tmp.height = 48;
  const tctx = tmp.getContext("2d");
  tctx.drawImage(img, 0, 0, 48, 48);
  const idata = tctx.getImageData(0, 0, 48, 48).data;

  const luma = new Float32Array(48 * 48);
  const pix = [];
  for (let i = 0; i < 48 * 48; i++) {
    const r = idata[i * 4];
    const g = idata[i * 4 + 1];
    const b = idata[i * 4 + 2];
    const l = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
    luma[i] = l;
    pix.push([l, r, g, b]);
  }
  pix.sort((a, b) => a[0] - b[0]);
  const palette = new Uint8Array(12);
  const bands = [
    [0.03, 0.12],
    [0.28, 0.42],
    [0.58, 0.72],
    [0.88, 0.97],
  ];
  bands.forEach(([lo, hi], s) => {
    const i0 = Math.floor(lo * pix.length);
    const i1 = Math.max(i0 + 1, Math.floor(hi * pix.length));
    let r = 0;
    let g = 0;
    let b = 0;
    for (let i = i0; i < i1; i++) {
      r += pix[i][1];
      g += pix[i][2];
      b += pix[i][3];
    }
    const cnt = i1 - i0;
    palette[s * 3] = Math.round(r / cnt);
    palette[s * 3 + 1] = Math.round(g / cnt);
    palette[s * 3 + 2] = Math.round(b / cnt);
  });
  return { luma, palette };
}

function cancelWorkerEncode() {
  if (worker) worker.postMessage({ type: "cancel" });
  document.getElementById("btn-cancel-enc").hidden = true;
}

function startWorkerEncode(img) {
  if (!worker || !workerReady) {
    document.getElementById("enc-status").textContent = "Encoder worker still starting…";
    return;
  }
  const { luma, palette } = extractImageStats(img);
  jobSeq++;
  document.getElementById("enc-status").textContent = "Screening 10 skeletons…";
  document.getElementById("enc-loss").textContent = "28-feature perceptual ES";
  document.getElementById("btn-cancel-enc").hidden = false;
  worker.postMessage(
    { type: "encode", jobId: jobSeq, luma, palette, presets, totalGens: 64 },
    [luma.buffer],
  );
}

function handleFile(file) {
  if (!file) return;
  const objUrl = URL.createObjectURL(file);
  const img = new Image();
  img.onload = () => {
    URL.revokeObjectURL(objUrl);
    startWorkerEncode(img);
  };
  img.onerror = () => {
    URL.revokeObjectURL(objUrl);
    document.getElementById("ref-strip").hidden = false;
    document.getElementById("enc-status").textContent = "Could not decode image";
    document.getElementById("enc-loss").textContent = "Try PNG, JPEG, or WebP.";
  };
  img.src = objUrl;
}

function wireUI() {
  for (const btn of document.querySelectorAll(".ch-btn")) {
    btn.addEventListener("click", () => setChannel(Number(btn.dataset.ch)));
  }
  document.getElementById("zoom-slider").addEventListener("input", (e) => {
    setZoom(Number(e.target.value));
  });
  document.getElementById("rep-slider").addEventListener("input", (e) => {
    setRepeat(Number(e.target.value));
  });
  document.getElementById("btn-reset-view").addEventListener("click", () => {
    panX = 0;
    panY = 0;
    setZoom(100);
    setRepeat(2);
  });
  document.getElementById("btn-cancel-enc").addEventListener("click", () => {
    cancelWorkerEncode();
    document.getElementById("enc-status").textContent = "Encoding stopped";
  });

  document.getElementById("btn-copy-url").addEventListener("click", async () => {
    if (!currentBytes) return;
    const hash = `#sfg=${b64UrlEncode(currentBytes)}`;
    const shareMsg = document.getElementById("share-msg");
    try {
      history.replaceState(null, "", hash);
    } catch (err) {
      console.warn("Could not update location hash:", err);
    }
    const full = location.href.split("#")[0] + hash;
    try {
      await navigator.clipboard.writeText(full);
      shareMsg.textContent = `Copied ${hash.length}-char URL to clipboard.`;
    } catch (_err) {
      shareMsg.textContent = `URL hash updated (${hash.length} chars). Copy from address bar.`;
    }
  });

  document.getElementById("btn-dl").addEventListener("click", () => {
    if (!currentBytes) return;
    const blobUrl = URL.createObjectURL(
      new Blob([currentBytes], { type: "application/octet-stream" }),
    );
    const a = document.createElement("a");
    a.href = blobUrl;
    a.download = `${currentLabel.toLowerCase().replace(/[^a-z0-9]+/g, "_")}.sfg`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(blobUrl), 1000);
    document.getElementById("share-msg").textContent = `Downloaded ${currentBytes.length}-byte .sfg file.`;
  });

  document.getElementById("img-upload").addEventListener("change", (e) => {
    handleFile(e.target.files?.[0]);
    e.target.value = "";
  });

  const dropOv = document.getElementById("drop-overlay");
  stage.addEventListener("dragover", (e) => {
    e.preventDefault();
    dropOv.classList.add("is-open");
  });
  stage.addEventListener("dragleave", () => dropOv.classList.remove("is-open"));
  stage.addEventListener("drop", (e) => {
    e.preventDefault();
    dropOv.classList.remove("is-open");
    handleFile(e.dataTransfer?.files?.[0]);
  });

  // Pointer Events for mouse + touch panning
  stage.addEventListener("pointerdown", (e) => {
    if (e.target.closest(".control-dock, .loupe-overlay")) return;
    activePointerId = e.pointerId;
    lastX = e.clientX;
    lastY = e.clientY;
    stage.classList.add("is-dragging");
    stage.setPointerCapture(e.pointerId);
  });
  stage.addEventListener("pointermove", (e) => {
    if (activePointerId !== e.pointerId) return;
    const scale = repeatCount / (zoomPct / 100);
    const perPx = scale / Math.max(1, stage.clientHeight);
    panX -= (e.clientX - lastX) * perPx;
    panY += (e.clientY - lastY) * perPx;
    lastX = e.clientX;
    lastY = e.clientY;
  });
  const endDrag = (e) => {
    if (activePointerId !== e.pointerId) return;
    activePointerId = null;
    stage.classList.remove("is-dragging");
  };
  stage.addEventListener("pointerup", endDrag);
  stage.addEventListener("pointercancel", endDrag);

  stage.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      setZoom(zoomPct + (e.deltaY < 0 ? 30 : -30));
    },
    { passive: false },
  );

  const shell = document.getElementById("folio-shell");
  const btnSwatches = document.getElementById("btn-toggle-swatches");
  const btnSpecimen = document.getElementById("btn-toggle-specimen");
  const toggleLeftRail = () => {
    const hidden = shell.classList.toggle("hide-left");
    btnSwatches.setAttribute("aria-expanded", String(!hidden));
    resize();
  };
  const toggleRightRail = () => {
    const hidden = shell.classList.toggle("hide-right");
    btnSpecimen.setAttribute("aria-expanded", String(!hidden));
    resize();
  };
  btnSwatches.addEventListener("click", toggleLeftRail);
  btnSpecimen.addEventListener("click", toggleRightRail);

  window.addEventListener("keydown", (e) => {
    if (e.target.matches("input, textarea")) return;
    if (e.key >= "1" && e.key <= "4") setChannel(Number(e.key) - 1);
    else if (e.key === "+" || e.key === "=") setZoom(zoomPct + 40);
    else if (e.key === "-") setZoom(zoomPct - 40);
    else if (e.key === "0") {
      panX = 0;
      panY = 0;
      setZoom(100);
    } else if (e.key === "h" || e.key === "H") {
      const bothHidden =
        shell.classList.contains("hide-left") && shell.classList.contains("hide-right");
      shell.classList.toggle("hide-left", !bothHidden);
      shell.classList.toggle("hide-right", !bothHidden);
      btnSwatches.setAttribute("aria-expanded", String(bothHidden));
      btnSpecimen.setAttribute("aria-expanded", String(bothHidden));
      resize();
    }
  });

  canvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault();
    contextLost = true;
    showFallback("WebGL2 context lost. Waiting for GPU recovery…");
  });
  canvas.addEventListener("webglcontextrestored", () => {
    contextLost = false;
    try {
      initWebGLProgram();
      resize();
      if (currentBytes) uploadProgram(currentBytes, currentLabel);
    } catch (err) {
      showFallback(`Could not restore WebGL2 context: ${err.message}`);
    }
  });
}

function resize() {
  if (!gl || contextLost) return;
  const r = stage.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.max(1, Math.floor(r.width * dpr));
  canvas.height = Math.max(1, Math.floor(r.height * dpr));
  gl.viewport(0, 0, canvas.width, canvas.height);
}

function render(t) {
  if (gl && glProg && !contextLost && currentBytes) {
    gl.useProgram(glProg);
    gl.uniform2f(uniforms.u_res, canvas.width, canvas.height);
    gl.uniform2f(uniforms.u_pan, panX, panY);
    gl.uniform1f(uniforms.u_scale, repeatCount / (zoomPct / 100));
    gl.uniform1f(uniforms.u_time, t * 0.001);
    gl.uniform1i(uniforms.u_channel, channel);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  requestAnimationFrame(render);
}

async function boot() {
  wireUI();
  window.addEventListener("resize", resize);

  try {
    const [glslRes, presetRes, wasmRes] = await Promise.all([
      fetch("seedforge.glsl"),
      fetch("presets.json"),
      fetch("seedforge.wasm"),
    ]);
    if (!glslRes.ok || !presetRes.ok || !wasmRes.ok) {
      throw new Error("Failed loading SeedForge demo assets.");
    }
    glslLibrary = await glslRes.text();
    presets = await presetRes.json();
    const wasmBytes = await wasmRes.arrayBuffer();
    document.getElementById("wasm-badge").textContent =
      `Wasm ${(wasmBytes.byteLength / 1024).toFixed(1)} KB`;

    populateSwatches();

    if (!gl) {
      showFallback("WebGL2 is unavailable in this browser. Bytecode inspection remains active.");
    } else {
      initWebGLProgram();
      resize();
    }

    if (location.hash.startsWith("#sfg=")) {
      try {
        uploadProgram(b64UrlDecode(location.hash.slice(5)), "Shared #sfg Material");
      } catch (err) {
        console.warn("Invalid #sfg hash ignored:", err);
        uploadProgram(b64UrlDecode(presets[0].b64), presets[0].label);
      }
    } else {
      uploadProgram(b64UrlDecode(presets[0].b64), presets[0].label);
    }

    worker = new Worker("encoder_worker.js");
    worker.onmessage = (ev) => {
      const msg = ev.data;
      if (msg.type === "ready") {
        workerReady = true;
        document.getElementById("worker-chip").textContent = "Worker Ready";
      } else if (msg.type === "progress" && msg.jobId === jobSeq) {
        uploadProgram(msg.bytes, `Encoded (${msg.label})`);
        document.getElementById("enc-status").textContent =
          `Evolving (${msg.label}) ${msg.gen}/${msg.total}`;
        document.getElementById("enc-loss").textContent =
          `Loss ${msg.loss.toFixed(4)} · ${msg.bytes.length} B`;
      } else if (msg.type === "done" && msg.jobId === jobSeq) {
        uploadProgram(msg.bytes, `Encoded (${msg.label})`);
        document.getElementById("enc-status").textContent = `Done (${msg.label})`;
        document.getElementById("enc-loss").textContent =
          `Loss ${msg.loss.toFixed(4)} · ${msg.bytes.length} B`;
        document.getElementById("btn-cancel-enc").hidden = true;
      } else if (msg.type === "error") {
        document.getElementById("enc-status").textContent = "Worker error";
        document.getElementById("enc-loss").textContent = msg.message;
        document.getElementById("btn-cancel-enc").hidden = true;
      }
    };
    worker.postMessage({ type: "init", wasmBytes }, [wasmBytes]);
  } catch (err) {
    showFallback(`Initialization error: ${err.message}`);
  }

  requestAnimationFrame(render);
}

boot();

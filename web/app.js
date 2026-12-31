import { PbrViewport } from "./gl-pbr.js";
import { buildZipBytes } from "./zip.js";

const enc = new TextEncoder();
const dec = new TextDecoder();

const TARGET_LABELS = {
  ue5: "UE5",
  unity: "Unity",
  godot: "Godot 4",
  gltf: "glTF 2.0",
};

const SURFACE_LABELS = {
  wet_rock: "wet rock",
  stone: "stone",
  fabric: "fabric",
  wood: "wood",
  metal: "metal",
  clay: "clay",
  asphalt: "asphalt",
  ceramic: "ceramic",
};

const DEFAULT_PRESET = "damascus_steel";

const state = {
  ready: false,
  api: null,
  wasmBytes: 0,
  version: "0.0.0",
  presets: [],
  activePreset: DEFAULT_PRESET,
  activeMode: "preset", // "preset" | "script"
  activeScript: "",
  activeTitle: "Damascus Steel",
  activeSlug: DEFAULT_PRESET,
  size: 512,
  seedStr: "888",
  target: "gltf",
  view: "pbr",
  geo: "sphere",
  rig: "studio",
  displace: true,
  turntable: false,
  lastBuildMs: 0,
  lastVerdict: "PENDING",
  lastSpec: null,
  errorCount: 0,
  lastError: null,
  lastZipInfo: null,
  viewport: null,
};

function $(id) {
  return document.getElementById(id);
}

function titleFromSlug(slug) {
  return String(slug)
    .split("_")
    .filter(Boolean)
    .map((part) => part[0].toUpperCase() + part.slice(1))
    .join(" ");
}

function parseSwatchGradient(script) {
  const matches = [...String(script).matchAll(/#[0-9a-fA-F]{6}/g)].map((m) => m[0]);
  if (matches.length >= 2) {
    const first = matches[0];
    const mid = matches[Math.floor(matches.length / 2)];
    const last = matches[matches.length - 1];
    return `linear-gradient(135deg, ${first} 0%, ${mid} 52%, ${last} 100%)`;
  }
  if (matches.length === 1) return matches[0];
  return "linear-gradient(135deg, #4b525e, #8d95a2)";
}

function parseSeedFromScript(script) {
  const m = String(script).match(/\bseed\s*:\s*(\d+)/);
  return m ? m[1] : "42";
}

function extractRawSeed(specText) {
  const m = /"seed"\s*:\s*([0-9]+)/.exec(String(specText));
  return m ? m[1] : null;
}

function updateEditorNormalBadge() {
  const badge = $("editor-normal-badge");
  if (!badge) return;
  const src = $("dsl-editor") ? $("dsl-editor").value : state.activeScript;
  const isDx = /\bnormal\s*:\s*dx\b/i.test(String(src || state.activeScript));
  badge.hidden = !isDx;
}

function updateEditorOverflowHint() {
  const editor = $("dsl-editor");
  const wrap = editor ? editor.closest(".editor-wrap") : null;
  if (!editor || !wrap) return;
  wrap.classList.toggle("has-h-overflow", editor.scrollWidth > editor.clientWidth + 1);
}

function formatBytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MiB`;
}

function hideToast() {
  const el = $("viewport-toast");
  if (!el) return;
  clearTimeout(showToast._timer);
  el.hidden = true;
}

function showToast(msg, ms = 2400) {
  const el = $("viewport-toast");
  if (!el) return;
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(showToast._timer);
  showToast._timer = setTimeout(() => {
    el.hidden = true;
  }, ms);
}

// ── WASM ABI Helpers ────────────────────────────────────────────────────────

async function loadWasm() {
  let resp = await fetch("./matforge.wasm");
  if (!resp.ok) {
    resp = await fetch("../dist/matforge.wasm");
  }
  if (!resp.ok) {
    throw new Error(`Failed to fetch matforge.wasm (HTTP ${resp.status})`);
  }
  const bytes = await resp.arrayBuffer();
  state.wasmBytes = bytes.byteLength;
  const mod = await WebAssembly.compile(bytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(`Expected 0 WASM imports, found ${imports.length}`);
  }
  const inst = await WebAssembly.instantiate(mod, {});
  return inst.exports;
}

function readResultBytes() {
  const api = state.api;
  const ptr = api.mf_result_ptr() >>> 0;
  const len = api.mf_result_len() >>> 0;
  return new Uint8Array(api.memory.buffer.slice(ptr, ptr + len));
}

function readErrorText() {
  const api = state.api;
  const ptr = api.mf_error_ptr() >>> 0;
  const len = api.mf_error_len() >>> 0;
  return dec.decode(new Uint8Array(api.memory.buffer.slice(ptr, ptr + len)));
}

function callWithJson(fn, obj) {
  const api = state.api;
  const bytes = enc.encode(JSON.stringify(obj));
  const len = bytes.byteLength;
  const ptr = len > 0 ? api.mf_alloc(len) >>> 0 : 0;
  if (len > 0) {
    new Uint8Array(api.memory.buffer, ptr, len).set(bytes);
  }
  try {
    return fn(ptr, len);
  } finally {
    if (len > 0) api.mf_free(ptr, len);
  }
}

function decodeRawRgba(buf) {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let pos = 0;
  const specLen = dv.getUint32(pos, true);
  pos += 4;
  const specText = dec.decode(buf.subarray(pos, pos + specLen));
  const rawSeed = extractRawSeed(specText);
  const spec = JSON.parse(specText);
  pos += specLen;
  const width = dv.getUint32(pos, true);
  pos += 4;
  const height = dv.getUint32(pos, true);
  pos += 4;
  const pxCount = width * height;
  const rgbaLen = pxCount * 4;
  const albedoRgba = buf.subarray(pos, pos + rgbaLen);
  pos += rgbaLen;
  const normalRgba = buf.subarray(pos, pos + rgbaLen);
  pos += rgbaLen;
  const ormRgba = buf.subarray(pos, pos + rgbaLen);
  pos += rgbaLen;
  const heightR8 = buf.subarray(pos, pos + pxCount);
  pos += pxCount;
  if (pos !== buf.byteLength) {
    throw new Error(`Unexpected raw RGBA buffer size (${pos} != ${buf.byteLength})`);
  }
  return { spec, rawSeed, width, height, albedoRgba, normalRgba, ormRgba, heightR8 };
}

function decodePackBuffer(buf) {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let pos = 0;
  const specLen = dv.getUint32(pos, true);
  pos += 4;
  const specText = dec.decode(buf.subarray(pos, pos + specLen));
  pos += specLen;
  const fileCount = dv.getUint32(pos, true);
  pos += 4;
  const entries = [];
  for (let i = 0; i < fileCount; i++) {
    const nameLen = dv.getUint32(pos, true);
    pos += 4;
    const name = dec.decode(buf.subarray(pos, pos + nameLen));
    pos += nameLen;
    const dataLen = dv.getUint32(pos, true);
    pos += 4;
    const data = buf.slice(pos, pos + dataLen);
    pos += dataLen;
    entries.push({ name, data });
  }
  return { spec: JSON.parse(specText), entries };
}

// ── UI Rendering (strictly textContent / DOM creation, zero innerHTML) ──────

function updateLineNumbers() {
  const editor = $("dsl-editor");
  const gutter = $("editor-gutter");
  const count = editor.value.split("\n").length;
  const lines = [];
  for (let i = 1; i <= count; i++) lines.push(String(i));
  gutter.textContent = lines.join("\n");
  $("editor-byte-count").textContent = formatBytes(enc.encode(editor.value).byteLength);
  updateEditorOverflowHint();
  updateEditorNormalBadge();
}

function setEditorError(msg) {
  const box = $("editor-error");
  if (!msg) {
    box.hidden = true;
    box.textContent = "";
    return;
  }
  box.textContent = msg;
  box.hidden = false;
}

function renderPresetList() {
  const list = $("preset-list");
  list.replaceChildren();
  $("preset-count").textContent = String(state.presets.length);

  for (const p of state.presets) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "preset-item" + (p.name === state.activePreset && state.activeMode === "preset" ? " is-active" : "");
    btn.dataset.preset = p.name;

    const swatch = document.createElement("span");
    swatch.className = "preset-swatch";
    swatch.style.background = parseSwatchGradient(p.script);

    const copy = document.createElement("span");
    copy.className = "preset-copy";

    const title = document.createElement("span");
    title.className = "preset-title";
    title.textContent = titleFromSlug(p.name);

    const slug = document.createElement("span");
    slug.className = "preset-slug";
    slug.textContent = p.name;

    copy.append(title, slug);

    const tag = document.createElement("span");
    tag.className = "preset-tag";
    tag.textContent = SURFACE_LABELS[p.surface] || p.surface;

    btn.append(swatch, copy, tag);
    btn.addEventListener("click", () => selectPreset(p.name));
    list.appendChild(btn);
  }
}

function highlightActivePreset() {
  const items = document.querySelectorAll(".preset-item");
  for (const el of items) {
    const active = state.activeMode === "preset" && el.dataset.preset === state.activePreset;
    el.classList.toggle("is-active", active);
  }
}

function drawThumbnail(canvasId, width, height, rgbaData) {
  const canvas = $(canvasId);
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  const off = drawThumbnail._off || (drawThumbnail._off = document.createElement("canvas"));
  if (off.width !== width || off.height !== height) {
    off.width = width;
    off.height = height;
  }
  const octx = off.getContext("2d");
  const imgData = octx.createImageData(width, height);
  imgData.data.set(rgbaData);
  octx.putImageData(imgData, 0, 0);
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(off, 0, 0, canvas.width, canvas.height);
}

function updateThumbnails(maps) {
  drawThumbnail("thumb-albedo", maps.width, maps.height, maps.albedoRgba);
  drawThumbnail("thumb-normal", maps.width, maps.height, maps.normalRgba);
  drawThumbnail("thumb-orm", maps.width, maps.height, maps.ormRgba);

  // Expand single-channel heightR8 into RGBA for 2D thumbnail canvas
  const n = maps.width * maps.height;
  const hRgba = new Uint8Array(n * 4);
  for (let i = 0; i < n; i++) {
    const v = maps.heightR8[i];
    const o = i * 4;
    hRgba[o] = v;
    hRgba[o + 1] = v;
    hRgba[o + 2] = v;
    hRgba[o + 3] = 255;
  }
  drawThumbnail("thumb-height", maps.width, maps.height, hRgba);
}

function formatGateValue(code, value) {
  if (code === "PBR_ALBEDO_RANGE" || code === "PBR_NORMAL_INVALID") {
    return `${Number(value).toFixed(1)}%`;
  }
  return Number(value).toFixed(4);
}

function updateInspector(spec, latencyMs, rawSeed = null) {
  const verdict = spec.verdict || "FAIL";
  const passed = verdict === "PASS";

  const vPill = $("top-verdict");
  vPill.textContent = verdict;
  vPill.dataset.state = passed ? "pass" : "fail";
  $("top-latency").textContent = `${latencyMs.toFixed(0)} ms`;

  $("active-title").textContent = state.activeTitle;
  const seedDisp = rawSeed ?? (spec.seed !== undefined ? String(spec.seed) : state.seedStr);
  $("active-subtitle").textContent = `${spec.resolution}px · seed ${seedDisp} · ${String(spec.normalConvention || "gl").toUpperCase()} normal`;
  $("maps-res-label").textContent = `${spec.resolution}²`;

  const checks = Array.isArray(spec.checks) ? spec.checks : [];
  let passCount = 0;
  for (const g of checks) {
    if (g.passed) passCount++;
    const row = document.querySelector(`.gate-row[data-gate="${g.code}"]`);
    if (!row) continue;
    row.classList.toggle("is-pass", Boolean(g.passed));
    row.classList.toggle("is-fail", !g.passed);
    row.querySelector(".gate-status").textContent = g.passed ? "PASS" : "FAIL";
    row.querySelector(".gate-value").textContent = formatGateValue(g.code, g.value);
    row.title = g.detail || "";
  }
  const gBadge = $("gates-summary");
  gBadge.textContent = `${passCount}/${checks.length || 4}`;
  gBadge.classList.toggle("is-fail", passCount !== checks.length);

  $("spec-surface").textContent = SURFACE_LABELS[spec.surfaceType] || spec.surfaceType || "—";
  $("spec-tiling").textContent = spec.tilingWorldSizeCm ? `${spec.tilingWorldSizeCm} cm` : "—";
  $("spec-normal").textContent = spec.normalConvention === "dx" ? "DX (-Y)" : "GL (+Y)";
  $("spec-target").textContent = TARGET_LABELS[state.target] || state.target;
  $("spec-wasm").textContent = `${(state.wasmBytes / 1024).toFixed(0)} KiB`;
  $("spec-latency").textContent = `${latencyMs.toFixed(1)} ms`;
}

// ── Core WASM Build & Actions ───────────────────────────────────────────────

function sanitizeSeedInput(raw) {
  const s = String(raw ?? "").trim();
  if (!/^\d+$/.test(s)) return null;
  return s;
}

function buildCurrent({ showErrors = true } = {}) {
  if (!state.api) return false;
  const seedStr = sanitizeSeedInput(state.seedStr);
  if (seedStr === null) {
    const err = "Seed must be a non-negative integer.";
    state.lastError = err;
    if (showErrors) setEditorError(err);
    showToast("Invalid seed");
    return false;
  }

  const req = {
    size: state.size,
    seed: seedStr,
    normal: "gl",
    target: state.target,
  };
  if (state.activeMode === "script") {
    req.script = state.activeScript;
  } else {
    req.preset = state.activePreset;
  }

  const t0 = performance.now();
  const rc = callWithJson(state.api.mf_build_raw_rgba, req);
  const dt = performance.now() - t0;

  if (rc === 2) {
    const msg = readErrorText() || "Material build error";
    state.lastError = msg;
    state.errorCount += 1;
    if (showErrors) {
      setEditorError(msg);
      showToast("DSL error — see .mf Editor");
    }
    return false;
  }

  setEditorError("");
  state.lastError = null;
  const maps = decodeRawRgba(readResultBytes());
  state.lastBuildMs = dt;
  state.lastSpec = maps.spec;
  state.lastVerdict = maps.spec.verdict || (rc === 0 ? "PASS" : "FAIL");
  state.activeSlug = maps.spec.name || state.activePreset;
  state.activeTitle = titleFromSlug(state.activeSlug);

  state.viewport.uploadMaps(maps);
  updateThumbnails(maps);
  updateInspector(maps.spec, dt, maps.rawSeed);
  highlightActivePreset();
  return true;
}

function selectPreset(name) {
  const preset = state.presets.find((p) => p.name === name);
  if (!preset) return;
  hideToast();
  state.activeMode = "preset";
  state.activePreset = name;
  state.activeScript = preset.script;
  state.seedStr = parseSeedFromScript(preset.script);
  $("seed-input").value = state.seedStr;
  $("dsl-editor").value = preset.script;
  $("editor-filename").textContent = `${preset.name}.mf`;
  updateLineNumbers();
  buildCurrent({ showErrors: true });
}

function runEditorScript() {
  state.activeMode = "script";
  state.activeScript = $("dsl-editor").value;
  // Honor edited `seed:` inside the `.mf` source and keep the topbar seed readout in sync
  const scriptSeed = state.activeScript.match(/\bseed\s*:\s*(\d+)/);
  if (scriptSeed) {
    state.seedStr = scriptSeed[1];
    $("seed-input").value = state.seedStr;
  }
  const ok = buildCurrent({ showErrors: true });
  if (ok) {
    showToast(`Rebuilt ${state.activeSlug} (${state.lastBuildMs.toFixed(0)} ms)`);
  }
  return ok;
}

function switchTab(tabName) {
  const isPresets = tabName === "presets";
  $("tab-presets").classList.toggle("is-active", isPresets);
  $("tab-presets").setAttribute("aria-selected", String(isPresets));
  $("tab-editor").classList.toggle("is-active", !isPresets);
  $("tab-editor").setAttribute("aria-selected", String(!isPresets));

  $("panel-presets").classList.toggle("is-active", isPresets);
  $("panel-presets").hidden = !isPresets;
  $("panel-editor").classList.toggle("is-active", !isPresets);
  $("panel-editor").hidden = isPresets;

  const ws = document.querySelector(".workspace");
  if (ws) {
    ws.classList.toggle("editor-open", !isPresets);
  }
  if (state.viewport) {
    state.viewport.resize();
    state.viewport.renderNow();
  }

  if (!isPresets) {
    updateLineNumbers();
    requestAnimationFrame(() => updateEditorOverflowHint());
  }
}

function setViewMode(mode) {
  state.view = mode;
  state.viewport.setView(mode);
  for (const b of document.querySelectorAll("[data-view]")) {
    b.classList.toggle("is-active", b.dataset.view === mode);
  }
  for (const t of document.querySelectorAll("[data-view-target]")) {
    t.classList.toggle("is-active", t.dataset.viewTarget === mode);
  }
}

function setGeoMode(geo) {
  state.geo = geo;
  state.viewport.setGeometry(geo);
  for (const b of document.querySelectorAll("[data-geo]")) {
    b.classList.toggle("is-active", b.dataset.geo === geo);
  }
}

function setRigMode(rig) {
  state.rig = rig;
  state.viewport.setRig(rig);
  for (const b of document.querySelectorAll("[data-rig]")) {
    b.classList.toggle("is-active", b.dataset.rig === rig);
  }
}

function setResolution(size) {
  state.size = size;
  for (const b of document.querySelectorAll("[data-size]")) {
    b.classList.toggle("is-active", Number(b.dataset.size) === size);
  }
  buildCurrent({ showErrors: true });
}

function generateExportZip({ triggerDownload = true } = {}) {
  const seedStr = sanitizeSeedInput(state.seedStr) || "42";
  const req = {
    size: state.size,
    seed: seedStr,
    target: state.target,
    render: false,
  };
  if (state.activeMode === "script") {
    req.script = state.activeScript;
  } else {
    req.preset = state.activePreset;
  }

  const rc = callWithJson(state.api.mf_build_pack, req);
  if (rc === 2) {
    const err = readErrorText() || "Export failed";
    setEditorError(err);
    showToast("Export failed");
    return null;
  }

  const pack = decodePackBuffer(readResultBytes());
  const zipBytes = buildZipBytes(pack.entries);
  const filename = `${pack.spec.name || state.activeSlug}-${state.target}-${state.size}.zip`;
  const info = {
    filename,
    target: state.target,
    byteLength: zipBytes.byteLength,
    magicHex: Array.from(zipBytes.subarray(0, 4))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join(""),
    entries: pack.entries.map((e) => e.name),
    verdict: pack.spec.verdict,
  };
  state.lastZipInfo = info;

  if (triggerDownload) {
    const blob = new Blob([zipBytes], { type: "application/zip" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    showToast(`Exported ${filename} (${formatBytes(zipBytes.byteLength)})`);
  }
  return info;
}

// ── Wire UI Events ──────────────────────────────────────────────────────────

function bindEvents() {
  $("tab-presets").addEventListener("click", () => switchTab("presets"));
  $("tab-editor").addEventListener("click", () => switchTab("editor"));

  const editor = $("dsl-editor");
  editor.addEventListener("input", () => updateLineNumbers());
  editor.addEventListener("scroll", () => {
    $("editor-gutter").scrollTop = editor.scrollTop;
  });
  window.addEventListener("resize", () => updateEditorOverflowHint());
  editor.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      runEditorScript();
    }
  });

  $("btn-run-dsl").addEventListener("click", () => runEditorScript());
  $("btn-reset-dsl").addEventListener("click", () => {
    const p = state.presets.find((x) => x.name === state.activePreset);
    if (!p) return;
    $("dsl-editor").value = p.script;
    state.activeScript = p.script;
    state.activeMode = "preset";
    setEditorError("");
    updateLineNumbers();
    buildCurrent({ showErrors: true });
  });

  for (const b of document.querySelectorAll("[data-size]")) {
    b.addEventListener("click", () => setResolution(Number(b.dataset.size)));
  }

  $("seed-input").addEventListener("change", (e) => {
    const v = sanitizeSeedInput(e.target.value);
    if (v !== null) {
      state.seedStr = v;
      buildCurrent({ showErrors: true });
    } else {
      showToast("Seed must be a non-negative integer");
    }
  });

  $("btn-random-seed").addEventListener("click", () => {
    const arr = new Uint32Array(1);
    crypto.getRandomValues(arr);
    state.seedStr = String(arr[0] % 1000000);
    $("seed-input").value = state.seedStr;
    buildCurrent({ showErrors: true });
  });

  $("target-select").addEventListener("change", (e) => {
    state.target = e.target.value;
    $("spec-target").textContent = TARGET_LABELS[state.target] || state.target;
  });

  $("btn-download-zip").addEventListener("click", () => {
    const btn = $("btn-download-zip");
    btn.disabled = true;
    try {
      generateExportZip({ triggerDownload: true });
    } finally {
      btn.disabled = false;
    }
  });

  for (const b of document.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => setViewMode(b.dataset.view));
  }
  for (const t of document.querySelectorAll("[data-view-target]")) {
    t.addEventListener("click", () => setViewMode(t.dataset.viewTarget));
  }
  for (const b of document.querySelectorAll("[data-geo]")) {
    b.addEventListener("click", () => setGeoMode(b.dataset.geo));
  }
  for (const b of document.querySelectorAll("[data-rig]")) {
    b.addEventListener("click", () => setRigMode(b.dataset.rig));
  }

  $("btn-displace").addEventListener("click", (e) => {
    state.displace = !state.displace;
    e.currentTarget.classList.toggle("is-active", state.displace);
    e.currentTarget.setAttribute("aria-pressed", String(state.displace));
    state.viewport.setDisplace(state.displace);
  });

  $("btn-turntable").addEventListener("click", (e) => {
    state.turntable = !state.turntable;
    e.currentTarget.classList.toggle("is-active", state.turntable);
    e.currentTarget.setAttribute("aria-pressed", String(state.turntable));
    state.viewport.setTurntable(state.turntable);
  });
}

// ── Read-Only Inspection Hook for Automated Smoke Testing ───────────────────

function installInspectionHook() {
  Object.defineProperty(window, "__MATFORGE_STUDIO__", {
    configurable: false,
    enumerable: false,
    value: {
      getState: () => ({
        ready: state.ready,
        version: state.version,
        wasmBytes: state.wasmBytes,
        presetCount: state.presets.length,
        activePreset: state.activePreset,
        activeMode: state.activeMode,
        activeSlug: state.activeSlug,
        size: state.size,
        seedStr: state.seedStr,
        target: state.target,
        view: state.view,
        geo: state.geo,
        rig: state.rig,
        lastBuildMs: state.lastBuildMs,
        verdict: state.lastVerdict,
        errorCount: state.errorCount,
        lastError: state.lastError,
        glError: state.viewport ? state.viewport.getError() : -1,
        lastZipInfo: state.lastZipInfo,
      }),
      selectPreset,
      switchTab,
      setViewMode,
      setGeoMode,
      setRigMode,
      setResolution,
      runEditorScript,
      generateExportZip: (opts) => generateExportZip(opts),
    },
  });
}

// ── Bootstrap ───────────────────────────────────────────────────────────────

async function init() {
  bindEvents();
  installInspectionHook();

  try {
    state.viewport = new PbrViewport($("gl-canvas"));
  } catch (err) {
    $("gl-fallback").hidden = false;
    $("wasm-status").classList.add("is-error");
    state.errorCount += 1;
    state.lastError = String(err);
    return;
  }

  try {
    state.api = await loadWasm();
    state.api.mf_version();
    state.version = dec.decode(readResultBytes());
    $("brand-version").textContent = `v${state.version}`;

    state.api.mf_presets_json();
    state.presets = JSON.parse(dec.decode(readResultBytes()));
    renderPresetList();

    $("wasm-status").classList.add("is-ready");
    $("wasm-status").querySelector(".status-label").textContent = `WASM · ${(state.wasmBytes / 1024).toFixed(0)} KiB`;

    selectPreset(DEFAULT_PRESET);
    state.ready = true;
  } catch (err) {
    state.errorCount += 1;
    state.lastError = String(err);
    $("wasm-status").classList.add("is-error");
    $("wasm-status").querySelector(".status-label").textContent = "WASM ERR";
    setEditorError(String(err));
    console.error("matforge init failed:", err);
  }
}

init();

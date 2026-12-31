#!/usr/bin/env node
// End-to-end Node WebAssembly.instantiate smoke & parity verification for matforge.wasm (M2-A3).
// Checks: zero WASI imports, < 400 KiB size, every exported C-ABI symbol, all 4 targets,
// lossless u64 seed strings, hostile DSL error return 2, and byte-identical PNG parity vs native.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const wasmPath = join(repoRoot, "dist", "matforge.wasm");
const nativeBin = join(repoRoot, "target", "release", "matforge");
const MAX_WASM_BYTES = 400 * 1024;
const enc = new TextEncoder();
const dec = new TextDecoder();

const wasmBytes = readFileSync(wasmPath);
const wasmSize = statSync(wasmPath).size;
assert.ok(wasmSize > 0 && wasmSize <= MAX_WASM_BYTES, `wasm size ${wasmSize} exceeds ${MAX_WASM_BYTES}`);

const mod = await WebAssembly.compile(wasmBytes);
const imports = WebAssembly.Module.imports(mod);
assert.equal(imports.length, 0, `expected 0 imports (zero WASI), got ${JSON.stringify(imports)}`);

const { exports: api } = await WebAssembly.instantiate(mod, {});
const requiredExports = [
  "memory",
  "mf_alloc",
  "mf_free",
  "mf_result_ptr",
  "mf_result_len",
  "mf_error_ptr",
  "mf_error_len",
  "mf_version",
  "mf_spec",
  "mf_presets_json",
  "mf_build_pack",
  "mf_build_raw_rgba",
  "mf_check_pack",
  "mf_render_gallery_pack",
];
for (const name of requiredExports) {
  assert.ok(name in api, `missing export ${name}`);
}

function readResultBytes() {
  const ptr = api.mf_result_ptr() >>> 0;
  const len = api.mf_result_len() >>> 0;
  return new Uint8Array(api.memory.buffer.slice(ptr, ptr + len));
}

function readErrorText() {
  const ptr = api.mf_error_ptr() >>> 0;
  const len = api.mf_error_len() >>> 0;
  return dec.decode(new Uint8Array(api.memory.buffer.slice(ptr, ptr + len)));
}

function callWithBytes(fn, bytes) {
  const len = bytes.byteLength;
  const ptr = len > 0 ? api.mf_alloc(len) >>> 0 : 0;
  if (len > 0) {
    new Uint8Array(api.memory.buffer, ptr, len).set(bytes);
  }
  try {
    return fn(ptr, len);
  } finally {
    if (len > 0) {
      api.mf_free(ptr, len);
    }
  }
}

function callWithJson(fn, obj) {
  return callWithBytes(fn, enc.encode(JSON.stringify(obj)));
}

function decodePack(buf) {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let pos = 0;
  const specLen = dv.getUint32(pos, true);
  pos += 4;
  const specBytes = buf.subarray(pos, pos + specLen);
  pos += specLen;
  const fileCount = dv.getUint32(pos, true);
  pos += 4;
  const files = new Map();
  for (let i = 0; i < fileCount; i++) {
    const nameLen = dv.getUint32(pos, true);
    pos += 4;
    const name = dec.decode(buf.subarray(pos, pos + nameLen));
    pos += nameLen;
    const dataLen = dv.getUint32(pos, true);
    pos += 4;
    const data = buf.subarray(pos, pos + dataLen);
    pos += dataLen;
    files.set(name, data);
  }
  assert.equal(pos, buf.byteLength, "trailing bytes in pack buffer");
  return { specBytes, specText: dec.decode(specBytes), files };
}

function encodePack(specBytes, fileEntries) {
  let total = 4 + specBytes.byteLength + 4;
  for (const [name, data] of fileEntries) {
    total += 4 + enc.encode(name).byteLength + 4 + data.byteLength;
  }
  const out = new Uint8Array(total);
  const dv = new DataView(out.buffer);
  let pos = 0;
  dv.setUint32(pos, specBytes.byteLength, true);
  pos += 4;
  out.set(specBytes, pos);
  pos += specBytes.byteLength;
  dv.setUint32(pos, fileEntries.length, true);
  pos += 4;
  for (const [name, data] of fileEntries) {
    const nb = enc.encode(name);
    dv.setUint32(pos, nb.byteLength, true);
    pos += 4;
    out.set(nb, pos);
    pos += nb.byteLength;
    dv.setUint32(pos, data.byteLength, true);
    pos += 4;
    out.set(data, pos);
    pos += data.byteLength;
  }
  return out;
}

// 1. mf_version, mf_spec, mf_presets_json
assert.equal(api.mf_version(), 0);
const version = dec.decode(readResultBytes());
assert.match(version, /^\d+\.\d+\.\d+$/);

assert.equal(api.mf_spec(), 0);
const specText = dec.decode(readResultBytes());
assert.ok(specText.includes("matforge DSL v1"), "spec missing header");

assert.equal(api.mf_presets_json(), 0);
const presets = JSON.parse(dec.decode(readResultBytes()));
assert.equal(presets.length, 12, `expected 12 presets, got ${presets.length}`);
for (const p of presets) {
  assert.ok(p.name && p.surface && p.description && p.script);
}

// 2. Build all 4 targets in WASM and verify byte-identical PNG parity vs native release binary
const tmpRoot = mkdtempSync(join(tmpdir(), "matforge-wasm-smoke-"));
try {
  const preset = "patinated_bronze";
  const size = 256;
  const seedStr = "18446744073709551615"; // u64::MAX

  for (const target of ["ue5", "unity", "godot", "gltf"]) {
    const wasmRc = callWithJson(api.mf_build_pack, {
      preset,
      size,
      seed: seedStr,
      target,
      render: false,
    });
    assert.equal(wasmRc, 0, `mf_build_pack(${target}) returned ${wasmRc}: ${readErrorText()}`);
    const packBytes = readResultBytes();
    const pack = decodePack(packBytes);
    assert.ok(
      pack.specText.includes(`"seed": ${seedStr}`),
      `lossless u64 seed mismatch in ${target} spec`
    );
    const spec = JSON.parse(pack.specText);
    assert.equal(spec.target, target);
    assert.equal(spec.verdict, "PASS");
    const expectedNormal = target === "ue5" ? "dx" : "gl";
    assert.equal(spec.normalConvention, expectedNormal);

    // Run native binary with exact same args
    const outDir = join(tmpRoot, target);
    const nres = spawnSync(
      nativeBin,
      [
        "build",
        "--preset",
        preset,
        "--size",
        String(size),
        "--seed",
        seedStr,
        "--target",
        target,
        "--no-render",
        "--out",
        outDir,
      ],
      { shell: false, encoding: "utf8" }
    );
    assert.equal(nres.status, 0, `native build(${target}) failed: ${nres.stderr}`);

    // Byte-identical comparison on albedo, normal, height (plus target-specific packed maps & assets)
    for (const key of ["albedo", "normal", "height"]) {
      const fname = spec.outputs[key];
      const wasmPng = pack.files.get(fname);
      assert.ok(wasmPng, `missing ${fname} in WASM ${target} pack`);
      const nativePng = readFileSync(join(outDir, fname));
      assert.ok(
        Buffer.from(wasmPng).equals(nativePng),
        `PNG mismatch between WASM and native for ${target}/${fname}`
      );
    }

    if (target === "unity") {
      const mmName = spec.outputs.maskMap;
      assert.ok(pack.files.has(mmName), "missing unity maskmap");
      assert.ok(Buffer.from(pack.files.get(mmName)).equals(readFileSync(join(outDir, mmName))));
    } else if (target === "godot") {
      const tresName = spec.outputs.godotMaterial;
      const tres = dec.decode(pack.files.get(tresName));
      assert.ok(tres.includes("StandardMaterial3D") && tres.includes("format=3"));
      assert.ok(Buffer.from(pack.files.get(tresName)).equals(readFileSync(join(outDir, tresName))));
    } else if (target === "gltf") {
      const glbName = spec.outputs.glb;
      const glb = pack.files.get(glbName);
      const gdv = new DataView(glb.buffer, glb.byteOffset, glb.byteLength);
      assert.equal(gdv.getUint32(0, true), 0x46546c67, "bad GLB magic");
      assert.equal(gdv.getUint32(4, true), 2, "bad GLB version");
      assert.equal(gdv.getUint32(8, true), glb.byteLength, "GLB byteLength mismatch");
      assert.ok(Buffer.from(glb).equals(readFileSync(join(outDir, glbName))));
    }

    // Check pack round-trip in WASM (PASS)
    const checkEntries = Array.from(pack.files.entries()).filter(
      ([k]) => k !== "material-spec.json"
    );
    const checkBuf = encodePack(pack.specBytes, checkEntries);
    const chkRc = callWithBytes(api.mf_check_pack, checkBuf);
    assert.equal(chkRc, 0, `mf_check_pack(${target}) failed: ${readErrorText()}`);
    const chkJson = JSON.parse(dec.decode(readResultBytes()));
    assert.equal(chkJson.verdict, "PASS");
    assert.equal(chkJson.target, target);
    assert.equal(chkJson.matchesSavedSpec, true);
  }

  // 3. mf_build_raw_rgba fast path
  const rawRc = callWithJson(api.mf_build_raw_rgba, {
    preset: "patinated_bronze",
    size: 64,
    seed: 512,
    normal: "gl",
  });
  assert.equal(rawRc, 0, `mf_build_raw_rgba failed: ${readErrorText()}`);
  const rawBuf = readResultBytes();
  const rdv = new DataView(rawBuf.buffer, rawBuf.byteOffset, rawBuf.byteLength);
  const rawSpecLen = rdv.getUint32(0, true);
  const rawW = rdv.getUint32(4 + rawSpecLen, true);
  const rawH = rdv.getUint32(4 + rawSpecLen + 4, true);
  assert.equal(rawW, 64);
  assert.equal(rawH, 64);
  const expectedRawLen = 4 + rawSpecLen + 8 + 64 * 64 * 4 * 3 + 64 * 64;
  assert.equal(rawBuf.byteLength, expectedRawLen, "raw rgba payload size mismatch");

  // 4. mf_check_pack FAIL path (flat roughness + dark dielectric albedo)
  const failScript = `material "bad_flat" {
  size: 64
  tiling_cm: 100
  surface: stone
  seed: 1
}
layer base = fbm(scale: 2.0, octaves: 2, warp: 0.0) {
  ramp("#050505", "#080808")
  rough: 0.5
  metal: 0.0
}`;
  const failBuildRc = callWithJson(api.mf_build_pack, {
    script: failScript,
    target: "ue5",
    render: false,
  });
  assert.equal(failBuildRc, 1, `expected gate FAIL (1), got ${failBuildRc}`);
  const failPack = decodePack(readResultBytes());
  const failCheckRc = callWithBytes(
    api.mf_check_pack,
    encodePack(
      failPack.specBytes,
      Array.from(failPack.files.entries()).filter(([k]) => k !== "material-spec.json")
    )
  );
  assert.equal(failCheckRc, 1, `expected mf_check_pack FAIL (1), got ${failCheckRc}`);

  // 5. mf_render_gallery_pack (at 512px all 12 presets pass all 4 PBR gates!)
  const galRc = callWithJson(api.mf_render_gallery_pack, { size: 512 });
  assert.equal(galRc, 0, `mf_render_gallery_pack failed: ${readErrorText()}`);
  const galPack = decodePack(readResultBytes());
  const galSpec = JSON.parse(galPack.specText);
  assert.equal(galSpec.verdict, "PASS");
  assert.equal(galSpec.presets.length, 12);
  const galPng = galPack.files.get("gallery-12.png");
  assert.ok(galPng && galPng.byteLength > 1000);
  // Verify PNG signature
  assert.deepEqual(Array.from(galPng.subarray(0, 8)), [137, 80, 78, 71, 13, 10, 26, 10]);

  // 6. Error handling (return code 2 + non-empty error buffer)
  const badCases = [
    ["hostile DSL", { script: "material \"x\" { size: 999999 }" }],
    ["invalid target", { preset: "wet_karst_cliff", target: "unreal99" }],
    ["negative seed string", { preset: "wet_karst_cliff", seed: "-1" }],
    ["float seed string", { preset: "wet_karst_cliff", seed: "42.5" }],
    ["overflow u64 seed string", { preset: "wet_karst_cliff", seed: "18446744073709551616" }],
    ["bad normal", { preset: "wet_karst_cliff", normal: "vulkan" }],
    ["bad size", { preset: "wet_karst_cliff", size: 300 }],
    ["32-bit truncated size", { preset: "wet_karst_cliff", size: 4294967808 }],
  ];
  for (const [label, req] of badCases) {
    const rc = callWithJson(api.mf_build_pack, req);
    assert.equal(rc, 2, `expected return 2 for ${label}, got ${rc}`);
    assert.ok(readErrorText().length > 0, `expected error message for ${label}`);
  }
  const rawTruncRc = callWithJson(api.mf_build_raw_rgba, {
    preset: "wet_karst_cliff",
    size: 4294967808,
  });
  assert.equal(rawTruncRc, 2, `expected return 2 for mf_build_raw_rgba 32-bit truncated size, got ${rawTruncRc}`);
  assert.ok(readErrorText().length > 0, "expected error message for mf_build_raw_rgba truncated size");
  const galTruncRc = callWithJson(api.mf_render_gallery_pack, { size: 4294967808 });
  assert.equal(galTruncRc, 2, `expected return 2 for mf_render_gallery_pack 32-bit truncated size, got ${galTruncRc}`);
  assert.ok(readErrorText().length > 0, "expected error message for mf_render_gallery_pack truncated size");
  const badCheck = callWithBytes(api.mf_check_pack, new Uint8Array([1, 2, 3]));
  assert.equal(badCheck, 2, "expected return 2 for truncated check pack");

  console.log(
    `WASM ABI smoke PASS: matforge ${version}, ${wasmSize} bytes (${(wasmSize / 1024).toFixed(2)} KiB), 0 imports, 4 targets byte-identical to native, gallery PASS, error checks PASS`
  );
} finally {
  rmSync(tmpRoot, { recursive: true, force: true });
}

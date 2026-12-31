// Zero-dependency Node.js wrapper for dist/matforge.wasm (zero WASI imports).

import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const MAX_SCRIPT_BYTES = 256 * 1024;
export const MAX_U64 = 18446744073709551615n;
export const VALID_SIZES = new Set([64, 128, 256, 512, 1024, 2048, 4096]);
export const VALID_TARGETS = new Set(["ue5", "unity", "godot", "gltf"]);
export const VALID_NORMALS = new Set(["dx", "gl"]);

const REQUIRED_EXPORTS = [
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

const DEFAULT_WASM_PATH = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "dist",
  "matforge.wasm"
);

const enc = new TextEncoder();
const dec = new TextDecoder("utf-8", { fatal: true });

export function validateSeedString(value) {
  if (typeof value === "bigint") {
    if (value < 0n || value > MAX_U64) {
      throw new Error(`invalid seed '${value.toString()}' (out of u64 range)`);
    }
    return value.toString();
  }
  if (typeof value === "number") {
    if (!Number.isInteger(value) || value < 0 || !Number.isSafeInteger(value)) {
      throw new Error(
        `invalid seed '${String(value)}' (pass large u64 seeds as decimal strings to avoid precision loss)`
      );
    }
    return String(value);
  }
  if (typeof value === "string") {
    if (!/^[0-9]+$/.test(value)) {
      throw new Error(`invalid seed '${value}' (expected non-negative u64 decimal)`);
    }
    const parsed = BigInt(value);
    if (parsed > MAX_U64) {
      throw new Error(`invalid seed '${value}' (out of u64 range)`);
    }
    return parsed.toString();
  }
  throw new Error("seed must be a non-negative u64 decimal string or safe integer");
}

export function extractRawSeed(specText) {
  const m = /"seed"\s*:\s*([0-9]+)/.exec(specText);
  return m ? m[1] : null;
}

export function decodePack(bytes) {
  if (!(bytes instanceof Uint8Array)) {
    throw new Error("pack buffer must be a Uint8Array");
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let pos = 0;

  const readU32 = () => {
    if (pos + 4 > bytes.byteLength) {
      throw new Error("truncated WASM pack buffer");
    }
    const v = dv.getUint32(pos, true);
    pos += 4;
    return v;
  };
  const readSlice = (len) => {
    if (len > bytes.byteLength - pos) {
      throw new Error("truncated WASM pack buffer");
    }
    const s = bytes.slice(pos, pos + len);
    pos += len;
    return s;
  };

  const specLen = readU32();
  const specBytes = readSlice(specLen);
  const specText = dec.decode(specBytes);
  const fileCount = readU32();
  if (fileCount > 64) {
    throw new Error(`invalid pack file count ${fileCount} (max 64)`);
  }

  const files = [];
  for (let i = 0; i < fileCount; i++) {
    const nameLen = readU32();
    const nameBytes = readSlice(nameLen);
    const name = dec.decode(nameBytes);
    const dataLen = readU32();
    const data = readSlice(dataLen);
    files.push({ name, data });
  }

  if (pos !== bytes.byteLength) {
    throw new Error("trailing bytes in WASM pack buffer");
  }

  return { specBytes, specText, files };
}

export function encodePack(specBytes, fileEntries) {
  if (!(specBytes instanceof Uint8Array)) {
    throw new Error("specBytes must be a Uint8Array");
  }
  let total = 4 + specBytes.byteLength + 4;
  const encodedNames = [];
  for (const [name, data] of fileEntries) {
    if (typeof name !== "string" || !(data instanceof Uint8Array)) {
      throw new Error("invalid pack file entry");
    }
    const nb = enc.encode(name);
    encodedNames.push([nb, data]);
    total += 4 + nb.byteLength + 4 + data.byteLength;
  }

  const out = new Uint8Array(total);
  const dv = new DataView(out.buffer);
  let pos = 0;
  dv.setUint32(pos, specBytes.byteLength, true);
  pos += 4;
  out.set(specBytes, pos);
  pos += specBytes.byteLength;
  dv.setUint32(pos, encodedNames.length, true);
  pos += 4;
  for (const [nb, data] of encodedNames) {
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

export function decodeRawRgba(bytes) {
  if (!(bytes instanceof Uint8Array) || bytes.byteLength < 12) {
    throw new Error("truncated raw RGBA buffer");
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let pos = 0;
  const specLen = dv.getUint32(pos, true);
  pos += 4;
  if (specLen > bytes.byteLength - pos) {
    throw new Error("truncated raw RGBA spec header");
  }
  const specBytes = bytes.slice(pos, pos + specLen);
  pos += specLen;
  if (pos + 8 > bytes.byteLength) {
    throw new Error("truncated raw RGBA dimensions");
  }
  const width = dv.getUint32(pos, true);
  const height = dv.getUint32(pos + 4, true);
  pos += 8;

  const pixels = width * height;
  const expected = pixels * 4 * 3 + pixels;
  if (bytes.byteLength - pos !== expected) {
    throw new Error("raw RGBA payload size mismatch");
  }

  const rgbaLen = pixels * 4;
  const albedoRgba = bytes.slice(pos, pos + rgbaLen);
  pos += rgbaLen;
  const normalRgba = bytes.slice(pos, pos + rgbaLen);
  pos += rgbaLen;
  const ormRgba = bytes.slice(pos, pos + rgbaLen);
  pos += rgbaLen;
  const heightR8 = bytes.slice(pos, pos + pixels);

  return {
    specBytes,
    specText: dec.decode(specBytes),
    width,
    height,
    albedoRgba,
    normalRgba,
    ormRgba,
    heightR8,
  };
}

function normalizeBuildRequest(req) {
  if (!req || typeof req !== "object" || Array.isArray(req)) {
    throw new Error("build request must be an object");
  }
  const out = {};
  if (req.preset !== undefined && req.preset !== null) {
    out.preset = req.preset;
  }
  if (req.script !== undefined && req.script !== null) {
    out.script = req.script;
  }
  if (req.size !== undefined && req.size !== null) {
    out.size = req.size;
  }
  if (req.seed !== undefined && req.seed !== null) {
    out.seed = validateSeedString(req.seed);
  }
  if (req.target !== undefined && req.target !== null) {
    out.target = req.target;
  }
  if (req.normal !== undefined && req.normal !== null) {
    out.normal = req.normal;
  }
  if (req.render !== undefined && req.render !== null) {
    out.render = req.render;
  }
  return out;
}

export async function loadWasmRuntime(options = {}) {
  const wasmPath = options.wasmPath ? resolve(options.wasmPath) : DEFAULT_WASM_PATH;
  const wasmBytes = options.wasmBytes ?? readFileSync(wasmPath);
  const wasmSize = wasmBytes.byteLength;

  const mod = await WebAssembly.compile(wasmBytes);
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    throw new Error(
      `matforge.wasm must have 0 imports (zero WASI), found ${imports.length}`
    );
  }

  const { exports: api } = await WebAssembly.instantiate(mod, {});
  for (const name of REQUIRED_EXPORTS) {
    if (!(name in api)) {
      throw new Error(`matforge.wasm missing required export '${name}'`);
    }
  }

  const readResultBytes = () => {
    const ptr = api.mf_result_ptr() >>> 0;
    const len = api.mf_result_len() >>> 0;
    return new Uint8Array(api.memory.buffer.slice(ptr, ptr + len));
  };

  const readErrorText = () => {
    const ptr = api.mf_error_ptr() >>> 0;
    const len = api.mf_error_len() >>> 0;
    const buf = new Uint8Array(api.memory.buffer.slice(ptr, ptr + len));
    return dec.decode(buf);
  };

  const callWithBytes = (fn, bytes) => {
    const len = bytes.byteLength;
    const ptr = len > 0 ? api.mf_alloc(len) >>> 0 : 0;
    if (len > 0) {
      if (ptr === 0) {
        throw new Error("WASM mf_alloc failed");
      }
      new Uint8Array(api.memory.buffer, ptr, len).set(bytes);
    }
    try {
      return fn(ptr, len);
    } finally {
      if (len > 0) {
        api.mf_free(ptr, len);
      }
    }
  };

  const callWithJson = (fn, obj) => callWithBytes(fn, enc.encode(JSON.stringify(obj)));

  return {
    wasmPath,
    wasmSize,

    version() {
      const code = api.mf_version();
      if (code !== 0) {
        throw new Error(readErrorText() || `mf_version failed (${code})`);
      }
      return dec.decode(readResultBytes());
    },

    spec() {
      const code = api.mf_spec();
      if (code !== 0) {
        throw new Error(readErrorText() || `mf_spec failed (${code})`);
      }
      return dec.decode(readResultBytes());
    },

    presets() {
      const code = api.mf_presets_json();
      if (code !== 0) {
        throw new Error(readErrorText() || `mf_presets_json failed (${code})`);
      }
      return JSON.parse(dec.decode(readResultBytes()));
    },

    buildPack(req) {
      let normalized;
      try {
        normalized = normalizeBuildRequest(req);
      } catch (err) {
        return {
          code: 2,
          specBytes: new Uint8Array(0),
          specText: "",
          files: [],
          error: err instanceof Error ? err.message : String(err),
        };
      }
      const code = callWithJson(api.mf_build_pack, normalized);
      if (code !== 0 && code !== 1) {
        return {
          code: 2,
          specBytes: new Uint8Array(0),
          specText: "",
          files: [],
          error: readErrorText() || `mf_build_pack failed (${code})`,
        };
      }
      const pack = decodePack(readResultBytes());
      return { code, ...pack, error: "" };
    },

    buildRawRgba(req) {
      let normalized;
      try {
        normalized = normalizeBuildRequest(req);
      } catch (err) {
        return {
          code: 2,
          error: err instanceof Error ? err.message : String(err),
        };
      }
      const code = callWithJson(api.mf_build_raw_rgba, normalized);
      if (code !== 0 && code !== 1) {
        return {
          code: 2,
          error: readErrorText() || `mf_build_raw_rgba failed (${code})`,
        };
      }
      const decoded = decodeRawRgba(readResultBytes());
      return { code, ...decoded, error: "" };
    },

    checkPack(specBytes, fileEntries) {
      const payload = encodePack(specBytes, fileEntries);
      const code = callWithBytes(api.mf_check_pack, payload);
      if (code !== 0 && code !== 1) {
        return {
          code: 2,
          reportText: "",
          error: readErrorText() || `mf_check_pack failed (${code})`,
        };
      }
      return {
        code,
        reportText: dec.decode(readResultBytes()),
        error: "",
      };
    },

    renderGalleryPack(req = {}) {
      const payload = {};
      if (req && req.size !== undefined && req.size !== null) {
        payload.size = req.size;
      }
      const code = callWithJson(api.mf_render_gallery_pack, payload);
      if (code !== 0 && code !== 1) {
        return {
          code: 2,
          specBytes: new Uint8Array(0),
          specText: "",
          files: [],
          error: readErrorText() || `mf_render_gallery_pack failed (${code})`,
        };
      }
      const pack = decodePack(readResultBytes());
      return { code, ...pack, error: "" };
    },
  };
}

export function resolveDefaultWasmPath() {
  return join(dirname(fileURLToPath(import.meta.url)), "..", "dist", "matforge.wasm");
}

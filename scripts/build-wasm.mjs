#!/usr/bin/env node
// Zero-dependency WASM build script for matforge (wasm32-unknown-unknown).
// Compiles target/wasm32-unknown-unknown/release/matforge.wasm -> dist/matforge.wasm
// and verifies zero WASI imports and binary size budget (< 400 KB).

import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const MAX_WASM_BYTES = 400 * 1024;
const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const srcWasm = join(repoRoot, "target", "wasm32-unknown-unknown", "release", "matforge.wasm");
const distDir = join(repoRoot, "dist");
const outWasm = join(distDir, "matforge.wasm");

const res = spawnSync(
  "cargo",
  ["build", "--lib", "--release", "--target", "wasm32-unknown-unknown"],
  {
    cwd: repoRoot,
    stdio: "inherit",
    shell: false,
  }
);

if (res.error) {
  console.error(`failed to spawn cargo: ${res.error.message}`);
  process.exit(2);
}
if (res.status !== 0) {
  process.exit(res.status ?? 2);
}

mkdirSync(distDir, { recursive: true });
copyFileSync(srcWasm, outWasm);

const bytes = readFileSync(outWasm);
const size = statSync(outWasm).size;
const mod = await WebAssembly.compile(bytes);
const imports = WebAssembly.Module.imports(mod);
const exports = WebAssembly.Module.exports(mod).map((e) => e.name);

console.log(`dist/matforge.wasm: ${size} bytes (${(size / 1024).toFixed(2)} KiB)`);
console.log(`imports (${imports.length}): ${JSON.stringify(imports)}`);
console.log(`exports (${exports.length}): ${exports.join(", ")}`);

if (imports.length !== 0) {
  console.error(`ERROR: expected 0 imports (zero WASI), found ${imports.length}`);
  process.exit(1);
}
if (size > MAX_WASM_BYTES) {
  console.error(`ERROR: dist/matforge.wasm (${size} bytes) exceeds 400 KiB budget (${MAX_WASM_BYTES} bytes)`);
  process.exit(1);
}

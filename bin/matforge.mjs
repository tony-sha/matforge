#!/usr/bin/env node
// Zero-dependency Node.js CLI for matforge powered by dist/matforge.wasm.

import { performance } from "node:perf_hooks";
import { serveStdio } from "../js/mcp-server.mjs";
import {
  ensureSafeDir,
  readCheckPackFromDir,
  readTextFileSafe,
  safeWriteFile,
  scrubHostPaths,
  validateNoSymlinkOrTraversal,
} from "../js/path-guard.mjs";
import {
  MAX_SCRIPT_BYTES,
  VALID_NORMALS,
  VALID_SIZES,
  VALID_TARGETS,
  extractRawSeed,
  loadWasmRuntime,
  validateSeedString,
} from "../js/wasm-runtime.mjs";

function writeOut(text) {
  process.stdout.write(text);
}

function writeErr(text) {
  process.stderr.write(scrubHostPaths(text));
}

function printHelp(version) {
  writeOut(
    `matforge ${version} — Zero-dependency procedural PBR material engine (WASM)

USAGE:
  matforge --version
  matforge spec
  matforge presets [--json]
  matforge build (<file.mf> | --preset <name>) --out <dir> [--size 64..4096] [--seed <u64>] [--target ue5|unity|godot|gltf] [--normal|--normal-convention dx|gl] [--no-render] [--json]
  matforge check --dir <outDir> [--json]
  matforge gallery --out <dir> [--size 64..512] [--json]
  matforge mcp [--root <dir>]

EXIT CODES:
  0  PASS
  1  PBR gate check FAIL
  2  usage / parse / symlink error
`
  );
}

function parseStrictSize(raw) {
  if (!/^[0-9]+$/.test(raw)) {
    return null;
  }
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || !VALID_SIZES.has(n)) {
    return null;
  }
  return n;
}

function cmdPresets(args, wasm) {
  let asJson = false;
  for (const a of args) {
    if (a === "--json") {
      asJson = true;
    } else {
      writeErr(`error: unknown option '${a}'\n`);
      return 2;
    }
  }
  const presets = wasm.presets();
  if (asJson) {
    const compact = presets.map((p) => ({
      name: p.name,
      surface: p.surface,
      description: p.description,
    }));
    writeOut(JSON.stringify(compact, null, 2) + "\n");
  } else {
    for (const p of presets) {
      writeOut(`${p.name.padEnd(24)} ${p.surface.padEnd(10)} ${p.description}\n`);
    }
  }
  return 0;
}

function cmdBuild(args, wasm) {
  let scriptPath = null;
  let presetName = null;
  let outDir = null;
  let sizeOverride = null;
  let seedOverride = null;
  let normalOverride = null;
  let target = "ue5";
  let doRender = true;
  let asJson = false;

  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--preset") {
      i++;
      if (i >= args.length) {
        writeErr("error: --preset requires a value\n");
        return 2;
      }
      presetName = args[i];
    } else if (a === "--out" || a === "-o") {
      i++;
      if (i >= args.length) {
        writeErr("error: --out requires a directory\n");
        return 2;
      }
      outDir = args[i];
    } else if (a === "--size") {
      i++;
      if (i >= args.length) {
        writeErr("error: --size requires a number\n");
        return 2;
      }
      const s = parseStrictSize(args[i]);
      if (s === null) {
        writeErr(
          `error: invalid --size '${args[i]}' (must be power-of-2: 64, 128, 256, 512, 1024, 2048, or 4096)\n`
        );
        return 2;
      }
      sizeOverride = s;
    } else if (a === "--seed") {
      i++;
      if (i >= args.length) {
        writeErr("error: --seed requires a u64\n");
        return 2;
      }
      try {
        seedOverride = validateSeedString(args[i]);
      } catch (err) {
        writeErr(`error: ${err.message}\n`);
        return 2;
      }
    } else if (a === "--normal" || a === "--normal-convention") {
      i++;
      if (i >= args.length) {
        writeErr("error: --normal requires dx or gl\n");
        return 2;
      }
      const norm = args[i].toLowerCase();
      if (!VALID_NORMALS.has(norm)) {
        writeErr(`error: invalid --normal '${args[i]}' (use dx or gl)\n`);
        return 2;
      }
      normalOverride = norm;
    } else if (a === "--target") {
      i++;
      if (i >= args.length) {
        writeErr("error: INVALID_TARGET: --target requires ue5, unity, godot, or gltf\n");
        return 2;
      }
      const t = args[i].toLowerCase();
      if (!VALID_TARGETS.has(t)) {
        writeErr(
          `error: INVALID_TARGET: '${args[i]}' (use ue5, unity, godot, or gltf)\n`
        );
        return 2;
      }
      target = t;
    } else if (a === "--no-render") {
      doRender = false;
    } else if (a === "--json") {
      asJson = true;
    } else if (a.startsWith("-")) {
      writeErr(`error: unknown option '${a}'\n`);
      return 2;
    } else {
      if (scriptPath !== null) {
        writeErr(`error: unexpected extra argument '${a}'\n`);
        return 2;
      }
      scriptPath = a;
    }
  }

  if (outDir === null) {
    writeErr("error: --out <dir> is required\n");
    return 2;
  }

  try {
    validateNoSymlinkOrTraversal(outDir);
  } catch (err) {
    writeErr(`error: ${err.message}\n`);
    return 2;
  }

  if (scriptPath !== null && presetName !== null) {
    writeErr("error: pass either <file.mf> OR --preset <name>, not both\n");
    return 2;
  }
  if (scriptPath === null && presetName === null) {
    writeErr("error: pass either <file.mf> or --preset <name>\n");
    return 2;
  }

  const req = { target, render: doRender };
  if (sizeOverride !== null) {
    req.size = sizeOverride;
  }
  if (seedOverride !== null) {
    req.seed = seedOverride;
  }
  if (normalOverride !== null) {
    req.normal = normalOverride;
  }

  if (scriptPath !== null) {
    try {
      req.script = readTextFileSafe(scriptPath, MAX_SCRIPT_BYTES);
    } catch (err) {
      writeErr(`error: ${err.message}\n`);
      return 2;
    }
  } else {
    req.preset = presetName;
  }

  const t0 = performance.now();
  const built = wasm.buildPack(req);
  const elapsedMs = performance.now() - t0;

  if (built.code === 2) {
    writeErr(`error: ${built.error}\n`);
    return 2;
  }

  try {
    ensureSafeDir(outDir);
    for (const f of built.files) {
      safeWriteFile(outDir, f.name, f.data);
    }
  } catch (err) {
    writeErr(`error: ${err.message}\n`);
    return 2;
  }

  if (asJson) {
    // Emit raw specText from WASM so u64 seeds > 2^53 - 1 are never rounded.
    writeOut(built.specText);
    if (!built.specText.endsWith("\n")) {
      writeOut("\n");
    }
  } else {
    const spec = JSON.parse(built.specText);
    const seedDisplay = extractRawSeed(built.specText) ?? String(spec.seed);
    writeOut(
      `${spec.name}  ${spec.resolution}px  seed=${seedDisplay}  target=${spec.target}  normal=${spec.normalConvention}  time=${elapsedMs.toFixed(1)}ms  verdict=${spec.verdict}\n`
    );
    for (const g of spec.checks) {
      const badge = g.passed ? "PASS" : "FAIL";
      writeOut(
        `  [${badge}] ${g.code.padEnd(24)} ${Number(g.value).toFixed(4).padEnd(10)} (${g.detail})\n`
      );
    }
  }

  return built.code;
}

function cmdCheck(args, wasm) {
  let dir = null;
  let asJson = false;

  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--dir") {
      i++;
      if (i >= args.length) {
        writeErr("error: --dir requires a path\n");
        return 2;
      }
      dir = args[i];
    } else if (a === "--json") {
      asJson = true;
    } else {
      writeErr(`error: unknown option '${a}'\n`);
      return 2;
    }
  }

  if (dir === null) {
    writeErr("error: --dir <outDir> is required\n");
    return 2;
  }

  let pack;
  try {
    pack = readCheckPackFromDir(dir, null);
  } catch (err) {
    writeErr(`error: ${err.message}\n`);
    return 2;
  }

  const checked = wasm.checkPack(pack.specBytes, pack.files);
  if (checked.code === 2) {
    writeErr(`error: ${checked.error}\n`);
    return 2;
  }

  if (asJson) {
    writeOut(checked.reportText);
    if (!checked.reportText.endsWith("\n")) {
      writeOut("\n");
    }
  } else {
    const report = JSON.parse(checked.reportText);
    const saved = report.savedVerdict ?? "NONE";
    writeOut(
      `${report.name}  target=${report.target}  saved=${saved}  live=${report.verdict}  matchesSavedSpec=${report.matchesSavedSpec}\n`
    );
    for (const g of report.checks) {
      const badge = g.passed ? "PASS" : "FAIL";
      writeOut(
        `  [${badge}] ${g.code.padEnd(24)} ${Number(g.value).toFixed(4).padEnd(10)} (${g.detail})\n`
      );
    }
  }

  return checked.code;
}

function cmdGallery(args, wasm) {
  let outDir = null;
  let size = 512;
  let asJson = false;

  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--out" || a === "-o") {
      i++;
      if (i >= args.length) {
        writeErr("error: --out requires a directory\n");
        return 2;
      }
      outDir = args[i];
    } else if (a === "--size") {
      i++;
      if (i >= args.length) {
        writeErr("error: --size requires a number\n");
        return 2;
      }
      const s = parseStrictSize(args[i]);
      if (s === null) {
        writeErr(
          `error: invalid --size '${args[i]}' (must be power-of-2: 64, 128, 256, 512, 1024, 2048, or 4096)\n`
        );
        return 2;
      }
      size = s;
    } else if (a === "--json") {
      asJson = true;
    } else {
      writeErr(`error: unknown option '${a}'\n`);
      return 2;
    }
  }

  if (outDir === null) {
    writeErr("error: --out <dir> is required\n");
    return 2;
  }

  try {
    validateNoSymlinkOrTraversal(outDir);
  } catch (err) {
    writeErr(`error: ${err.message}\n`);
    return 2;
  }

  const gallery = wasm.renderGalleryPack({ size });
  if (gallery.code === 2) {
    writeErr(`error: ${gallery.error}\n`);
    return 2;
  }

  try {
    ensureSafeDir(outDir);
    for (const f of gallery.files) {
      safeWriteFile(outDir, f.name, f.data);
    }
  } catch (err) {
    writeErr(`error: ${err.message}\n`);
    return 2;
  }

  if (asJson) {
    writeOut(gallery.specText);
    if (!gallery.specText.endsWith("\n")) {
      writeOut("\n");
    }
  } else {
    const info = JSON.parse(gallery.specText);
    for (const p of info.presets) {
      const badge = p.verdict === "PASS" ? "PASS" : "FAIL";
      writeOut(
        `  [${badge}] ${p.name.padEnd(24)} seam=${Number(p.maxSeamErr).toFixed(4)} albedo=${Number(p.albedoInRangePct).toFixed(1)}% normal=${Number(p.normalValidPct).toFixed(1)}% roughStd=${Number(p.roughnessStd).toFixed(4)}\n`
      );
    }
    writeOut(`gallery: ${info.presets.length} presets -> ${info.verdict}\n`);
  }

  return gallery.code;
}

async function cmdMcp(args, wasm) {
  let root = ".";
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === "--root") {
      i++;
      if (i >= args.length) {
        writeErr("error: --root requires a directory\n");
        return 2;
      }
      root = args[i];
    } else {
      writeErr(`error: unknown option '${a}'\n`);
      return 2;
    }
  }
  try {
    await serveStdio(root, wasm);
    return 0;
  } catch (err) {
    writeErr(`error: ${err instanceof Error ? err.message : String(err)}\n`);
    return 2;
  }
}

async function main() {
  const args = process.argv.slice(2);
  let wasm;
  try {
    wasm = await loadWasmRuntime();
  } catch (err) {
    writeErr(`error: failed to load matforge.wasm: ${err instanceof Error ? err.message : String(err)}\n`);
    return 2;
  }

  if (args.length === 0 || args[0] === "--help" || args[0] === "-h") {
    printHelp(wasm.version());
    return 0;
  }

  const cmd = args[0];
  const rest = args.slice(1);
  switch (cmd) {
    case "--version":
    case "-V":
    case "version":
      writeOut(`${wasm.version()}\n`);
      return 0;
    case "spec":
      writeOut(wasm.spec());
      return 0;
    case "presets":
      return cmdPresets(rest, wasm);
    case "build":
      return cmdBuild(rest, wasm);
    case "check":
      return cmdCheck(rest, wasm);
    case "gallery":
      return cmdGallery(rest, wasm);
    case "mcp":
      return await cmdMcp(rest, wasm);
    default:
      writeErr(`error: unknown command '${cmd}'\n\n`);
      printHelp(wasm.version());
      return 2;
  }
}

process.exitCode = await main();

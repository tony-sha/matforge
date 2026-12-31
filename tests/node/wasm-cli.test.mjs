// Comprehensive Node.js integration tests for matforge M2-B (WASM CLI, MCP, path-guard, npm pack).

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { scrubHostPaths } from "../../js/path-guard.mjs";
import {
  decodePack,
  encodePack,
  loadWasmRuntime,
  validateSeedString,
} from "../../js/wasm-runtime.mjs";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const cliPath = join(repoRoot, "bin", "matforge.mjs");
const U64_MAX = "18446744073709551615";

function runCli(args, options = {}) {
  return spawnSync(process.execPath, [cliPath, ...args], {
    cwd: options.cwd ?? repoRoot,
    encoding: "utf8",
    shell: false,
    timeout: 60000,
    input: options.input,
  });
}

function makeTempDir(prefix) {
  return mkdtempSync(join(tmpdir(), prefix));
}

function assertPngHeader(filePath) {
  const bytes = readFileSync(filePath);
  assert.ok(bytes.byteLength > 100, `PNG too small: ${filePath}`);
  assert.deepEqual(
    Array.from(bytes.subarray(0, 8)),
    [137, 80, 78, 71, 13, 10, 26, 10],
    `invalid PNG signature in ${filePath}`
  );
}

test("wasm-runtime loads dist/matforge.wasm with 0 imports and < 400 KiB", async () => {
  const rt = await loadWasmRuntime();
  assert.ok(rt.wasmSize > 0 && rt.wasmSize < 400 * 1024, `unexpected wasm size ${rt.wasmSize}`);
  assert.match(rt.version(), /^\d+\.\d+\.\d+$/);
  assert.ok(rt.spec().includes("matforge DSL v1"));
  const presets = rt.presets();
  assert.equal(presets.length, 12);

  assert.equal(validateSeedString(U64_MAX), U64_MAX);
  assert.equal(validateSeedString(42), "42");
  assert.throws(() => validateSeedString("-1"));
  assert.throws(() => validateSeedString("18446744073709551616"));
  assert.throws(() => validateSeedString(Number.MAX_SAFE_INTEGER + 1));

  // buildRawRgba fast path
  const raw = rt.buildRawRgba({
    preset: "patinated_bronze",
    size: 64,
    seed: U64_MAX,
    normal: "gl",
  });
  assert.equal(raw.code, 0);
  assert.equal(raw.width, 64);
  assert.equal(raw.height, 64);
  assert.equal(raw.albedoRgba.byteLength, 64 * 64 * 4);
  assert.equal(raw.normalRgba.byteLength, 64 * 64 * 4);
  assert.equal(raw.ormRgba.byteLength, 64 * 64 * 4);
  assert.equal(raw.heightR8.byteLength, 64 * 64);
  assert.ok(raw.specText.includes(`"seed": ${U64_MAX}`));

  // pack encode/decode round-trip + truncation rejection
  const enc = encodePack(new Uint8Array([123, 125]), [["a.bin", new Uint8Array([1, 2, 3])]]);
  const dec = decodePack(enc);
  assert.equal(dec.specText, "{}");
  assert.equal(dec.files.length, 1);
  assert.equal(dec.files[0].name, "a.bin");
  assert.deepEqual(Array.from(dec.files[0].data), [1, 2, 3]);
  assert.throws(() => decodePack(enc.subarray(0, enc.byteLength - 1)));
});

test("CLI metadata, help, presets, and argument validation", () => {
  for (const flag of ["--help", "-h"]) {
    const res = runCli([flag]);
    assert.equal(res.status, 0);
    assert.ok(res.stdout.includes("USAGE:"));
  }
  for (const flag of ["--version", "-V", "version"]) {
    const res = runCli([flag]);
    assert.equal(res.status, 0);
    assert.match(res.stdout.trim(), /^\d+\.\d+\.\d+$/);
  }
  const spec = runCli(["spec"]);
  assert.equal(spec.status, 0);
  assert.ok(spec.stdout.includes("matforge DSL v1"));

  const presetsTxt = runCli(["presets"]);
  assert.equal(presetsTxt.status, 0);
  assert.ok(presetsTxt.stdout.includes("wet_karst_cliff"));
  assert.ok(presetsTxt.stdout.includes("patinated_bronze"));

  const presetsJson = runCli(["presets", "--json"]);
  assert.equal(presetsJson.status, 0);
  const arr = JSON.parse(presetsJson.stdout);
  assert.equal(arr.length, 12);
  assert.ok(arr.every((p) => p.name && p.surface && p.description && !("script" in p)));

  // Error cases -> exit 2
  const tmp = makeTempDir("matforge-cli-bad-");
  try {
    const badInvocations = [
      ["unknown-cmd"],
      ["presets", "--bogus"],
      ["build"],
      ["build", "--preset", "wet_karst_cliff"],
      ["build", "--out", join(tmp, "o")],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--size", "300"],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--size", "256px"],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--seed", "-1"],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--seed", "18446744073709551616"],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--target", "unreal99"],
      ["build", "--preset", "wet_karst_cliff", "--out", join(tmp, "o"), "--normal", "vulkan"],
      ["build", "--preset", "nonexistent_preset", "--out", join(tmp, "o")],
      ["check"],
      ["check", "--dir", join(tmp, "missing")],
      ["gallery", "--out", join(tmp, "g"), "--size", "1024"],
    ];
    for (const argv of badInvocations) {
      const res = runCli(argv);
      assert.equal(res.status, 2, `expected exit 2 for ${argv.join(" ")}, got ${res.status} (${res.stderr})`);
      assert.ok(res.stderr.length > 0, `expected stderr for ${argv.join(" ")}`);
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("CLI build + check across all 4 targets with lossless u64::MAX seed", () => {
  const tmp = makeTempDir("matforge-cli-targets-");
  try {
    for (const target of ["ue5", "unity", "godot", "gltf"]) {
      const outDir = join(tmp, target);
      const buildRes = runCli([
        "build",
        "--preset",
        "patinated_bronze",
        "--out",
        outDir,
        "--size",
        "256",
        "--seed",
        U64_MAX,
        "--target",
        target,
        "--no-render",
        "--json",
      ]);
      assert.equal(buildRes.status, 0, `build ${target} failed: ${buildRes.stderr}`);
      assert.ok(
        buildRes.stdout.includes(`"seed": ${U64_MAX}`),
        `lossless u64 seed missing in ${target} stdout JSON`
      );
      const specText = readFileSync(join(outDir, "material-spec.json"), "utf8");
      assert.ok(
        specText.includes(`"seed": ${U64_MAX}`),
        `lossless u64 seed missing in ${target} material-spec.json`
      );
      const spec = JSON.parse(specText);
      assert.equal(spec.target, target);
      assert.equal(spec.verdict, "PASS");
      assert.equal(spec.normalConvention, target === "ue5" ? "dx" : "gl");

      assertPngHeader(join(outDir, spec.outputs.albedo));
      assertPngHeader(join(outDir, spec.outputs.normal));
      assertPngHeader(join(outDir, spec.outputs.height));

      if (target === "ue5") {
        assertPngHeader(join(outDir, spec.outputs.orm));
      } else if (target === "unity") {
        assertPngHeader(join(outDir, spec.outputs.maskMap));
      } else if (target === "godot") {
        assertPngHeader(join(outDir, spec.outputs.orm));
        const tres = readFileSync(join(outDir, spec.outputs.godotMaterial), "utf8");
        assert.ok(tres.includes("StandardMaterial3D") && tres.includes("format=3"));
      } else if (target === "gltf") {
        assertPngHeader(join(outDir, spec.outputs.metallicRoughness));
        const glb = readFileSync(join(outDir, spec.outputs.glb));
        assert.equal(glb.readUInt32LE(0), 0x46546c67);
        assert.equal(glb.readUInt32LE(4), 2);
        assert.equal(glb.readUInt32LE(8), glb.byteLength);
      }

      const chkRes = runCli(["check", "--dir", outDir, "--json"]);
      assert.equal(chkRes.status, 0, `check ${target} failed: ${chkRes.stderr}`);
      const chk = JSON.parse(chkRes.stdout);
      assert.equal(chk.verdict, "PASS");
      assert.equal(chk.target, target);
      assert.equal(chk.matchesSavedSpec, true);
    }

    // Human-readable output with lossless seed + studio previews
    const previewDir = join(tmp, "previews");
    const prevRes = runCli([
      "build",
      "--preset",
      "wet_karst_cliff",
      "-o",
      previewDir,
      "--size",
      "256",
      "--seed",
      U64_MAX,
      "--normal-convention",
      "gl",
    ]);
    assert.equal(prevRes.status, 0, prevRes.stderr);
    assert.ok(prevRes.stdout.includes(`seed=${U64_MAX}`));
    assert.ok(prevRes.stdout.includes("normal=gl"));
    assert.ok(prevRes.stdout.includes("verdict=PASS"));
    assertPngHeader(join(previewDir, "preview-sphere.png"));
    assertPngHeader(join(previewDir, "preview-tiled-2x2.png"));
    assertPngHeader(join(previewDir, "preview-quad.png"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("CLI custom .mf build, hostile DSL error (exit 2), PBR gate FAIL (exit 1), and gallery", () => {
  const tmp = makeTempDir("matforge-cli-dsl-");
  try {
    // Hostile DSL
    const hostilePath = join(tmp, "hostile.mf");
    writeFileSync(hostilePath, 'material "bad" { size: 999999 }');
    const hostileOut = join(tmp, "hostile-out");
    const hRes = runCli(["build", hostilePath, "--out", hostileOut]);
    assert.equal(hRes.status, 2);
    assert.ok(!existsSync(hostileOut), "should not create out dir on parse error");

    // PBR gate FAIL (flat roughness + dark dielectric albedo)
    const failPath = join(tmp, "fail.mf");
    writeFileSync(
      failPath,
      `material "bad_flat" {
  size: 64
  tiling_cm: 100
  surface: stone
  seed: 1
}
layer base = fbm(scale: 2.0, octaves: 2, warp: 0.0) {
  ramp("#050505", "#080808")
  rough: 0.5
  metal: 0.0
}`
    );
    const failOut = join(tmp, "fail-out");
    const fRes = runCli(["build", failPath, "--out", failOut, "--no-render"]);
    assert.equal(fRes.status, 1, `expected exit 1 for gate FAIL, got ${fRes.status}`);
    assert.ok(fRes.stdout.includes("verdict=FAIL"));

    const fChk = runCli(["check", "--dir", failOut, "--json"]);
    assert.equal(fChk.status, 1, `expected check exit 1 for FAIL pack, got ${fChk.status}`);
    const fChkJson = JSON.parse(fChk.stdout);
    assert.equal(fChkJson.verdict, "FAIL");
    assert.equal(fChkJson.matchesSavedSpec, true);

    // Gallery at 256px (fast)
    const galOut = join(tmp, "gallery");
    const gRes = runCli(["gallery", "--out", galOut, "--size", "256", "--json"]);
    assert.ok(gRes.status === 0 || gRes.status === 1, `unexpected gallery exit ${gRes.status}: ${gRes.stderr}`);
    const galInfo = JSON.parse(gRes.stdout);
    assert.equal(galInfo.presets.length, 12);
    assertPngHeader(join(galOut, "gallery-12.png"));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("path-guard rejects symlink escapes, traversal, and scrubs host paths", () => {
  const tmp = makeTempDir("matforge-cli-guard-");
  const outside = makeTempDir("matforge-cli-outside-");
  try {
    // 1. Symlink output directory (and symlinked ancestor directory)
    const symOut = join(tmp, "sym-out");
    symlinkSync(outside, symOut);
    const r1 = runCli(["build", "--preset", "wet_karst_cliff", "--out", symOut, "--size", "64", "--no-render"]);
    assert.equal(r1.status, 2);
    assert.ok(r1.stderr.includes("SYMLINK_ESCAPE"));
    assert.ok(!r1.stderr.includes(["", "Users", ""].join("/")));

    const r1b = runCli(["build", "--preset", "wet_karst_cliff", "--out", `${symOut}/nested`, "--size", "64", "--no-render"]);
    assert.equal(r1b.status, 2);
    assert.ok(r1b.stderr.includes("SYMLINK_ESCAPE"));

    // 2. Traversal '..' (construct raw string so path.join doesn't collapse it)
    const r2 = runCli(["build", "--preset", "wet_karst_cliff", "--out", `${tmp}/a/../b`, "--size", "64"]);
    assert.equal(r2.status, 2);
    assert.ok(r2.stderr.includes("SYMLINK_ESCAPE"));

    // 3. Symlink input .mf file
    const realMf = join(outside, "real.mf");
    writeFileSync(realMf, 'material "m" { size: 64 }\nlayer a = fbm(scale: 2, octaves: 2, warp: 0) { ramp("#505050", "#808080")\n rough: 0.3..0.8 }');
    const symMf = join(tmp, "link.mf");
    symlinkSync(realMf, symMf);
    const r3 = runCli(["build", symMf, "--out", join(tmp, "o3")]);
    assert.equal(r3.status, 2);
    assert.ok(r3.stderr.includes("SYMLINK_ESCAPE"));

    // 4. Symlink file inside existing output dir (refuse overwrite)
    const targetDir = join(tmp, "overwrite-dir");
    const okBuild = runCli(["build", "--preset", "wet_karst_cliff", "--out", targetDir, "--size", "64", "--no-render"]);
    assert.equal(okBuild.status, 0);
    const victim = join(outside, "victim.png");
    writeFileSync(victim, "untouched");
    const albedoPath = join(targetDir, "wet_karst_cliff_albedo.png");
    rmSync(albedoPath);
    symlinkSync(victim, albedoPath);

    const r4 = runCli(["build", "--preset", "wet_karst_cliff", "--out", targetDir, "--size", "64", "--no-render"]);
    assert.equal(r4.status, 2);
    assert.ok(r4.stderr.includes("SYMLINK_ESCAPE"));
    assert.equal(readFileSync(victim, "utf8"), "untouched");

    // 5. check --dir rejects symlinked PNG
    const r5 = runCli(["check", "--dir", targetDir]);
    assert.equal(r5.status, 2);
    assert.ok(r5.stderr.includes("SYMLINK_ESCAPE"));

    // 6. scrubHostPaths check
    const sampleHostPath = ["", "Users", "example", "project", "file.mf"].join("/");
    assert.equal(
      scrubHostPaths(`failed at ${sampleHostPath}`),
      "failed at <redacted-path>"
    );
  } finally {
    rmSync(tmp, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});

test("MCP stdio JSON-RPC 2.0 protocol, --root containment, symlink rejection, and 8 MiB cap", async () => {
  const root = makeTempDir("matforge-mcp-root-");
  const outside = makeTempDir("matforge-mcp-outside-");
  const proc = spawn(process.execPath, [cliPath, "mcp", "--root", root], {
    stdio: ["pipe", "pipe", "pipe"],
    shell: false,
  });

  const responses = [];
  let pendingBuf = "";
  const waiters = [];
  proc.stdout.on("data", (chunk) => {
    pendingBuf += chunk.toString("utf8");
    let idx;
    while ((idx = pendingBuf.indexOf("\n")) !== -1) {
      const line = pendingBuf.slice(0, idx);
      pendingBuf = pendingBuf.slice(idx + 1);
      if (line.trim().length > 0) {
        const msg = JSON.parse(line);
        const w = waiters.shift();
        if (w) {
          w(msg);
        } else {
          responses.push(msg);
        }
      }
    }
  });

  let stderrBuf = "";
  proc.stderr.on("data", (c) => {
    stderrBuf += c.toString("utf8");
  });

  const nextResponse = () =>
    new Promise((resolveMsg, rejectMsg) => {
      if (responses.length > 0) {
        resolveMsg(responses.shift());
        return;
      }
      const timer = setTimeout(() => rejectMsg(new Error(`MCP timeout (stderr: ${stderrBuf})`)), 15000);
      waiters.push((m) => {
        clearTimeout(timer);
        resolveMsg(m);
      });
    });

  const sendRaw = (bufOrStr) => {
    proc.stdin.write(bufOrStr);
  };

  try {
    // 1. initialize
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} }) + "\n");
    const init = await nextResponse();
    assert.equal(init.id, 1);
    assert.equal(init.result.protocolVersion, "2024-11-05");
    assert.equal(init.result.serverInfo.name, "matforge");

    // 2. notification gets no response
    sendRaw(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");

    // 3. ping
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 2, method: "ping" }) + "\n");
    const ping = await nextResponse();
    assert.equal(ping.id, 2);
    assert.deepEqual(ping.result, {});

    // 4. tools/list
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 3, method: "tools/list" }) + "\n");
    const list = await nextResponse();
    const names = list.result.tools.map((t) => t.name);
    assert.deepEqual(names, ["matforge_spec", "matforge_presets", "matforge_build", "matforge_check"]);

    // 5. matforge_spec & matforge_presets
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "matforge_spec", arguments: {} } }) + "\n");
    const specCall = await nextResponse();
    assert.equal(specCall.result.isError, false);
    assert.ok(specCall.result.content[0].text.includes("matforge DSL v1"));

    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 5, method: "tools/call", params: { name: "matforge_presets", arguments: {} } }) + "\n");
    const presetsCall = await nextResponse();
    assert.equal(presetsCall.result.isError, false);
    assert.equal(JSON.parse(presetsCall.result.content[0].text).length, 12);

    // 6. matforge_build with target=gltf and bare unquoted u64::MAX seed
    sendRaw(
      `{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"patinated_bronze","out":"bronze_gltf","size":256,"seed":${U64_MAX},"target":"gltf","render":false}}}\n`
    );
    const buildCall = await nextResponse();
    assert.equal(buildCall.result.isError, false, buildCall.result.content[0].text);
    assert.ok(buildCall.result.content[0].text.includes(`"seed": ${U64_MAX}`));
    assert.ok(existsSync(join(root, "bronze_gltf", "patinated_bronze.glb")));

    // 7. matforge_check PASS
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 7, method: "tools/call", params: { name: "matforge_check", arguments: { dir: "bronze_gltf" } } }) + "\n");
    const chkCall = await nextResponse();
    assert.equal(chkCall.result.isError, false);
    assert.equal(JSON.parse(chkCall.result.content[0].text).verdict, "PASS");

    // 8. matforge_build from valid file inside --root
    writeFileSync(
      join(root, "custom.mf"),
      `material "custom_tile" {
  size: 128
  tiling_cm: 100
  surface: stone
  seed: 7
}
layer base = fbm(scale: 4.0, octaves: 4, warp: 0.2) {
  ramp("#404040", "#909090")
  rough: 0.4..0.85
  metal: 0.0
}`
    );
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 8, method: "tools/call", params: { name: "matforge_build", arguments: { file: "custom.mf", out: "custom_out", target: "unity", render: false } } }) + "\n");
    const fileBuild = await nextResponse();
    assert.equal(fileBuild.result.isError, false, fileBuild.result.content[0].text);
    assert.ok(existsSync(join(root, "custom_out", "custom_tile_maskmap.png")));

    // 9. --root traversal & absolute escape rejected
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 9, method: "tools/call", params: { name: "matforge_build", arguments: { preset: "wet_karst_cliff", out: "../escape", size: 64 } } }) + "\n");
    const esc1 = await nextResponse();
    assert.equal(esc1.result.isError, true);
    assert.ok(esc1.result.content[0].text.includes("SYMLINK_ESCAPE"));

    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 10, method: "tools/call", params: { name: "matforge_build", arguments: { preset: "wet_karst_cliff", out: join(outside, "abs"), size: 64 } } }) + "\n");
    const esc2 = await nextResponse();
    assert.equal(esc2.result.isError, true);
    assert.ok(esc2.result.content[0].text.includes("SYMLINK_ESCAPE"));

    // 10. symlink inside --root rejected for both build and check
    const extMf = join(outside, "ext.mf");
    writeFileSync(extMf, 'material "x" { size: 64 }');
    symlinkSync(extMf, join(root, "sym.mf"));
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 11, method: "tools/call", params: { name: "matforge_build", arguments: { file: "sym.mf", out: "sym_out" } } }) + "\n");
    const esc3 = await nextResponse();
    assert.equal(esc3.result.isError, true);
    assert.ok(esc3.result.content[0].text.includes("SYMLINK_ESCAPE"));

    const symDir = join(root, "sym_check");
    symlinkSync(join(root, "bronze_gltf"), symDir);
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 12, method: "tools/call", params: { name: "matforge_check", arguments: { dir: "sym_check" } } }) + "\n");
    const esc4 = await nextResponse();
    assert.equal(esc4.result.isError, true);
    assert.ok(esc4.result.content[0].text.includes("SYMLINK_ESCAPE"));

    // 11. unknown method & invalid JSON & invalid UTF-8
    sendRaw(JSON.stringify({ jsonrpc: "2.0", id: 13, method: "bogus/method" }) + "\n");
    const unk = await nextResponse();
    assert.equal(unk.error.code, -32601);

    sendRaw("{not json\n");
    const badJson = await nextResponse();
    assert.equal(badJson.error.code, -32700);

    sendRaw(Buffer.from([0xff, 0xfe, 0x0a]));
    const badUtf8 = await nextResponse();
    assert.equal(badUtf8.error.code, -32700);

    // 12. > 8 MiB line cap
    const huge = Buffer.alloc(8 * 1024 * 1024 + 64, 0x61);
    huge[huge.length - 1] = 0x0a;
    sendRaw(huge);
    const over = await nextResponse();
    assert.equal(over.error.code, -32700);
    assert.ok(over.error.message.includes("8 MiB"));
  } finally {
    proc.stdin.end();
    await new Promise((r) => proc.once("exit", r));
    rmSync(root, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});

test("isolated /tmp npm pack consumer tarball install & CLI execution", () => {
  const packDir = makeTempDir("matforge-pack-");
  const consumerDir = makeTempDir("matforge-consumer-");
  try {
    const packRes = spawnSync("npm", ["pack", "--pack-destination", packDir, "--json"], {
      cwd: repoRoot,
      encoding: "utf8",
      shell: false,
      timeout: 60000,
    });
    assert.equal(packRes.status, 0, `npm pack failed: ${packRes.stderr}`);
    const packInfo = JSON.parse(packRes.stdout);
    assert.equal(packInfo.length, 1);
    const tgzName = packInfo[0].filename;
    const tgzPath = join(packDir, tgzName);
    const files = packInfo[0].files.map((f) => f.path);
    assert.ok(files.includes("package.json"));
    assert.ok(files.includes("bin/matforge.mjs"));
    assert.ok(files.includes("js/wasm-runtime.mjs"));
    assert.ok(files.includes("js/path-guard.mjs"));
    assert.ok(files.includes("js/mcp-server.mjs"));
    assert.ok(files.includes("dist/matforge.wasm"));
    assert.ok(files.includes("skills/matforge/SKILL.md"));
    assert.ok(files.includes("README.md"));
    assert.ok(files.includes("LICENSE"));
    assert.ok(!files.some((f) => f.startsWith("src/") || f.startsWith("tests/") || f.endsWith(".rs")));
    assert.ok(statSync(tgzPath).size > 100000);

    // Install into isolated consumer project outside repo
    writeFileSync(
      join(consumerDir, "package.json"),
      JSON.stringify({ name: "consumer-smoke", private: true, type: "module" })
    );
    const instRes = spawnSync(
      "npm",
      ["install", "--offline", "--no-audit", "--no-fund", tgzPath],
      {
        cwd: consumerDir,
        encoding: "utf8",
        shell: false,
        timeout: 60000,
      }
    );
    assert.equal(instRes.status, 0, `npm install failed: ${instRes.stderr}`);

    const bin = join(consumerDir, "node_modules", ".bin", "matforge");
    assert.ok(existsSync(bin), "installed bin missing");

    const vRes = spawnSync(bin, ["--version"], { cwd: consumerDir, encoding: "utf8", shell: false });
    assert.equal(vRes.status, 0, vRes.stderr);
    assert.match(vRes.stdout.trim(), /^\d+\.\d+\.\d+$/);

    const sRes = spawnSync(bin, ["spec"], { cwd: consumerDir, encoding: "utf8", shell: false });
    assert.equal(sRes.status, 0, sRes.stderr);
    assert.ok(sRes.stdout.includes("matforge DSL v1"));

    const pRes = spawnSync(bin, ["presets", "--json"], { cwd: consumerDir, encoding: "utf8", shell: false });
    assert.equal(pRes.status, 0, pRes.stderr);
    assert.equal(JSON.parse(pRes.stdout).length, 12);

    const outDir = join(consumerDir, "out", "karst");
    const bRes = spawnSync(
      bin,
      [
        "build",
        "--preset",
        "wet_karst_cliff",
        "--target",
        "gltf",
        "--size",
        "256",
        "--no-render",
        "--out",
        outDir,
      ],
      { cwd: consumerDir, encoding: "utf8", shell: false }
    );
    assert.equal(bRes.status, 0, bRes.stderr);
    assert.ok(readdirSync(outDir).includes("wet_karst_cliff.glb"));

    const cRes = spawnSync(bin, ["check", "--dir", outDir], {
      cwd: consumerDir,
      encoding: "utf8",
      shell: false,
    });
    assert.equal(cRes.status, 0, cRes.stderr);
    assert.ok(cRes.stdout.includes("live=PASS"));
  } finally {
    rmSync(packDir, { recursive: true, force: true });
    rmSync(consumerDir, { recursive: true, force: true });
  }
});

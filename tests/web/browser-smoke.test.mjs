#!/usr/bin/env node
// Real headless Google Chrome 159 CDP E2E smoke test for matforge browser studio (M2-C2).
// Uses Node's built-in globalThis.WebSocket, zero npm dependencies.

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const webDir = join(repoRoot, "web");
const distWasm = join(repoRoot, "dist", "matforge.wasm");
const webWasm = join(webDir, "matforge.wasm");
const envArtifactDir = process.env.MATFORGE_ARTIFACT_DIR;
const ownsArtifactDir = !envArtifactDir;
const artifactDir = envArtifactDir
  ? resolve(envArtifactDir)
  : mkdtempSync(join(tmpdir(), "matforge-web-smoke-"));

function findChromeBinary() {
  if (process.env.CHROME_BIN) {
    return process.env.CHROME_BIN;
  }
  const candidates = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ];
  for (const candidate of candidates) {
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  const pathDirs = (process.env.PATH || "").split(":").filter(Boolean);
  for (const binName of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]) {
    for (const dir of pathDirs) {
      const full = join(dir, binName);
      if (existsSync(full)) {
        return full;
      }
    }
  }
  return null;
}

const chromeBin = findChromeBinary();

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

function ensureWasm() {
  if (!existsSync(distWasm)) {
    const res = spawnSync("node", ["scripts/build-wasm.mjs"], {
      cwd: repoRoot,
      stdio: "inherit",
      shell: false,
    });
    assert.equal(res.status, 0, "scripts/build-wasm.mjs failed");
  }
  copyFileSync(distWasm, webWasm);
  assert.ok(statSync(webWasm).size > 0, "web/matforge.wasm empty");
}

function startStaticServer() {
  return new Promise((resolvePromise) => {
    const server = http.createServer((req, res) => {
      const rawUrl = (req.url || "/").split("?")[0];
      if (rawUrl === "/favicon.ico") {
        res.writeHead(204);
        res.end();
        return;
      }
      const rel = rawUrl === "/" ? "index.html" : rawUrl.replace(/^\/+/, "");
      const filePath = resolve(webDir, rel);
      if (!filePath.startsWith(webDir + "/") && filePath !== webDir) {
        res.writeHead(403);
        res.end("Forbidden");
        return;
      }
      if (!existsSync(filePath) || statSync(filePath).isDirectory()) {
        res.writeHead(404);
        res.end("Not found");
        return;
      }
      const ext = extname(filePath);
      res.writeHead(200, {
        "Content-Type": MIME[ext] || "application/octet-stream",
        "Cache-Control": "no-store",
      });
      res.end(readFileSync(filePath));
    });
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolvePromise({ server, url: `http://127.0.0.1:${addr.port}` });
    });
  });
}

function delay(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForDevTools(port, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const resp = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (resp.ok) {
        const targets = await resp.json();
        const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
        if (page) return page.webSocketDebuggerUrl;
      }
    } catch {
      // retry until Chrome starts
    }
    await delay(100);
  }
  throw new Error(`Timed out waiting for Chrome DevTools on port ${port}`);
}

class CdpClient {
  constructor(wsUrl) {
    this.ws = new globalThis.WebSocket(wsUrl);
    this.nextId = 1;
    this.pending = new Map();
    this.handlers = new Map();
    this.ready = new Promise((resolvePromise, rejectPromise) => {
      this.ws.addEventListener("open", () => resolvePromise());
      this.ws.addEventListener("error", (err) => rejectPromise(err));
    });
    this.ws.addEventListener("message", (evt) => {
      const msg = JSON.parse(String(evt.data));
      if (msg.id && this.pending.has(msg.id)) {
        const { resolvePromise, rejectPromise } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) rejectPromise(new Error(JSON.stringify(msg.error)));
        else resolvePromise(msg.result);
      } else if (msg.method && this.handlers.has(msg.method)) {
        for (const fn of this.handlers.get(msg.method)) fn(msg.params);
      }
    });
  }

  on(method, fn) {
    if (!this.handlers.has(method)) this.handlers.set(method, []);
    this.handlers.get(method).push(fn);
  }

  send(method, params = {}) {
    const id = this.nextId++;
    return new Promise((resolvePromise, rejectPromise) => {
      this.pending.set(id, { resolvePromise, rejectPromise });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  async eval(expression) {
    const res = await this.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (res.exceptionDetails) {
      throw new Error(`JS exception: ${JSON.stringify(res.exceptionDetails)}`);
    }
    return res.result?.value;
  }

  close() {
    try {
      this.ws.close();
    } catch {
      // ignore
    }
  }
}

async function sampleCanvas(cdp) {
  return cdp.eval(`(() => {
    const glCanvas = document.getElementById("gl-canvas");
    const c = document.createElement("canvas");
    const w = 160, h = 120;
    c.width = w; c.height = h;
    const ctx = c.getContext("2d");
    ctx.drawImage(glCanvas, 0, 0, w, h);
    const data = ctx.getImageData(0, 0, w, h).data;
    const out = [];
    let sum = 0, sumSq = 0;
    const step = 4;
    for (let i = 0; i < data.length; i += 4 * step) {
      const r = data[i], g = data[i + 1], b = data[i + 2];
      const l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
      sum += l; sumSq += l * l;
      out.push(r, g, b);
    }
    const n = out.length / 3;
    const mean = sum / n;
    const std = Math.sqrt(Math.max(0, sumSq / n - mean * mean));
    return { mean, std, width: glCanvas.width, height: glCanvas.height, sample: out };
  })()`);
}

function diffSamplesPct(a, b) {
  const len = Math.min(a.sample.length, b.sample.length);
  let changed = 0;
  let totalPx = 0;
  for (let i = 0; i < len; i += 3) {
    totalPx++;
    const dr = Math.abs(a.sample[i] - b.sample[i]);
    const dg = Math.abs(a.sample[i + 1] - b.sample[i + 1]);
    const db = Math.abs(a.sample[i + 2] - b.sample[i + 2]);
    if (dr + dg + db > 18) changed++;
  }
  return (changed / Math.max(totalPx, 1)) * 100;
}

async function capturePng(cdp, outPath) {
  await cdp.eval("new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))");
  const shot = await cdp.send("Page.captureScreenshot", { format: "png" });
  const buf = Buffer.from(shot.data, "base64");
  writeFileSync(outPath, buf);
  return buf.byteLength;
}

function countStrayChromeForProfile(profileDir) {
  const ps = spawnSync("ps", ["-axo", "pid=,command="], { encoding: "utf8", shell: false });
  if (ps.status !== 0) return 0;
  return ps.stdout
    .split("\n")
    .filter((line) => line.includes(profileDir) && line.includes("Chrome"))
    .length;
}

async function main() {
  assert.ok(
    chromeBin && existsSync(chromeBin),
    "Chrome/Chromium binary not found; set CHROME_BIN or install Google Chrome/Chromium"
  );
  ensureWasm();
  mkdirSync(artifactDir, { recursive: true });

  const { server, url } = await startStaticServer();
  const profileDir = mkdtempSync(join(tmpdir(), "matforge-chrome-"));
  const debugPort = 9222 + Math.floor(Math.random() * 600);

  const chromeArgs = [
    "--headless=new",
    `--remote-debugging-port=${debugPort}`,
    `--user-data-dir=${profileDir}`,
    "--window-size=1440,900",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-sync",
    "--enable-unsafe-swiftshader",
    "--use-gl=angle",
    "--use-angle=swiftshader-webgl",
    "--ignore-gpu-blocklist",
    "about:blank",
  ];

  const chrome = spawn(chromeBin, chromeArgs, {
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  chrome.stdout.resume();
  chrome.stderr.resume();
  chrome.stdout.unref();
  chrome.stderr.unref();

  let cdp = null;
  const consoleErrors = [];
  const pageErrors = [];
  const badResponses = [];

  try {
    const wsUrl = await waitForDevTools(debugPort);
    cdp = new CdpClient(wsUrl);
    await cdp.ready;

    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Network.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 1440,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });

    cdp.on("Runtime.consoleAPICalled", (p) => {
      if (p.type === "error") {
        consoleErrors.push(p.args.map((a) => a.value ?? a.description ?? "").join(" "));
      }
    });
    cdp.on("Runtime.exceptionThrown", (p) => {
      pageErrors.push(JSON.stringify(p.exceptionDetails));
    });
    cdp.on("Network.responseReceived", (p) => {
      if (p.response.status >= 400) {
        badResponses.push(`${p.response.status} ${p.response.url}`);
      }
    });

    await cdp.send("Page.navigate", { url });

    // Wait for WASM + initial WebGL2 render
    const deadline = Date.now() + 25000;
    let st = null;
    while (Date.now() < deadline) {
      st = await cdp.eval("window.__MATFORGE_STUDIO__ ? window.__MATFORGE_STUDIO__.getState() : null");
      if (st && st.ready) break;
      await delay(150);
    }
    assert.ok(st && st.ready, `Studio failed to reach ready state: ${JSON.stringify(st)}`);
    assert.equal(st.verdict, "PASS", `Initial preset verdict not PASS: ${JSON.stringify(st)}`);
    assert.equal(st.glError, 0, `WebGL error on initial load: ${st.glError}`);
    assert.equal(st.presetCount, 12, `Expected 12 presets, got ${st.presetCount}`);
    const fallbackVisible = await cdp.eval(`(() => {
      const el = document.getElementById("gl-fallback");
      return !el.hidden || getComputedStyle(el).display !== "none";
    })()`);
    assert.equal(fallbackVisible, false, "gl-fallback overlay must be hidden when WebGL2 is active");

    // 1. Hero Damascus Steel Sphere
    const s1 = await sampleCanvas(cdp);
    assert.ok(s1.width > 500 && s1.height > 500, `Unexpected canvas size ${s1.width}x${s1.height}`);
    assert.ok(s1.std > 12, `Canvas looks blank/flat (std=${s1.std.toFixed(2)}, mean=${s1.mean.toFixed(2)})`);
    const shot1 = join(artifactDir, "01-hero-damascus-sphere.png");
    const bytes1 = await capturePng(cdp, shot1);

    // 2. Wet Karst Cliff + Plane 2x2
    await cdp.eval(`
      window.__MATFORGE_STUDIO__.selectPreset("wet_karst_cliff");
      window.__MATFORGE_STUDIO__.setGeoMode("plane");
    `);
    await delay(120);
    const st2 = await cdp.eval("window.__MATFORGE_STUDIO__.getState()");
    assert.equal(st2.verdict, "PASS");
    assert.equal(st2.glError, 0);
    const s2 = await sampleCanvas(cdp);
    const diff12 = diffSamplesPct(s1, s2);
    assert.ok(diff12 > 5, `Expected pixel diff > 5% on preset+geo switch, got ${diff12.toFixed(2)}%`);
    const shot2 = join(artifactDir, "02-wet-karst-tiled-plane.png");
    const bytes2 = await capturePng(cdp, shot2);

    // 3. Patinated Bronze + DSL Editor Live Rebuild
    await cdp.eval(`
      window.__MATFORGE_STUDIO__.setGeoMode("sphere");
      window.__MATFORGE_STUDIO__.selectPreset("patinated_bronze");
      window.__MATFORGE_STUDIO__.switchTab("editor");
    `);
    await delay(80);
    const s3Before = await sampleCanvas(cdp);
    await cdp.eval(`(() => {
      const ed = document.getElementById("dsl-editor");
      ed.value = ed.value
        .replace(/seed:\\s*\\d+/, "seed: 2027")
        .replace(/blend:\\s*0\\.92/, "blend: 0.98");
      ed.dispatchEvent(new Event("input"));
      return window.__MATFORGE_STUDIO__.runEditorScript();
    })()`);
    await delay(120);
    const st3 = await cdp.eval("window.__MATFORGE_STUDIO__.getState()");
    assert.equal(st3.activeMode, "script");
    assert.equal(st3.verdict, "PASS", `Edited patinated_bronze verdict: ${st3.verdict}`);
    assert.equal(st3.errorCount, 0);
    const s3After = await sampleCanvas(cdp);
    const diff3 = diffSamplesPct(s3Before, s3After);
    assert.ok(diff3 > 1, `Expected pixel diff after live DSL edit, got ${diff3.toFixed(2)}%`);
    const shot3 = join(artifactDir, "03-patinated-bronze-editor.png");
    const bytes3 = await capturePng(cdp, shot3);

    // 4. Glazed Ceramic + Rounded Cube + Golden Hour lighting
    await cdp.eval(`
      window.__MATFORGE_STUDIO__.switchTab("presets");
      window.__MATFORGE_STUDIO__.selectPreset("glazed_ceramic");
      window.__MATFORGE_STUDIO__.setGeoMode("cube");
      window.__MATFORGE_STUDIO__.setRigMode("golden");
    `);
    await delay(120);
    const st4 = await cdp.eval("window.__MATFORGE_STUDIO__.getState()");
    assert.equal(st4.verdict, "PASS");
    assert.equal(st4.glError, 0);
    const s4 = await sampleCanvas(cdp);
    const diff34 = diffSamplesPct(s3After, s4);
    assert.ok(diff34 > 5, `Expected pixel diff > 5% on ceramic cube switch, got ${diff34.toFixed(2)}%`);
    const shot4 = join(artifactDir, "04-glazed-ceramic-cube.png");
    const bytes4 = await capturePng(cdp, shot4);

    // 5. ZIP export verification for glTF 2.0 target
    const zipInfo = await cdp.eval(`window.__MATFORGE_STUDIO__.generateExportZip({ triggerDownload: true })`);
    assert.ok(zipInfo, "ZIP generation returned null");
    assert.equal(zipInfo.magicHex, "504b0304", `Bad ZIP magic header: ${zipInfo.magicHex}`);
    assert.equal(zipInfo.target, "gltf");
    assert.equal(zipInfo.verdict, "PASS");
    assert.ok(zipInfo.entries.includes("material-spec.json"), "ZIP missing material-spec.json");
    assert.ok(zipInfo.entries.some((e) => e.endsWith(".glb")), "ZIP missing .glb");
    assert.ok(zipInfo.entries.some((e) => e.endsWith("_albedo.png")), "ZIP missing albedo PNG");
    assert.ok(zipInfo.entries.some((e) => e.endsWith("_normal.png")), "ZIP missing normal PNG");
    assert.ok(zipInfo.entries.some((e) => e.endsWith("_metallic_roughness.png")), "ZIP missing metallic_roughness PNG");
    assert.ok(zipInfo.entries.some((e) => e.endsWith("_height.png")), "ZIP missing height PNG");

    assert.equal(consoleErrors.length, 0, `Console errors: ${consoleErrors.join(" | ")}`);
    assert.equal(pageErrors.length, 0, `Page errors: ${pageErrors.join(" | ")}`);
    assert.equal(badResponses.length, 0, `HTTP errors: ${badResponses.join(" | ")}`);

    console.log(
      JSON.stringify(
        {
          status: "PASS",
          wasmBytes: st.wasmBytes,
          timingsMs: {
            damascus512: Number(st.lastBuildMs.toFixed(1)),
            wetKarst512: Number(st2.lastBuildMs.toFixed(1)),
            bronzeEdit512: Number(st3.lastBuildMs.toFixed(1)),
            ceramic512: Number(st4.lastBuildMs.toFixed(1)),
          },
          pixelStats: {
            s1Mean: Number(s1.mean.toFixed(2)),
            s1Std: Number(s1.std.toFixed(2)),
            diff12Pct: Number(diff12.toFixed(2)),
            diff3EditPct: Number(diff3.toFixed(2)),
            diff34Pct: Number(diff34.toFixed(2)),
          },
          zip: zipInfo,
          screenshots: [
            { path: shot1, bytes: bytes1 },
            { path: shot2, bytes: bytes2 },
            { path: shot3, bytes: bytes3 },
            { path: shot4, bytes: bytes4 },
          ],
          consoleErrors: 0,
          pageErrors: 0,
          httpErrors: 0,
        },
        null,
        2
      )
    );
  } finally {
    if (cdp) cdp.close();
    try {
      chrome.stdout.destroy();
      chrome.stderr.destroy();
    } catch {
      // ignore
    }
    try {
      process.kill(-chrome.pid, "SIGTERM");
    } catch {
      // ignore
    }
    await delay(300);
    try {
      process.kill(-chrome.pid, "SIGKILL");
    } catch {
      // ignore
    }
    server.close();
    rmSync(profileDir, { recursive: true, force: true });
    if (ownsArtifactDir) {
      rmSync(artifactDir, { recursive: true, force: true });
    }
    const stray = countStrayChromeForProfile(profileDir);
    if (stray > 0) {
      console.error(`WARNING: ${stray} stray Chrome processes remain`);
      process.exitCode = 1;
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

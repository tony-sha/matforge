// Release regression gate for matforge v0.1.0 public open-source launch.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const REPO_URL = "https://github.com/tony-sha/matforge";
const HOMEPAGE_URL = "https://tony-sha.github.io/matforge/";
const EXPECTED_IDENTITY = "tony-sha <tony-sha@users.noreply.github.com>";
const ORIGIN_MAIN_SHA = "def0cbbc179c0c2d858b47d374593377570bcbf8";

const RELEASE_ASSETS = [
  `${REPO_URL}/releases/download/v0.1.0/01-hero-damascus-sphere.png`,
  `${REPO_URL}/releases/download/v0.1.0/04-glazed-ceramic-cube.png`,
  `${REPO_URL}/releases/download/v0.1.0/03-patinated-bronze-editor.png`,
  `${REPO_URL}/releases/download/v0.1.0/gallery-12.png`,
];

const BINARY_EXT_RE =
  /\.(wasm|png|glb|zip|tgz|tar\.gz|exe|dylib|so|dll|jpg|jpeg|webp|ico|pdf|mp4|mov)$/i;

// Generic host-path, LAN-IP, and credential leak patterns (avoid embedding personal literals).
const LEAK_PATTERNS = [
  { name: "unix-users-dir", re: new RegExp("/" + "Users/[A-Za-z0-9._-]+") },
  { name: "unix-home-dir", re: new RegExp("/" + "home/[A-Za-z0-9._-]+") },
  { name: "win-users-dir", re: new RegExp("[A-Za-z]:\\\\" + "Users\\\\[A-Za-z0-9._-]+") },
  { name: "private-lan-ip", re: /\b192\.168\.\d{1,3}\.\d{1,3}\b/ },
  { name: "private-key-header", re: /BEGIN [A-Z0-9 ]*PRIVATE KEY/ },
  { name: "github-pat", re: /\bghp_[A-Za-z0-9]{20,}\b/ },
  { name: "npm-token", re: /\bnpm_[A-Za-z0-9]{20,}\b/ },
];

function git(args, options = {}) {
  const res = spawnSync("git", args, {
    cwd: repoRoot,
    encoding: options.encoding ?? "utf8",
    maxBuffer: 32 * 1024 * 1024,
    shell: false,
  });
  assert.equal(res.status, 0, `git ${args.join(" ")} failed: ${res.stderr}`);
  return res.stdout;
}

function parseCargoField(cargoText, key) {
  const m = cargoText.match(new RegExp(`^${key}\\s*=\\s*"([^"]+)"`, "m"));
  return m ? m[1] : null;
}

test("Cargo.toml and package.json align on v0.1.0, URLs, and zero dependencies", () => {
  const cargo = readFileSync(join(repoRoot, "Cargo.toml"), "utf8");
  const lock = readFileSync(join(repoRoot, "Cargo.lock"), "utf8");
  const pkg = JSON.parse(readFileSync(join(repoRoot, "package.json"), "utf8"));

  assert.equal(parseCargoField(cargo, "name"), "matforge");
  assert.equal(parseCargoField(cargo, "version"), "0.1.0");
  assert.equal(parseCargoField(cargo, "license"), "MIT");
  assert.equal(parseCargoField(cargo, "repository"), REPO_URL);
  assert.equal(parseCargoField(cargo, "homepage"), HOMEPAGE_URL);
  assert.match(cargo, /^keywords\s*=\s*\[.*\]/m);

  const depsMatch = cargo.match(/\[dependencies\]([\s\S]*?)(\n\[|$)/);
  assert.ok(depsMatch, "Cargo.toml must have [dependencies] section");
  assert.equal(depsMatch[1].replace(/#.*$/gm, "").trim(), "", "Cargo [dependencies] must be empty");

  const lockPackages = [...lock.matchAll(/^name = "([^"]+)"$/gm)].map((m) => m[1]);
  assert.deepEqual(lockPackages, ["matforge"], "Cargo.lock must contain only matforge");

  assert.equal(pkg.name, "matforge");
  assert.equal(pkg.version, "0.1.0");
  assert.equal(pkg.license, "MIT");
  assert.equal(pkg.repository?.type, "git");
  assert.equal(pkg.repository?.url, `${REPO_URL}.git`);
  assert.equal(pkg.homepage, HOMEPAGE_URL);
  assert.equal(pkg.bugs?.url, `${REPO_URL}/issues`);
  assert.deepEqual(pkg.dependencies, {});
  assert.deepEqual(pkg.devDependencies, {});
  for (const required of ["README.md", "README.zh-CN.md", "CHANGELOG.md", "LICENSE", "dist/matforge.wasm"]) {
    assert.ok(pkg.files.includes(required), `package.json files missing ${required}`);
  }
});

test("bilingual READMEs, CHANGELOG, and SKILL.md cover live studio and v0.1.0 assets", () => {
  const readmeEn = readFileSync(join(repoRoot, "README.md"), "utf8");
  const readmeZh = readFileSync(join(repoRoot, "README.zh-CN.md"), "utf8");
  const changelog = readFileSync(join(repoRoot, "CHANGELOG.md"), "utf8");
  const skill = readFileSync(join(repoRoot, "skills", "matforge", "SKILL.md"), "utf8");

  assert.ok(readmeEn.includes("README.zh-CN.md"), "README.md must link to README.zh-CN.md");
  assert.ok(readmeZh.includes("README.md"), "README.zh-CN.md must link to README.md");

  for (const [label, doc] of [
    ["README.md", readmeEn],
    ["README.zh-CN.md", readmeZh],
  ]) {
    assert.ok(doc.includes(HOMEPAGE_URL), `${label} must link to live GitHub Pages studio`);
    for (const asset of RELEASE_ASSETS) {
      assert.ok(doc.includes(asset), `${label} missing release asset ${asset}`);
    }
    for (const target of ["ue5", "unity", "godot", "gltf"]) {
      assert.ok(doc.includes(`\`${target}\``), `${label} missing target ${target}`);
    }
    for (const gate of [
      "PBR_SEAM_DISCONTINUITY",
      "PBR_ALBEDO_RANGE",
      "PBR_NORMAL_INVALID",
      "PBR_ROUGHNESS_FLAT",
    ]) {
      assert.ok(doc.includes(gate), `${label} missing PBR gate ${gate}`);
    }
  }

  const firstReleaseHeading = changelog.match(/^## \[.+$/m)?.[0] ?? "";
  assert.ok(
    firstReleaseHeading.startsWith("## [0.1.0]"),
    `CHANGELOG.md must open with ## [0.1.0], got: ${firstReleaseHeading}`
  );
  assert.ok(skill.includes(HOMEPAGE_URL), "SKILL.md should reference live studio URL");
  assert.ok(skill.includes(REPO_URL), "SKILL.md should reference repository URL");
});

test("GitHub Actions workflows exist with minimal permissions and WASM build steps", () => {
  const ciPath = join(repoRoot, ".github", "workflows", "ci.yml");
  const pagesPath = join(repoRoot, ".github", "workflows", "pages.yml");
  const releasePath = join(repoRoot, ".github", "workflows", "release.yml");
  for (const p of [ciPath, pagesPath, releasePath]) {
    assert.ok(existsSync(p), `Missing workflow: ${p}`);
  }

  const ci = readFileSync(ciPath, "utf8");
  assert.match(ci, /contents:\s*read/);
  assert.match(ci, /node-version:\s*\[20,\s*22\]/);
  assert.ok(ci.includes("wasm32-unknown-unknown"));
  assert.ok(ci.includes("cargo test --release"));
  assert.ok(ci.includes("node scripts/build-wasm.mjs"));
  assert.ok(ci.includes("node tests/wasm-abi-smoke.mjs"));
  assert.ok(ci.includes("npm pack --dry-run"));
  assert.ok(ci.includes("0 Cargo crates") || ci.includes("dependencies"));

  const pages = readFileSync(pagesPath, "utf8");
  assert.match(pages, /pages:\s*write/);
  assert.match(pages, /id-token:\s*write/);
  assert.match(pages, /group:\s*"?pages"?/);
  assert.ok(pages.includes("wasm32-unknown-unknown"));
  assert.ok(pages.includes("node scripts/build-wasm.mjs"));
  assert.ok(pages.includes(".nojekyll"));
  assert.ok(pages.includes("actions/upload-pages-artifact@v3"));
  assert.ok(pages.includes("actions/deploy-pages@v4"));

  const release = readFileSync(releasePath, "utf8");
  assert.match(release, /contents:\s*write/);
  assert.match(release, /id-token:\s*write/);
  assert.ok(release.includes("wasm32-unknown-unknown"));
  assert.ok(release.includes("GITHUB_REF_NAME"));
  assert.ok(release.includes("Cargo.toml"));
  assert.ok(release.includes("package.json"));
  assert.ok(release.includes("npm publish --provenance --access public"));
  assert.ok(release.includes("secrets.NPM_TOKEN"));
  assert.ok(release.includes("gh release create"));
});

test("tracked files contain zero binaries, zero NUL bytes, and zero path/secret leaks", () => {
  const files = git(["ls-files", "-z"]).split("\0").filter(Boolean);
  assert.ok(files.length > 0, "expected tracked files");

  for (const rel of files) {
    assert.ok(!BINARY_EXT_RE.test(rel), `tracked binary extension forbidden: ${rel}`);
    const full = join(repoRoot, rel);
    const buf = readFileSync(full);
    assert.ok(!buf.includes(0), `tracked file contains NUL byte: ${rel}`);
    const text = buf.toString("utf8");
    for (const pat of LEAK_PATTERNS) {
      assert.ok(!pat.re.test(text), `potential leak (${pat.name}) in ${rel}`);
    }
  }
});

test("git history identity and def0cbb..HEAD patches are clean", () => {
  const identities = git(["log", "--format=%an <%ae>|%cn <%ce>", "HEAD"])
    .trim()
    .split("\n")
    .filter(Boolean);
  assert.ok(identities.length > 0);
  for (const line of identities) {
    const [author, committer] = line.split("|");
    assert.equal(author, EXPECTED_IDENTITY, `unexpected commit author: ${author}`);
    assert.equal(committer, EXPECTED_IDENTITY, `unexpected commit committer: ${committer}`);
  }

  // Verify origin/main baseline commits exist when full history is present.
  const hasOriginBase =
    spawnSync("git", ["merge-base", "--is-ancestor", ORIGIN_MAIN_SHA, "HEAD"], {
      cwd: repoRoot,
      shell: false,
    }).status === 0;

  if (hasOriginBase) {
    const patch = git(["log", "-p", `${ORIGIN_MAIN_SHA}..HEAD`]);
    for (const pat of LEAK_PATTERNS) {
      assert.ok(!pat.re.test(patch), `potential leak (${pat.name}) in ${ORIGIN_MAIN_SHA}..HEAD patch`);
    }
  }
});

test("npm pack --dry-run produces a clean, minimal manifest", () => {
  assert.ok(
    existsSync(join(repoRoot, "dist", "matforge.wasm")),
    "dist/matforge.wasm must exist before running npm pack --dry-run (run node scripts/build-wasm.mjs)"
  );

  const res = spawnSync("npm", ["pack", "--dry-run", "--json"], {
    cwd: repoRoot,
    encoding: "utf8",
    shell: false,
  });
  assert.equal(res.status, 0, `npm pack --dry-run failed: ${res.stderr}`);
  const [pack] = JSON.parse(res.stdout);
  const packed = new Set(pack.files.map((f) => f.path));

  for (const req of [
    "package.json",
    "README.md",
    "README.zh-CN.md",
    "CHANGELOG.md",
    "LICENSE",
    "bin/matforge.mjs",
    "dist/matforge.wasm",
    "js/mcp-server.mjs",
    "js/path-guard.mjs",
    "js/wasm-runtime.mjs",
    "skills/matforge/SKILL.md",
  ]) {
    assert.ok(packed.has(req), `npm tarball missing ${req}`);
  }

  for (const p of packed) {
    assert.ok(!p.startsWith("src/"), `unexpected source file in tarball: ${p}`);
    assert.ok(!p.startsWith("tests/"), `unexpected test file in tarball: ${p}`);
    assert.ok(!p.startsWith(".github/"), `unexpected workflow file in tarball: ${p}`);
    if (BINARY_EXT_RE.test(p)) {
      assert.equal(p, "dist/matforge.wasm", `unexpected binary in tarball: ${p}`);
    }
  }
});

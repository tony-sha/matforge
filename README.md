<div align="center">

**English** | [简体中文](README.zh-CN.md)

# matforge

**Zero-dependency procedural PBR material engine for game pipelines, AI agents, and the browser.**

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Zero Dependencies](https://img.shields.io/badge/deps-0%20crates%20%2F%200%20npm-brightgreen.svg)](#zero-dependency-architecture)
[![WASM Size](https://img.shields.io/badge/WASM-361%20KiB%20%7C%200%20imports-orange.svg)](#zero-dependency-architecture)
[![Node >= 20](https://img.shields.io/badge/node-%3E%3D20-339933.svg)](package.json)
[![Live 3D Studio](https://img.shields.io/badge/live%20demo-3D%20PBR%20Studio-6f42c1.svg)](https://tony-sha.github.io/matforge/)

### [Try the Zero-Backend 3D PBR Studio Live →](https://tony-sha.github.io/matforge/)

*Runs 100% locally in your browser via WebAssembly + pure WebGL2 — zero backend, zero CDNs, zero sign-in.*

</div>

---

## Visual Showcase

All renders below are produced directly from `matforge` v0.1.0's deterministic `.mf` presets with zero external textures or DCC tools.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/01-hero-damascus-sphere.png" alt="Damascus steel rendered on the hero sphere in the WebGL2 3D studio" width="100%" />
      <br /><sub><b>Damascus Steel</b> — live WebGL2 Cook-Torrance GGX studio</sub>
    </td>
    <td align="center" width="50%">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/04-glazed-ceramic-cube.png" alt="Glazed ceramic rendered on a rounded cube with smooth triplanar projection" width="100%" />
      <br /><sub><b>Glazed Ceramic</b> — rounded cube with smooth triplanar mapping</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/03-patinated-bronze-editor.png" alt="Patinated bronze live .mf script editor in the zero-backend browser studio" width="100%" />
      <br /><sub><b>Live <code>.mf</code> DSL Editor</b> — instant WebAssembly regeneration &amp; PBR map preview</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/gallery-12.png" alt="Gallery of all 12 built-in procedural PBR materials rendered headlessly" width="100%" />
      <br /><sub><b>12 Built-In Studio Presets</b> — headless CPU ray-free GGX gallery render</sub>
    </td>
  </tr>
</table>

## Highlights

- **Zero dependencies end to end** — empty `[dependencies]` in `Cargo.toml`, empty `dependencies` / `devDependencies` in `package.json`, and a standalone `wasm32-unknown-unknown` core with `0` WASI/host imports (`~361 KiB`).
- **Toroidal seamless generation** — integer-period 2D lattice noise (Perlin/Value FBM) and wrap-around Voronoi/Worley guarantee clean tiling without seams.
- **Multi-engine export** — single command outputs for Unreal Engine 5 (`ue5`), Unity URP/HDRP (`unity`), Godot 4 (`godot`), and glTF 2.0 (`gltf`, including binary `.glb`).
- **Headless & cross-platform** — no GPU, Blender, or Substance Designer needed. Run natively from Rust or via `npx -y matforge` on Node `>= 20`.
- **Quantitative PBR validation** — 4 automated gates verify seamlessness, dielectric albedo range, unit tangent normals, and roughness variance on raw encoded maps.
- **AI-agent ready (MCP + compact spec)** — stdio MCP server with strict `--root` containment and symlink/`..` traversal blocking, plus a concise DSL spec (`<= 1,400` tokens).

## Quick Start (`npx`)

Requires Node.js `>= 20` (no install step, no native toolchain needed).

```sh
# List all 12 built-in studio presets
npx -y matforge presets

# Build a material pack for glTF 2.0 (also supports ue5, unity, godot)
npx -y matforge build --preset patinated_bronze --target gltf --out ./out

# Validate an existing material directory against all 4 PBR gates
npx -y matforge check --dir ./out

# Render all 12 presets into gallery-12.png
npx -y matforge gallery --size 512 --out ./gallery

# Start the stdio MCP server confined to ./materials
npx -y matforge mcp --root ./materials
```

Additional useful commands:

```sh
# Print the compact agent-native DSL spec (<= 1,400 tokens)
npx -y matforge spec

# Build a custom .mf script at 2K with a specific seed and normal convention
npx -y matforge build ./my_material.mf --out ./out --size 2048 --seed 42 --target ue5 --normal dx
```

### Built-In Presets (12)

`wet_karst_cliff` · `mossy_cobblestone` · `indigo_woven_linen` · `woven_bamboo` · `weathered_ship_timber` · `patinated_bronze` · `damascus_steel` · `cracked_terracotta` · `wet_asphalt` · `carved_limestone` · `brushed_titanium` · `glazed_ceramic`

## `.mf` Material DSL

Materials are plain-text, version-controllable scripts with deterministic seeds:

```mf
material "patinated_bronze" {
  size: 1024
  tiling_cm: 80
  surface: metal
  seed: 512
  normal: dx
  normal_strength: 2.3
  ao_strength: 0.68
}
layer bronze = metal_grain(scale: 3.0, mode: hammered) {
  ramp("#6f4c2a", "#9e6f3d", "#c99556", "#e0b97e")
  rough: 0.20..0.44
  metal: 0.92..1.0
}
layer verdigris = fbm(scale: 7.0, octaves: 4, warp: 0.34) {
  mask: base_mask * noise(5.0, 0.22, 0.64)
  ramp("#2c7468", "#459989", "#69b5a4")
  rough: 0.66..0.88
  metal: 0.0..0.05
  height_blend: 0.14
  height_offset: 0.02
  blend: 0.92
}
layer burnish = ridged(scale: 5.0, octaves: 3, warp: 0.18) {
  mask: height(0.56, 0.94) * invert(base_mask)
  ramp("#cca060", "#e6c389")
  rough: 0.14..0.28
  metal: 0.96..1.0
  height_blend: 0.03
  blend: 0.60
}
```

## Engine Targets

| Target | Normal Default | Packed Map | Extra Asset |
| --- | --- | --- | --- |
| `ue5` (default) | `dx` (`-Y`) | `<name>_orm.png` (RGB8: `AO, Rough, Metal`) | `material-spec.json` |
| `unity` | `gl` (`+Y`) | `<name>_maskmap.png` (RGBA8: `Metal, AO, 255, 255-Rough`) | `material-spec.json` |
| `godot` | `gl` (`+Y`) | `<name>_orm.png` (RGB8: `AO, Rough, Metal`) | `<name>.tres` (`StandardMaterial3D`) |
| `gltf` | `gl` (`+Y`) | `<name>_metallic_roughness.png` (RGB8: `AO, Rough, Metal`) | `<name>.glb` (binary glTF 2.0 sphere) |

Override the normal convention on any target with `--normal dx` or `--normal gl`.

## 4 Physical PBR Gates

Every `build` and `check` run evaluates all 4 gates directly on raw encoded map buffers (exit code `0` for `PASS`, `1` for `FAIL`):

| Gate | Threshold | What It Checks |
| --- | --- | --- |
| `PBR_SEAM_DISCONTINUITY` | `mean <= 0.04 & burst8 <= 0.12` | Exact per-pixel, per-channel wrap-edge excess L1 delta across every row and column on Albedo, Normal, Height, and Roughness |
| `PBR_ALBEDO_RANGE` | `>= 98.0% in sRGB [30..240]` | Dielectric pixels (`metallic < 0.2`) remain inside physically plausible reflectance bounds |
| `PBR_NORMAL_INVALID` | `100% unit [0.92..1.08] & Z > 0.5` | Tangent-space normals are finite, unit-length, and outward-facing |
| `PBR_ROUGHNESS_FLAT` | `stddev >= 0.015` | Roughness carries real micro-surface variation (unless `allow_flat_roughness: true`) |

## MCP Agent Integration

Run `matforge` as a sandboxed stdio MCP server:

```json
{
  "mcpServers": {
    "matforge": {
      "command": "npx",
      "args": ["-y", "matforge", "mcp", "--root", "./materials"]
    }
  }
}
```

Exposed tools: `matforge_spec`, `matforge_presets`, `matforge_build` (supports `target`), and `matforge_check`.

See [`skills/matforge/SKILL.md`](skills/matforge/SKILL.md) for a drop-in agent skill guide.

## Build from Source

```sh
# 1. Native Rust release binary
cargo build --release

# 2. Zero-import WebAssembly core (dist/matforge.wasm)
rustup target add wasm32-unknown-unknown
node scripts/build-wasm.mjs

# 3. Run full test suites
cargo test --release
node tests/wasm-abi-smoke.mjs
npm run test:node
```

To run the 3D studio locally, copy `dist/matforge.wasm` to `web/matforge.wasm` and serve `web/` over any static HTTP server.

## Zero-Dependency Architecture

| Layer | Implementation | Dependencies |
| --- | --- | --- |
| Core Engine (`src/`) | Pure Rust (edition 2021): math, noise, DSL parser, PBR evaluator, PNG encoder, glTF `.glb` exporter, GGX software renderer | `0` crates |
| WebAssembly (`dist/matforge.wasm`) | `wasm32-unknown-unknown` `cdylib` C ABI (`~361 KiB`, `< 400 KiB` budget) | `0` imports |
| CLI & MCP (`bin/`, `js/`) | Node.js ESM (`>= 20`) with `node:*` built-ins only | `0` npm packages |
| 3D Studio (`web/`) | Vanilla HTML/CSS/JS + pure WebGL2 + strict CSP, zero CDNs | `0` frontend packages |

## Contributing & Changelog

See [CHANGELOG.md](CHANGELOG.md) for release notes and [GitHub Issues](https://github.com/tony-sha/matforge/issues) for bug reports and feature requests.

## License

[MIT](LICENSE) — Copyright (c) 2026 tony-sha.

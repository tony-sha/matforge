# matforge

Zero-dependency headless procedural PBR material & seamless texture engine for AI agents, pipelines, and the browser.

- **Zero dependencies** — `[dependencies]` in `Cargo.toml` is empty; `"dependencies"` and `"devDependencies"` in `package.json` are empty; `dist/matforge.wasm` has `0` WASI imports (`< 400 KiB`).
- **Exact toroidal seamlessness** — integer-period 2D toroidal lattice noise (Perlin/Value FBM) and wrap-around Voronoi/Worley guarantee `0.0000` wrap discontinuity.
- **Multi-engine export (`--target ue5|unity|godot|gltf`)** — Unreal Engine 5 (`ORM` + DirectX `-Y`, default), Unity URP/HDRP (`MaskMap` RGBA8 + OpenGL `+Y`), Godot 4 (`StandardMaterial3D` `.tres` + `ORM` + GL `+Y`), and glTF 2.0 (`MetallicRoughness` + self-contained binary `.glb` UV sphere with analytical tangents).
- **No GPU, Blender, or Substance Designer required** — runs natively via Rust CLI or cross-platform via `npx -y matforge` (Node `>= 20`) powered by WebAssembly.
- **Built-in Cook-Torrance GGX studio renderer & browser demo** — generates `preview-sphere.png`, `preview-tiled-2x2.png`, `preview-quad.png`, and `gallery-12.png`, plus a zero-backend static WebGL2 3D PBR viewer in `web/`.
- **Strict self-check & MCP safety** — 4 quantitative PBR gates and symlink/`..` traversal rejection with `--root` containment.

## Quick Start (`npx`)

```sh
# Print compact agent-native DSL spec (<= 1,400 tokens)
npx -y matforge spec

# List all 12 built-in studio presets
npx -y matforge presets --json

# Build a material pack for UE5 (default), Unity, Godot, or glTF
npx -y matforge build --preset patinated_bronze --out ./out/bronze --size 1024 --seed 42 --target ue5
npx -y matforge build --preset wet_karst_cliff --out ./out/karst --size 1024 --target gltf

# Re-validate an existing material directory
npx -y matforge check --dir ./out/bronze --json

# Render all 12 flagship material spheres into gallery-12.png
npx -y matforge gallery --out ./out/gallery --size 512

# Run stdio MCP server confined to a workspace root
npx -y matforge mcp --root ./workspace
```

## Build from Source

```sh
# Native Rust binary
cargo build --release

# Standalone zero-WASI WebAssembly core (dist/matforge.wasm)
node scripts/build-wasm.mjs

# Node.js integration & isolated npm pack tests
npm run test:node
```

## Engine Targets

| Target | Normal Default | Packed Map | Extra Asset |
| --- | --- | --- | --- |
| `ue5` | `dx` (`-Y`) | `<name>_orm.png` (RGB8: `AO, Rough, Metal`) | `material-spec.json` |
| `unity` | `gl` (`+Y`) | `<name>_maskmap.png` (RGBA8: `Metal, AO, 255, 255-Rough`) | `material-spec.json` |
| `godot` | `gl` (`+Y`) | `<name>_orm.png` (RGB8: `AO, Rough, Metal`) | `<name>.tres` (`StandardMaterial3D`) |
| `gltf` | `gl` (`+Y`) | `<name>_metallic_roughness.png` (RGB8: `AO, Rough, Metal`) | `<name>.glb` (binary glTF 2.0 sphere) |

## Browser 3D Demo (`web/`)

Serve `web/` over any local static HTTP server after building the WASM core (`node scripts/build-wasm.mjs`) to preview all 12 presets and edit `.mf` scripts live in a zero-backend WebGL2 Cook-Torrance GGX viewport under strict CSP.

## License

MIT — Copyright (c) 2026 tony-sha.

# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-31

### Added

- **Zero-dependency pure-Rust procedural PBR engine**:
  - Empty `[dependencies]` in `Cargo.toml` and zero npm runtime/dev dependencies (`dependencies: {}`, `devDependencies: {}`).
  - Integer-period toroidal 2D lattice noise (Perlin/Value FBM) and wrap-around Voronoi/Worley patterns guaranteeing exact tileable wrapping.
  - Declarative `.mf` material DSL with layered blending, masks, color ramps, roughness/metallic ranges, wetness, and height blending.
  - 12 built-in studio presets: `wet_karst_cliff`, `mossy_cobblestone`, `indigo_woven_linen`, `woven_bamboo`, `weathered_ship_timber`, `patinated_bronze`, `damascus_steel`, `cracked_terracotta`, `wet_asphalt`, `carved_limestone`, `brushed_titanium`, and `glazed_ceramic`.
- **Multi-engine export (`--target ue5|unity|godot|gltf`)**:
  - `ue5` (default): DirectX `-Y` normal map, RGB8 ORM map (`AO, Rough, Metal`), and `material-spec.json`.
  - `unity`: OpenGL `+Y` normal map, RGBA8 MaskMap (`Metal, AO, 255, 255-Rough`), and `material-spec.json`.
  - `godot`: OpenGL `+Y` normal map, RGB8 ORM map, and `StandardMaterial3D` `.tres` resource.
  - `gltf`: OpenGL `+Y` normal map, MetallicRoughness RGB8 map, and self-contained binary `.glb` UV sphere with analytical tangents.
- **Standalone zero-import WebAssembly core (`dist/matforge.wasm`)**:
  - Targets `wasm32-unknown-unknown` with `0` WASI/host imports and stays under the `400 KiB` budget (`~361 KiB`).
- **Zero-dependency Node.js CLI & stdio MCP server (`npx -y matforge`)**:
  - Commands: `--version`, `spec`, `presets`, `build`, `check`, `gallery`, and `mcp`.
  - MCP tools: `matforge_spec`, `matforge_presets`, `matforge_build`, and `matforge_check` with strict `--root` containment and symlink/`..` traversal rejection.
- **Quantitative PBR self-check gates**:
  - `PBR_SEAM_DISCONTINUITY`, `PBR_ALBEDO_RANGE`, `PBR_NORMAL_INVALID`, and `PBR_ROUGHNESS_FLAT` evaluated directly on raw encoded map buffers.
- **Headless Cook-Torrance GGX studio renderer & zero-backend WebGL2 3D Studio (`web/`)**:
  - Generates `preview-sphere.png`, `preview-tiled-2x2.png`, `preview-quad.png`, and `gallery-12.png`.
  - Browser-based WebAssembly + pure WebGL2 interactive editor and ZIP exporter hosted on GitHub Pages under strict CSP with zero CDNs and zero backend.
- **Public open-source launch infrastructure**:
  - Bilingual documentation (`README.md` and `README.zh-CN.md`) and `skills/matforge/SKILL.md`.
  - GitHub Actions workflows for CI (`.github/workflows/ci.yml`), GitHub Pages (`.github/workflows/pages.yml`), and tagged releases (`.github/workflows/release.yml`).
  - Automated release regression suite (`tests/node/v010-release.test.mjs`).

[0.1.0]: https://github.com/tony-sha/matforge/releases/tag/v0.1.0

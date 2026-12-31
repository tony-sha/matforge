---
name: matforge
description: Generate seamless procedural PBR texture sets (UE5, Unity, Godot, glTF) and Cook-Torrance GGX studio previews with zero-dependency `matforge` (native Rust or `npx -y matforge` WASM).
---

# `matforge` Agent Skill

Use `matforge` to create deterministic, physically grounded, toroidal-seamless PBR materials without Blender, Substance Designer, or a GPU. Works identically via the native Rust binary or `npx -y matforge` (Node `>= 20`, powered by `dist/matforge.wasm`).

- Repository: https://github.com/tony-sha/matforge
- Live 3D Studio (WebAssembly + WebGL2): https://tony-sha.github.io/matforge/

## Workflow

1. Read the compact DSL spec (`<= 1,400` tokens):
   ```sh
   npx -y matforge spec
   ```
2. Build from a built-in flagship preset (12 available via `npx -y matforge presets`):
   ```sh
   npx -y matforge build --preset wet_karst_cliff --out ./out/karst --size 1024 --seed 42 --target ue5
   ```
   Or export for another engine (`--target ue5|unity|godot|gltf`):
   ```sh
   npx -y matforge build ./my_material.mf --out ./out/my_mat --size 1024 --target gltf
   ```
3. Inspect the generated diagnostic sheet (`preview-quad.png`) and `material-spec.json`.
   - `verdict` must be `"PASS"` (exit code `0`).
   - Normal convention defaults per target (`ue5` -> `dx`, `unity`/`godot`/`gltf` -> `gl`); override with `--normal dx|gl`.
   - Target outputs: `ue5` (`_orm.png`), `unity` (`_maskmap.png` RGBA8), `godot` (`_orm.png` + `.tres`), `gltf` (`_metallic_roughness.png` + binary `.glb` sphere).
4. Re-validate any existing material folder:
   ```sh
   npx -y matforge check --dir ./out/karst --json
   ```
5. Use MCP stdio mode for tool-based agents (strict `--root` containment):
   ```sh
   npx -y matforge mcp --root ./materials
   ```
   Exposed tools: `matforge_spec`, `matforge_presets`, `matforge_build` (supports `target`), `matforge_check`.

## Mandatory PBR Gates

- `PBR_SEAM_DISCONTINUITY`: wrap-edge L1 excess delta `<= 0.04` (8px burst `<= 0.12`) on Albedo, Normal, Height, and Roughness.
- `PBR_ALBEDO_RANGE`: `>= 98%` of dielectric pixels (`metallic < 0.2`) inside sRGB `[30..240]`.
- `PBR_NORMAL_INVALID`: `100%` of tangent-space normals have unit length `[0.92..1.08]`, zero NaN, and `Z > 0.5`.
- `PBR_ROUGHNESS_FLAT`: roughness standard deviation `>= 0.015` (unless `allow_flat_roughness: true`).

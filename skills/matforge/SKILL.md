---
name: matforge
description: Generate seamless procedural PBR texture sets (Albedo, Normal, ORM, 16-bit Height) and Cook-Torrance GGX studio previews with pure-Rust zero-dependency `matforge`.
---

# `matforge` Agent Skill

Use `matforge` to create deterministic, physically grounded, toroidal-seamless PBR materials without Blender, Substance Designer, or a GPU.

## Workflow

1. Read the compact DSL spec (`<= 1,400` tokens):
   ```sh
   matforge spec
   ```
2. Build from a built-in flagship preset (12 available via `matforge presets`):
   ```sh
   matforge build --preset wet_karst_cliff --out ./out/karst --size 1024 --seed 42 --normal dx
   ```
   Or build from a custom `.mf` material script:
   ```sh
   matforge build ./my_material.mf --out ./out/my_mat --size 1024 --normal gl
   ```
3. Inspect the generated diagnostic sheet (`preview-quad.png`) and `material-spec.json`.
   - `verdict` must be `"PASS"` (exit code `0`).
   - Use `--normal dx` for Unreal Engine (DirectX `-Y`, default) or `--normal gl` for Godot/Three.js/Blender (OpenGL `+Y`).
4. Re-validate any existing material folder:
   ```sh
   matforge check --dir ./out/karst --json
   ```
5. Use MCP stdio mode for tool-based agents (strict `--root` containment):
   ```sh
   matforge mcp --root ./materials
   ```
   Exposed tools: `matforge_spec`, `matforge_presets`, `matforge_build`, `matforge_check`.

## Mandatory PBR Gates

- `PBR_SEAM_DISCONTINUITY`: wrap-edge L1 gradient delta `<= 0.04` on Albedo, Normal, Height, and Roughness.
- `PBR_ALBEDO_RANGE`: `>= 98%` of dielectric pixels (`metallic < 0.2`) inside sRGB `[30..240]`.
- `PBR_NORMAL_INVALID`: `100%` of tangent-space normals have unit length `[0.92..1.08]`, zero NaN, and `Z > 0.5`.
- `PBR_ROUGHNESS_FLAT`: roughness standard deviation `>= 0.015` (unless `allow_flat_roughness: true`).

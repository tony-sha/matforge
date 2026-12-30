# matforge

Zero-dependency pure-Rust headless procedural PBR material & seamless texture engine for AI agents.

- **Pure Rust `std` only** — `[dependencies]` in `Cargo.toml` is completely empty.
- **Exact toroidal seamlessness** — exact integer-period 2D toroidal lattice noise (Perlin/Value FBM) and wrap-around Voronoi/Worley guarantee `0.0000` wrap discontinuity.
- **No GPU, Blender, or Substance Designer required** — multi-threaded CPU generation via `std::thread::scope`.
- **Engine-ready PBR outputs** — Albedo (`RGB8` sRGB), Normal (`RGB8` Linear, DX `-Y` or GL `+Y`), ORM (`RGB8` Linear: `R=AO, G=Roughness, B=Metallic`), Height (`Gray16` Linear), and `material-spec.json` (`v1`).
- **Built-in Cook-Torrance GGX studio renderer** — triplanar projection with tangent-projected UDN normals, 4×4 rotated-grid SSAA, 3-point procedural studio HDRI, ACES Filmic tone mapping, grounded contact shadow, anti-aliased SDF vector typography, `preview-sphere.png`, `preview-tiled-2x2.png`, `preview-quad.png`, and `gallery-12.png`.
- **Strict self-check & MCP safety** — 4 quantitative PBR gates and symlink/`..` traversal rejection with `--root` containment.

## Build

```sh
cargo build --release
```

## Quick Start

```sh
# Print compact agent-native DSL spec (<= 1,400 tokens)
./target/release/matforge spec

# List all 12 built-in studio presets
./target/release/matforge presets

# Build a material set + studio previews
./target/release/matforge build --preset patinated_bronze --out ./out/bronze --size 1024 --seed 42 --normal dx

# Re-validate an existing material directory
./target/release/matforge check --dir ./out/bronze --json

# Render all 12 flagship material spheres into gallery-12.png
./target/release/matforge gallery --out ./out/gallery --size 512

# Run stdio MCP server confined to a workspace root
./target/release/matforge mcp --root ./workspace
```

## License

MIT — Copyright (c) 2026 tony-sha.

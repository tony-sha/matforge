<div align="center">

[English](README.md) | **简体中文**

# matforge

**面向游戏管线、AI Agent 与浏览器的零依赖程序化 PBR 材质引擎。**

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Zero Dependencies](https://img.shields.io/badge/deps-0%20crates%20%2F%200%20npm-brightgreen.svg)](#零依赖架构)
[![WASM Size](https://img.shields.io/badge/WASM-361%20KiB%20%7C%200%20imports-orange.svg)](#零依赖架构)
[![Node >= 20](https://img.shields.io/badge/node-%3E%3D20-339933.svg)](package.json)
[![Live 3D Studio](https://img.shields.io/badge/live%20demo-3D%20PBR%20Studio-6f42c1.svg)](https://tony-sha.github.io/matforge/)

### [在线体验零后端 3D PBR 工作室 →](https://tony-sha.github.io/matforge/)

*100% 在浏览器本地通过 WebAssembly + 原生 WebGL2 运行——零后端、零 CDN、无需登录。*

</div>

---

## 视觉展示

以下全部渲染图均由 `matforge` v0.1.0 内置的确定性 `.mf` 预设直接生成，未使用任何外部贴图或 DCC 软件。

<table>
  <tr>
    <td align="center" width="50%">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/01-hero-damascus-sphere.png" alt="WebGL2 3D 工作室中的大马士革钢球体渲染" width="100%" />
      <br /><sub><b>大马士革钢（Damascus Steel）</b> — WebGL2 Cook-Torrance GGX 实时工作室</sub>
    </td>
    <td align="center" width="50%">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/04-glazed-ceramic-cube.png" alt="圆角立方体上的釉面陶瓷平滑三平面投影渲染" width="100%" />
      <br /><sub><b>釉面陶瓷（Glazed Ceramic）</b> — 平滑三平面投影圆角立方体</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/03-patinated-bronze-editor.png" alt="零后端浏览器工作室中的铜绿青铜 .mf 实时脚本编辑器" width="100%" />
      <br /><sub><b>实时 <code>.mf</code> DSL 编辑器</b> — WebAssembly 毫秒级重生成与 PBR 贴图预览</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="https://github.com/tony-sha/matforge/releases/download/v0.1.0/gallery-12.png" alt="12 套内置程序化 PBR 材质无头图集渲染" width="100%" />
      <br /><sub><b>12 套内置工作室预设</b> — 无头 CPU Cook-Torrance GGX 图集渲染</sub>
    </td>
  </tr>
</table>

## 核心特性

- **端到端零依赖** — `Cargo.toml` 的 `[dependencies]` 为空，`package.json` 的 `dependencies` / `devDependencies` 均为空，`wasm32-unknown-unknown` 核心具备 `0` 个 WASI/宿主导入（体积约 `361 KiB`）。
- **精确环形无缝平铺** — 整数周期二维环形晶格噪声（Perlin/Value FBM）与环绕式 Voronoi/Worley 保证四方连续无缝拼接。
- **多引擎一键导出** — 单条命令直出 Unreal Engine 5（`ue5`）、Unity URP/HDRP（`unity`）、Godot 4（`godot`）与 glTF 2.0（`gltf`，含独立二进制 `.glb`）。
- **无头跨平台运行** — 无需 GPU、Blender 或 Substance Designer；既可运行原生 Rust 二进制，也可在 Node `>= 20` 上直接 `npx -y matforge`。
- **量化 PBR 物理门禁** — 内置 4 项自动化检查，直接基于原始编码贴图缓冲验证无缝性、非金属反照率范围、单位切线空间法线与粗糙度变化。
- **原生适配 AI Agent（MCP + 紧凑规范）** — stdio MCP 服务自带严格 `--root` 目录隔离与软链接/`..` 越权拦截，并提供 `<= 1,400` tokens 的紧凑 DSL 规范。

## 快速上手（`npx`）

需要 Node.js `>= 20`（无需安装步骤或本地编译环境）。

```sh
# 查看全部 12 套内置工作室预设
npx -y matforge presets

# 为 glTF 2.0 构建材质包（同样支持 ue5、unity、godot）
npx -y matforge build --preset patinated_bronze --target gltf --out ./out

# 使用全部 4 项 PBR 门禁校验已有材质目录
npx -y matforge check --dir ./out

# 将 12 套预设批量渲染为 gallery-12.png
npx -y matforge gallery --size 512 --out ./gallery

# 启动限定在 ./materials 目录内的 stdio MCP 服务
npx -y matforge mcp --root ./materials
```

其他常用命令：

```sh
# 输出面向 Agent 的紧凑 DSL 规范（<= 1,400 tokens）
npx -y matforge spec

# 基于自定义 .mf 脚本构建 2K 材质并指定种子与法线约定
npx -y matforge build ./my_material.mf --out ./out --size 2048 --seed 42 --target ue5 --normal dx
```

### 内置预设（12 套）

`wet_karst_cliff` · `mossy_cobblestone` · `indigo_woven_linen` · `woven_bamboo` · `weathered_ship_timber` · `patinated_bronze` · `damascus_steel` · `cracked_terracotta` · `wet_asphalt` · `carved_limestone` · `brushed_titanium` · `glazed_ceramic`

## `.mf` 材质 DSL 示例

材质以纯文本脚本定义，天然适合 Git 版本管理与确定性复现：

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

## 引擎导出目标

| 目标 | 默认法线约定 | 通道打包贴图 | 附加资产 |
| --- | --- | --- | --- |
| `ue5`（默认） | `dx`（`-Y`） | `<name>_orm.png`（RGB8：`AO, Rough, Metal`） | `material-spec.json` |
| `unity` | `gl`（`+Y`） | `<name>_maskmap.png`（RGBA8：`Metal, AO, 255, 255-Rough`） | `material-spec.json` |
| `godot` | `gl`（`+Y`） | `<name>_orm.png`（RGB8：`AO, Rough, Metal`） | `<name>.tres`（`StandardMaterial3D`） |
| `gltf` | `gl`（`+Y`） | `<name>_metallic_roughness.png`（RGB8：`AO, Rough, Metal`） | `<name>.glb`（二进制 glTF 2.0 球体） |

任意目标均可通过 `--normal dx` 或 `--normal gl` 显式覆盖法线约定。

## 4 项物理 PBR 门禁

每次执行 `build` 与 `check` 都会直接对原始编码贴图缓冲运行 4 项门禁校验（`PASS` 退出码 `0`，`FAIL` 退出码 `1`）：

| 门禁 | 阈值 | 检查内容 |
| --- | --- | --- |
| `PBR_SEAM_DISCONTINUITY` | `mean <= 0.04 & burst8 <= 0.12` | 逐行逐列、逐像素逐通道检查 Albedo / Normal / Height / Roughness 环绕接缝的 L1 超额跳变 |
| `PBR_ALBEDO_RANGE` | `>= 98.0% in sRGB [30..240]` | 确保绝缘体像素（`metallic < 0.2`）落在物理合理的反照率区间内 |
| `PBR_NORMAL_INVALID` | `100% unit [0.92..1.08] & Z > 0.5` | 确保切线空间法线无 NaN、保持单位长度且朝外 |
| `PBR_ROUGHNESS_FLAT` | `stddev >= 0.015` | 确保粗糙度具备真实微表面变化（除非显式声明 `allow_flat_roughness: true`） |

## MCP Agent 集成

以沙箱化 stdio MCP 服务运行 `matforge`：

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

暴露工具：`matforge_spec`、`matforge_presets`、`matforge_build`（支持 `target`）以及 `matforge_check`。

可配合 [`skills/matforge/SKILL.md`](skills/matforge/SKILL.md) 直接作为 Agent 技能使用。

## 从源码构建

```sh
# 1. 原生 Rust Release 二进制
cargo build --release

# 2. 零导入 WebAssembly 核心（dist/matforge.wasm）
rustup target add wasm32-unknown-unknown
node scripts/build-wasm.mjs

# 3. 运行完整测试套件
cargo test --release
node tests/wasm-abi-smoke.mjs
npm run test:node
```

本地运行 3D 工作室时，只需将 `dist/matforge.wasm` 复制到 `web/matforge.wasm`，并用任意静态 HTTP 服务托管 `web/` 目录即可。

## 零依赖架构

| 层级 | 实现 | 依赖数 |
| --- | --- | --- |
| 核心引擎（`src/`） | 纯 Rust（2021 edition）：数学、噪声、DSL 解析、PBR 求值、PNG 编码、glTF `.glb` 导出、GGX 软件渲染 | `0` crates |
| WebAssembly（`dist/matforge.wasm`） | `wasm32-unknown-unknown` `cdylib` C ABI（约 `361 KiB`，低于 `400 KiB` 预算） | `0` imports |
| CLI 与 MCP（`bin/`、`js/`） | Node.js ESM（`>= 20`），仅使用 `node:*` 标准库 | `0` npm packages |
| 3D 工作室（`web/`） | 原生 HTML/CSS/JS + 纯 WebGL2 + 严格 CSP，零 CDN | `0` 前端包 |

## 变更日志与反馈

版本变更请查看 [CHANGELOG.md](CHANGELOG.md)；问题反馈与功能建议请前往 [GitHub Issues](https://github.com/tony-sha/matforge/issues)。

## 开源协议

[MIT](LICENSE) — Copyright (c) 2026 tony-sha.

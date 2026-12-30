//! 12 studio-quality built-in procedural PBR material presets written in the native `.mf` DSL.

use crate::dsl::{parse_script, MaterialDef};

#[derive(Debug, Clone, Copy)]
pub struct PresetInfo {
    pub name: &'static str,
    pub surface: &'static str,
    pub description: &'static str,
    pub script: &'static str,
}

pub const PRESETS: &[PresetInfo] = &[
    PresetInfo {
        name: "wet_karst_cliff",
        surface: "wet_rock",
        description: "Wet stratified karst cliff with dark crevices, mossy ledges & glistening water streaks",
        script: r##"material "wet_karst_cliff" {
  size: 1024
  tiling_cm: 240
  surface: wet_rock
  seed: 42
  normal: dx
  normal_strength: 6.6
  ao_strength: 0.94
}
layer rock = strata(scale: 3.0, warp: 0.62) {
  ramp("#2c3136", "#42494e", "#5b6266", "#757a79")
  rough: 0.48..0.84
  wet: 0.34
}
layer fractures = ridged(scale: 5.0, octaves: 5, warp: 0.32) {
  mask: noise(3.0, 0.28, 0.72)
  ramp("#282d32", "#4c5357", "#696e6d")
  rough: 0.42..0.78
  wet: 0.28
  height_blend: 0.42
  height_offset: -0.02
  blend: 0.78
}
layer moss = fbm(scale: 8.0, octaves: 4, warp: 0.25) {
  mask: cavity(0.18, 0.66) * noise(4.0, 0.34, 0.74)
  ramp("#304426", "#466032", "#5e783f")
  rough: 0.84..0.96
  height_blend: 0.22
  height_offset: 0.04
  blend: 0.84
}
layer sheen = fbm(scale: 3.0, octaves: 3, warp: 0.3) {
  mask: noise(2.0, 0.50, 0.80) * invert(height(0.70, 0.95))
  ramp("#333b41", "#464f56")
  rough: 0.07..0.18
  wet: 0.88
  height_blend: 0.0
  blend: 0.42
}
"##,
    },
    PresetInfo {
        name: "mossy_cobblestone",
        surface: "stone",
        description: "Irregular weathered flagstones with recessed dark mortar, lichen & lush green moss in seams",
        script: r##"material "mossy_cobblestone" {
  size: 1024
  tiling_cm: 200
  surface: stone
  seed: 108
  normal: dx
  normal_strength: 6.2
  ao_strength: 0.92
}
layer stones = cobble(cells: 7, mortar: 0.078, warp: 0.48) {
  ramp("#43403b", "#615c54", "#7f776c", "#988e80")
  rough: 0.54..0.86
  drive: height
}
layer variation = fbm(scale: 5.0, octaves: 4, warp: 0.2) {
  mask: invert(base_mask) * noise(3.0, 0.30, 0.78)
  ramp("#54524c", "#746e63", "#8b8170")
  rough: 0.50..0.82
  height_blend: 0.14
  blend: 0.52
}
layer moss = fbm(scale: 9.0, octaves: 4, warp: 0.3) {
  mask: base_mask * noise(4.0, 0.22, 0.68)
  ramp("#2c4022", "#435d2d", "#607839")
  rough: 0.80..0.95
  height_blend: 0.28
  height_offset: 0.07
  blend: 0.92
}
layer lichen = voronoi(cells: 16, jitter: 0.9, warp: 0.2) {
  mask: invert(base_mask) * noise(6.0, 0.58, 0.84)
  ramp("#6f7a58", "#8d9674")
  rough: 0.76..0.92
  height_blend: 0.08
  blend: 0.48
}
"##,
    },
    PresetInfo {
        name: "indigo_woven_linen",
        surface: "fabric",
        description: "Hand-loomed indigo/earth-dyed coarse linen warp-weft fabric with natural fiber micro-variation",
        script: r##"material "indigo_woven_linen" {
  size: 1024
  tiling_cm: 45
  surface: fabric
  seed: 77
  normal: dx
  normal_strength: 3.2
  ao_strength: 0.72
}
layer cloth = weave(threads_x: 34, threads_y: 34, bamboo: false) {
  ramp("#283a5c", "#354d75", "#46638f", "#607ca3")
  rough: 0.86..0.98
  drive: height
}
layer yarn_var = fbm(scale: 4.0, octaves: 4, warp: 0.15) {
  mask: invert(base_mask) * noise(5.0, 0.32, 0.78)
  ramp("#354e76", "#506c94", "#7186a0")
  rough: 0.88..0.98
  height_blend: 0.03
  blend: 0.42
}
layer sun_fade = fbm(scale: 2.0, octaves: 3, warp: 0.2) {
  mask: height(0.55, 0.96) * noise(3.0, 0.50, 0.86)
  ramp("#627896", "#7a8da6")
  rough: 0.90..0.99
  height_blend: 0.0
  blend: 0.26
}
"##,
    },
    PresetInfo {
        name: "woven_bamboo",
        surface: "wood",
        description: "Interlaced golden/aged bamboo strips with beveled nodes & woven depth",
        script: r##"material "woven_bamboo" {
  size: 1024
  tiling_cm: 80
  surface: wood
  seed: 204
  normal: dx
  normal_strength: 4.8
  ao_strength: 0.86
}
layer strips = weave(threads_x: 10, threads_y: 10, bamboo: true) {
  ramp("#5c4324", "#98713a", "#c29650", "#dbb56e")
  rough: 0.38..0.72
  drive: height
}
layer patina = fbm(scale: 5.0, octaves: 4, warp: 0.2) {
  mask: base_mask
  ramp("#3f2e1b", "#594126")
  rough: 0.74..0.92
  height_blend: 0.08
  blend: 0.76
}
layer polish = fbm(scale: 6.0, octaves: 3, warp: 0.1) {
  mask: height(0.58, 0.95) * noise(4.0, 0.28, 0.75)
  ramp("#c9a058", "#dfbe7d")
  rough: 0.24..0.44
  height_blend: 0.04
  blend: 0.36
}
"##,
    },
    PresetInfo {
        name: "weathered_ship_timber",
        surface: "wood",
        description: "Aged dark maritime planks with wood grain, plank joints, salt-bleach & damp seams",
        script: r##"material "weathered_ship_timber" {
  size: 1024
  tiling_cm: 180
  surface: wood
  seed: 311
  normal: dx
  normal_strength: 4.6
  ao_strength: 0.84
}
layer planks = wood(planks: 4, ring_scale: 8.0) {
  ramp("#3c2d22", "#523d2d", "#6d523c", "#87694f")
  rough: 0.56..0.88
  wet: 0.16
}
layer bleach = fbm(scale: 4.0, octaves: 4, warp: 0.25) {
  mask: height(0.45, 0.90) * noise(5.0, 0.38, 0.78)
  ramp("#7c6c5a", "#998874")
  rough: 0.76..0.94
  height_blend: 0.06
  blend: 0.42
}
layer damp_seams = fbm(scale: 6.0, octaves: 3, warp: 0.2) {
  mask: base_mask
  ramp("#2f261f", "#3e3228")
  rough: 0.36..0.62
  wet: 0.38
  height_blend: 0.10
  height_offset: -0.03
  blend: 0.68
}
"##,
    },
    PresetInfo {
        name: "patinated_bronze",
        surface: "metal",
        description: "Cast antique bronze with verdigris turquoise oxidation in cavities & worn metallic edges",
        script: r##"material "patinated_bronze" {
  size: 1024
  tiling_cm: 100
  surface: metal
  seed: 512
  normal: dx
  normal_strength: 4.2
  ao_strength: 0.80
}
layer bronze = metal_grain(scale: 3.0, mode: hammered) {
  ramp("#6d4a28", "#9c6d3c", "#c69254", "#dfb77b")
  rough: 0.22..0.46
  metal: 0.92..1.0
}
layer verdigris = fbm(scale: 5.0, octaves: 4, warp: 0.38) {
  mask: base_mask * noise(3.0, 0.22, 0.68)
  ramp("#2c7065", "#439485", "#65b0a0")
  rough: 0.68..0.90
  metal: 0.0..0.06
  height_blend: 0.16
  height_offset: 0.02
  blend: 0.94
}
layer worn_edges = ridged(scale: 4.0, octaves: 3, warp: 0.18) {
  mask: height(0.58, 0.94) * invert(base_mask)
  ramp("#c9995a", "#e4bf84")
  rough: 0.16..0.30
  metal: 0.96..1.0
  height_blend: 0.04
  blend: 0.58
}
"##,
    },
    PresetInfo {
        name: "damascus_steel",
        surface: "metal",
        description: "High-contrast folded Damascus wavy steel bands with brushed micro-grain & metallic sheen",
        script: r##"material "damascus_steel" {
  size: 1024
  tiling_cm: 50
  surface: metal
  seed: 888
  normal: dx
  normal_strength: 2.6
  ao_strength: 0.55
}
layer steel = metal_grain(scale: 3.0, mode: damascus) {
  ramp("#3f444c", "#767d87", "#b6bdc7", "#dce1e8")
  rough: 0.14..0.46
  metal: 0.95..1.0
  drive: height
}
layer acid_etch = metal_grain(scale: 5.0, mode: brushed) {
  mask: base_mask
  ramp("#2c3036", "#474c54")
  rough: 0.36..0.58
  metal: 0.88..0.96
  height_blend: 0.14
  blend: 0.68
}
layer specular_crest = fbm(scale: 8.0, octaves: 3, warp: 0.12) {
  mask: invert(base_mask)
  ramp("#cdd3db", "#e8ecf0")
  rough: 0.10..0.22
  metal: 0.98..1.0
  height_blend: 0.05
  blend: 0.50
}
"##,
    },
    PresetInfo {
        name: "cracked_terracotta",
        surface: "clay",
        description: "Sun-baked ochre terracotta clay with deep Voronoi desiccation cracks & dusty edges",
        script: r##"material "cracked_terracotta" {
  size: 1024
  tiling_cm: 160
  surface: clay
  seed: 606
  normal: dx
  normal_strength: 6.2
  ao_strength: 0.88
}
layer clay = cracks(cells: 6, width: 0.068) {
  ramp("#623624", "#985237", "#c16f4c", "#d68a63")
  rough: 0.78..0.96
  drive: height
}
layer ochre_dust = fbm(scale: 6.0, octaves: 4, warp: 0.25) {
  mask: height(0.55, 0.92) * noise(4.0, 0.34, 0.78)
  ramp("#cb8c63", "#dea47b")
  rough: 0.84..0.97
  height_blend: 0.06
  blend: 0.48
}
layer fissure_shadow = fbm(scale: 8.0, octaves: 3, warp: 0.2) {
  mask: base_mask
  ramp("#4c2c1f", "#5e3625")
  rough: 0.88..0.98
  height_blend: 0.08
  height_offset: -0.04
  blend: 0.80
}
"##,
    },
    PresetInfo {
        name: "wet_asphalt",
        surface: "asphalt",
        description: "Coarse mineral aggregate asphalt with glossy rain-puddle wetness patches",
        script: r##"material "wet_asphalt" {
  size: 1024
  tiling_cm: 220
  surface: asphalt
  seed: 909
  normal: dx
  normal_strength: 6.0
  ao_strength: 0.82
}
layer aggregate = fbm(scale: 20.0, octaves: 5, warp: 0.12) {
  ramp("#26282b", "#3a3d42", "#505459", "#696d73")
  rough: 0.56..0.90
}
layer tar_cracks = cracks(cells: 5, width: 0.032) {
  mask: self_mask * noise(3.0, 0.35, 0.72)
  ramp("#1f2023", "#2b2d30")
  rough: 0.32..0.55
  height_blend: 0.24
  height_offset: -0.06
  blend: 0.75
}
layer puddle = fbm(scale: 2.0, octaves: 4, warp: 0.48) {
  mask: noise(2.0, 0.40, 0.56) * invert(height(0.68, 0.96))
  ramp("#23272d", "#2c3138")
  rough: 0.04..0.10
  wet: 0.96
  height_blend: 0.48
  height_offset: -0.02
  blend: 0.94
}
"##,
    },
    PresetInfo {
        name: "carved_limestone",
        surface: "stone",
        description: "Warm travertine/limestone ashlar blocks with pitted pores & subtle mortar",
        script: r##"material "carved_limestone" {
  size: 1024
  tiling_cm: 220
  surface: stone
  seed: 414
  normal: dx
  normal_strength: 6.5
  ao_strength: 0.90
}
layer ashlar = bricks(cols: 3, rows: 6, mortar: 0.052, warp: 0.22) {
  ramp("#7c7161", "#a39682", "#c2b69f", "#d7cbb4")
  rough: 0.58..0.88
  drive: height
}
layer veining = strata(scale: 4.0, warp: 0.45) {
  mask: invert(base_mask) * noise(4.0, 0.25, 0.75)
  ramp("#998c78", "#cabda6")
  rough: 0.55..0.84
  height_blend: 0.14
  blend: 0.42
}
layer mortar = fbm(scale: 12.0, octaves: 3, warp: 0.15) {
  mask: base_mask
  ramp("#574f44", "#72685a")
  rough: 0.82..0.96
  height_blend: 0.10
  height_offset: -0.04
  blend: 0.82
}
"##,
    },
    PresetInfo {
        name: "brushed_titanium",
        surface: "metal",
        description: "Aerospace satin anisotropic brushed metal with machined micro-grooves",
        script: r##"material "brushed_titanium" {
  size: 1024
  tiling_cm: 60
  surface: metal
  seed: 707
  normal: dx
  normal_strength: 2.0
  ao_strength: 0.45
}
layer titanium = metal_grain(scale: 2.5, mode: brushed) {
  ramp("#8a919b", "#a5acb6", "#c0c6cf", "#d6dce3")
  rough: 0.20..0.42
  metal: 0.95..1.0
  drive: accent
}
layer wear = fbm(scale: 6.0, octaves: 3, warp: 0.12) {
  mask: noise(4.0, 0.42, 0.82)
  ramp("#959ca6", "#c8ced6")
  rough: 0.14..0.34
  metal: 0.96..1.0
  height_blend: 0.08
  blend: 0.35
}
layer scratches = metal_grain(scale: 3.0, mode: brushed) {
  mask: self_mask
  ramp("#6f757e", "#878e97")
  rough: 0.38..0.56
  metal: 0.90..0.98
  height_blend: 0.16
  height_offset: -0.02
  blend: 0.58
}
"##,
    },
    PresetInfo {
        name: "glazed_ceramic",
        surface: "ceramic",
        description: "Celadon/jade stoneware glaze with delicate dark craquelure crackle & glossy coat",
        script: r##"material "glazed_ceramic" {
  size: 1024
  tiling_cm: 40
  surface: ceramic
  seed: 369
  normal: dx
  normal_strength: 3.2
  ao_strength: 0.65
}
layer celadon = ceramic_glaze(cells: 9) {
  ramp("#3d6a60", "#5b8e80", "#7fb0a0", "#a2cab9")
  rough: 0.08..0.22
  metal: 0.0
  drive: accent
}
layer pooling = fbm(scale: 3.0, octaves: 3, warp: 0.35) {
  mask: noise(3.0, 0.36, 0.78)
  ramp("#497268", "#6d998c")
  rough: 0.06..0.18
  height_blend: 0.08
  blend: 0.42
}
layer craze = ceramic_glaze(cells: 9) {
  mask: base_mask
  ramp("#232927", "#363e3b")
  rough: 0.48..0.72
  height_blend: 0.18
  height_offset: -0.05
  blend: 0.88
}
"##,
    },
];

pub fn find_preset(name: &str) -> Option<&'static PresetInfo> {
    PRESETS.iter().find(|p| p.name == name)
}

pub fn load_preset(name: &str) -> Result<MaterialDef, String> {
    let info = find_preset(name).ok_or_else(|| {
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        format!("unknown preset '{}'. Available: {}", name, names.join(", "))
    })?;
    parse_script(info.script).map_err(|e| format!("preset '{}' parse error: {}", name, e))
}

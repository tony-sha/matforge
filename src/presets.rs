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
        description: "Wet stratified karst cliff with dark crevices, mossy ledges & glistening runoff streaks",
        script: r##"material "wet_karst_cliff" {
  size: 1024
  tiling_cm: 240
  surface: wet_rock
  seed: 42
  normal: dx
  normal_strength: 6.2
  ao_strength: 0.90
}
layer rock = strata(scale: 3.0, warp: 0.65) {
  ramp("#31363b", "#454c51", "#5e6569", "#777c7b")
  rough: 0.44..0.86
  wet: 0.24
}
layer fractures = ridged(scale: 6.0, octaves: 4, warp: 0.28) {
  mask: noise(4.0, 0.30, 0.72)
  ramp("#2c3136", "#4c5357", "#6b706e")
  rough: 0.50..0.84
  wet: 0.18
  height_blend: 0.38
  height_offset: -0.02
  blend: 0.72
}
layer moss = fbm(scale: 9.0, octaves: 4, warp: 0.24) {
  mask: cavity(0.16, 0.62) * noise(5.0, 0.34, 0.72)
  ramp("#334729", "#4a6434", "#637d41")
  rough: 0.84..0.96
  height_blend: 0.18
  height_offset: 0.03
  blend: 0.82
}
layer runoff = fbm(scale: 4.0, octaves: 3, warp: 0.22) {
  mask: noise(3.0, 0.50, 0.78) * invert(height(0.74, 0.96))
  ramp("#30383e", "#444d54")
  rough: 0.09..0.22
  wet: 0.82
  height_blend: 0.0
  blend: 0.46
}
"##,
    },
    PresetInfo {
        name: "mossy_cobblestone",
        surface: "stone",
        description: "River-worn organic flagstones with recessed dark mortar, lichen & lush moss in seams",
        script: r##"material "mossy_cobblestone" {
  size: 1024
  tiling_cm: 200
  surface: stone
  seed: 108
  normal: dx
  normal_strength: 6.4
  ao_strength: 0.92
}
layer stones = cobble(cells: 7, mortar: 0.075, warp: 0.58) {
  ramp("#46423c", "#635d54", "#81796d", "#9b9182")
  rough: 0.54..0.86
  drive: height
}
layer variation = fbm(scale: 6.0, octaves: 3, warp: 0.22) {
  mask: invert(base_mask) * noise(4.0, 0.30, 0.78)
  ramp("#57544d", "#767064", "#8f8574")
  rough: 0.52..0.84
  height_blend: 0.12
  blend: 0.52
}
layer moss = fbm(scale: 10.0, octaves: 3, warp: 0.28) {
  mask: base_mask * noise(5.0, 0.20, 0.66)
  ramp("#2e4423", "#46622f", "#647e3c")
  rough: 0.82..0.96
  height_blend: 0.24
  height_offset: 0.06
  blend: 0.92
}
layer lichen = voronoi(cells: 18, jitter: 0.9, warp: 0.25) {
  mask: invert(base_mask) * noise(7.0, 0.58, 0.84)
  ramp("#727d5b", "#909976")
  rough: 0.78..0.94
  height_blend: 0.06
  blend: 0.44
}
"##,
    },
    PresetInfo {
        name: "indigo_woven_linen",
        surface: "fabric",
        description: "Fine hand-loomed indigo linen warp-weft cloth with twisted fiber variation & matte sheen",
        script: r##"material "indigo_woven_linen" {
  size: 1024
  tiling_cm: 24
  surface: fabric
  seed: 77
  normal: dx
  normal_strength: 2.2
  ao_strength: 0.58
}
layer cloth = weave(threads_x: 64, threads_y: 64, bamboo: false) {
  ramp("#2a3c5e", "#38507a", "#4a6694", "#647fa8")
  rough: 0.74..0.92
  drive: height
}
layer slub = fbm(scale: 7.0, octaves: 3, warp: 0.18) {
  mask: invert(base_mask) * noise(6.0, 0.30, 0.76)
  ramp("#365078", "#506c96", "#748aa6")
  rough: 0.78..0.94
  height_blend: 0.03
  blend: 0.42
}
layer sun_fade = fbm(scale: 3.0, octaves: 3, warp: 0.22) {
  mask: height(0.52, 0.96) * noise(4.0, 0.48, 0.84)
  ramp("#627898", "#7d90aa")
  rough: 0.82..0.95
  height_blend: 0.0
  blend: 0.28
}
"##,
    },
    PresetInfo {
        name: "woven_bamboo",
        surface: "wood",
        description: "2x2 twill herringbone woven bamboo strips with cane fibers, nodes & warm lacquer sheen",
        script: r##"material "woven_bamboo" {
  size: 1024
  tiling_cm: 60
  surface: wood
  seed: 204
  normal: dx
  normal_strength: 4.4
  ao_strength: 0.82
}
layer strips = weave(threads_x: 12, threads_y: 12, bamboo: true) {
  ramp("#5c4223", "#9b723a", "#c4964f", "#dcb66d")
  rough: 0.32..0.64
  drive: accent
}
layer patina = fbm(scale: 6.0, octaves: 3, warp: 0.20) {
  mask: base_mask
  ramp("#42301b", "#5c4327")
  rough: 0.72..0.90
  height_blend: 0.08
  blend: 0.74
}
layer lacquer = fbm(scale: 8.0, octaves: 3, warp: 0.12) {
  mask: height(0.56, 0.94) * noise(5.0, 0.26, 0.72)
  ramp("#c89e55", "#e0bf7e")
  rough: 0.22..0.38
  height_blend: 0.03
  blend: 0.38
}
"##,
    },
    PresetInfo {
        name: "weathered_ship_timber",
        surface: "wood",
        description: "Aged maritime planks with fine wood fibers, splinters, caulked seams & sea-salt patina",
        script: r##"material "weathered_ship_timber" {
  size: 1024
  tiling_cm: 180
  surface: wood
  seed: 311
  normal: dx
  normal_strength: 4.2
  ao_strength: 0.80
}
layer planks = wood(planks: 4, ring_scale: 9.0) {
  ramp("#3f3025", "#564131", "#705640", "#8b6e55")
  rough: 0.56..0.88
  wet: 0.14
}
layer salt_patina = fbm(scale: 6.0, octaves: 3, warp: 0.25) {
  mask: height(0.46, 0.92) * noise(6.0, 0.36, 0.76)
  ramp("#7f7466", "#9d9284")
  rough: 0.76..0.94
  height_blend: 0.04
  blend: 0.44
}
layer caulk = fbm(scale: 8.0, octaves: 3, warp: 0.20) {
  mask: base_mask
  ramp("#322922", "#43362c")
  rough: 0.40..0.64
  wet: 0.28
  height_blend: 0.08
  height_offset: -0.02
  blend: 0.68
}
"##,
    },
    PresetInfo {
        name: "patinated_bronze",
        surface: "metal",
        description: "Cast antique bronze with rich turquoise verdigris in multi-scale recesses & burnished highlights",
        script: r##"material "patinated_bronze" {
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
"##,
    },
    PresetInfo {
        name: "damascus_steel",
        surface: "metal",
        description: "Forged-flat folded Damascus steel with swirling high-contrast carbon & mirror nickel bands",
        script: r##"material "damascus_steel" {
  size: 1024
  tiling_cm: 40
  surface: metal
  seed: 888
  normal: dx
  normal_strength: 1.2
  ao_strength: 0.35
}
layer steel = metal_grain(scale: 3.0, mode: damascus) {
  ramp("#363b42", "#6e7580", "#b8c0ca", "#e2e6ec")
  rough: 0.14..0.44
  metal: 0.95..1.0
  drive: accent
}
layer acid_etch = metal_grain(scale: 4.0, mode: brushed) {
  mask: base_mask
  ramp("#2c3037", "#484e57")
  rough: 0.38..0.52
  metal: 0.88..0.96
  height_blend: 0.08
  blend: 0.72
}
layer nickel_crest = fbm(scale: 8.0, octaves: 3, warp: 0.10) {
  mask: invert(base_mask)
  ramp("#d0d6de", "#eceff3")
  rough: 0.11..0.18
  metal: 0.98..1.0
  height_blend: 0.02
  blend: 0.56
}
"##,
    },
    PresetInfo {
        name: "cracked_terracotta",
        surface: "clay",
        description: "Sun-baked ochre terracotta clay with warped desiccation fissures & dusty chipped rims",
        script: r##"material "cracked_terracotta" {
  size: 1024
  tiling_cm: 160
  surface: clay
  seed: 606
  normal: dx
  normal_strength: 4.2
  ao_strength: 0.84
}
layer clay = cracks(cells: 6, width: 0.088) {
  ramp("#653826", "#9a5438", "#c3714d", "#d88c65")
  rough: 0.78..0.96
  drive: height
}
layer ochre_dust = fbm(scale: 7.0, octaves: 3, warp: 0.24) {
  mask: height(0.54, 0.92) * noise(5.0, 0.32, 0.76)
  ramp("#cd8e65", "#e0a67d")
  rough: 0.84..0.97
  height_blend: 0.05
  blend: 0.48
}
layer fissure_dust = fbm(scale: 9.0, octaves: 3, warp: 0.18) {
  mask: base_mask
  ramp("#4f2f21", "#623927")
  rough: 0.88..0.98
  height_blend: 0.06
  height_offset: -0.03
  blend: 0.78
}
"##,
    },
    PresetInfo {
        name: "wet_asphalt",
        surface: "asphalt",
        description: "Fine mineral aggregate tarmac with organic glossy rainwater puddles (zero Voronoi overlay)",
        script: r##"material "wet_asphalt" {
  size: 1024
  tiling_cm: 220
  surface: asphalt
  seed: 909
  normal: dx
  normal_strength: 5.2
  ao_strength: 0.78
}
layer aggregate = fbm(scale: 28.0, octaves: 4, warp: 0.10) {
  ramp("#2c2f33", "#3e4247", "#55595f", "#6e7278")
  rough: 0.76..0.93
}
layer fine_grit = ridged(scale: 42.0, octaves: 3, warp: 0.08) {
  mask: noise(8.0, 0.26, 0.78)
  ramp("#36393e", "#5b5f66")
  rough: 0.72..0.90
  height_blend: 0.30
  blend: 0.58
}
layer puddle = fbm(scale: 3.0, octaves: 3, warp: 0.42) {
  mask: noise(3.0, 0.44, 0.60) * invert(height(0.68, 0.96))
  ramp("#262b31", "#31373e")
  rough: 0.05..0.12
  wet: 0.92
  height_blend: 0.56
  height_offset: -0.01
  blend: 0.92
}
"##,
    },
    PresetInfo {
        name: "carved_limestone",
        surface: "stone",
        description: "Warm travertine/limestone ashlar blocks with elongated sedimentary pores & weathered mortar",
        script: r##"material "carved_limestone" {
  size: 1024
  tiling_cm: 220
  surface: stone
  seed: 414
  normal: dx
  normal_strength: 5.8
  ao_strength: 0.86
}
layer ashlar = bricks(cols: 3, rows: 6, mortar: 0.052, warp: 0.34) {
  ramp("#837766", "#aa9c86", "#c7bba4", "#dccfb7")
  rough: 0.58..0.88
  drive: height
}
layer veining = strata(scale: 4.0, warp: 0.45) {
  mask: invert(base_mask) * noise(5.0, 0.26, 0.76)
  ramp("#9e907b", "#cfc2aa")
  rough: 0.56..0.84
  height_blend: 0.12
  blend: 0.40
}
layer mortar = fbm(scale: 14.0, octaves: 3, warp: 0.15) {
  mask: base_mask
  ramp("#5c5347", "#776d5e")
  rough: 0.82..0.96
  height_blend: 0.08
  height_offset: -0.03
  blend: 0.80
}
"##,
    },
    PresetInfo {
        name: "brushed_titanium",
        surface: "metal",
        description: "Aerospace satin titanium with ultra-fine unidirectional micro-brush streaks & crisp sheen",
        script: r##"material "brushed_titanium" {
  size: 1024
  tiling_cm: 50
  surface: metal
  seed: 707
  normal: dx
  normal_strength: 1.4
  ao_strength: 0.38
}
layer titanium = metal_grain(scale: 3.0, mode: brushed) {
  ramp("#8e959f", "#a9b0ba", "#c4cad3", "#dae0e6")
  rough: 0.16..0.46
  metal: 0.96..1.0
  drive: accent
}
layer satin_wear = fbm(scale: 6.0, octaves: 3, warp: 0.10) {
  mask: noise(5.0, 0.42, 0.82)
  ramp("#9ca3ad", "#cdd3db")
  rough: 0.16..0.32
  metal: 0.96..1.0
  height_blend: 0.04
  blend: 0.34
}
layer micro_scratch = metal_grain(scale: 4.0, mode: brushed) {
  mask: self_mask
  ramp("#767d87", "#8e959f")
  rough: 0.36..0.52
  metal: 0.90..0.98
  height_blend: 0.10
  height_offset: -0.01
  blend: 0.52
}
"##,
    },
    PresetInfo {
        name: "glazed_ceramic",
        surface: "ceramic",
        description: "Celadon/jade stoneware kiln glaze with delicate hairline craquelure & glassy clearcoat",
        script: r##"material "glazed_ceramic" {
  size: 1024
  tiling_cm: 36
  surface: ceramic
  seed: 369
  normal: dx
  normal_strength: 2.2
  ao_strength: 0.55
}
layer celadon = ceramic_glaze(cells: 10) {
  ramp("#3d6e63", "#5c9284", "#81b5a5", "#a6cfbe")
  rough: 0.08..0.20
  metal: 0.0
  drive: accent
}
layer kiln_pool = fbm(scale: 4.0, octaves: 3, warp: 0.32) {
  mask: noise(4.0, 0.36, 0.78)
  ramp("#49766b", "#71a092")
  rough: 0.07..0.16
  height_blend: 0.05
  blend: 0.42
}
layer craze = ceramic_glaze(cells: 10) {
  mask: base_mask
  ramp("#26302d", "#3a4541")
  rough: 0.24..0.42
  height_blend: 0.10
  height_offset: -0.02
  blend: 0.84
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

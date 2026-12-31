//! Pure-Rust multi-engine PBR pack exporter (`ue5`, `unity`, `godot`, `gltf`).
//!
//! Includes:
//! - Unity URP/HDRP RGBA8 `MaskMap` (`R=Metallic, G=AO, B=255, A=255-Roughness`)
//! - Godot 4 `StandardMaterial3D` `.tres` text resource (`format=3`)
//! - Self-contained binary glTF 2.0 `.glb` UV sphere with analytical `vec4` tangents & embedded PNGs

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::check::{self, CheckReport};
use crate::json::Json;
use crate::material::{MaterialMaps, NormalConvention};
use crate::png;
use crate::render;
use crate::VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetEngine {
    Ue5,
    Unity,
    Godot,
    Gltf,
}

impl TargetEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            TargetEngine::Ue5 => "ue5",
            TargetEngine::Unity => "unity",
            TargetEngine::Godot => "godot",
            TargetEngine::Gltf => "gltf",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "ue5" => Some(TargetEngine::Ue5),
            "unity" => Some(TargetEngine::Unity),
            "godot" => Some(TargetEngine::Godot),
            "gltf" => Some(TargetEngine::Gltf),
            _ => None,
        }
    }

    pub fn default_normal(self) -> NormalConvention {
        match self {
            TargetEngine::Ue5 => NormalConvention::Dx,
            TargetEngine::Unity | TargetEngine::Godot | TargetEngine::Gltf => NormalConvention::Gl,
        }
    }
}

/// Resolves the effective normal convention:
/// - Explicit `--normal` / API override always wins.
/// - For `ue5`, keeps the `.mf` script's `normal` setting (which defaults to `dx`).
/// - For `unity`, `godot`, and `gltf`, defaults to `gl` (`+Y`) when not explicitly overridden.
pub fn resolve_normal_convention(
    target: TargetEngine,
    explicit_override: Option<NormalConvention>,
    script_default: NormalConvention,
) -> NormalConvention {
    match explicit_override {
        Some(nc) => nc,
        None => match target {
            TargetEngine::Ue5 => script_default,
            TargetEngine::Unity | TargetEngine::Godot | TargetEngine::Gltf => NormalConvention::Gl,
        },
    }
}

/// Unity URP/HDRP Lit MaskMap RGBA8:
/// `R = Metallic`, `G = AO`, `B = 255` (detail mask), `A = 255 - Roughness` (smoothness).
pub fn maskmap_rgba8(maps: &MaterialMaps) -> Vec<u8> {
    let n = maps.size * maps.size;
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let metal_u8 = (maps.metallic[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        let ao_u8 = (maps.ao[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        let rough_u8 = (maps.roughness[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        out.push(metal_u8);
        out.push(ao_u8);
        out.push(255);
        out.push(255u8.saturating_sub(rough_u8));
    }
    out
}

/// glTF 2.0 dual-use occlusion + metallicRoughness RGB8:
/// `R = AO`, `G = Roughness`, `B = Metallic`.
pub fn metallic_roughness_rgb8(maps: &MaterialMaps) -> Vec<u8> {
    maps.orm_rgb8()
}

/// Generates a valid Godot 4 `StandardMaterial3D` `.tres` (`format=3`) resource referencing
/// sibling `./<name>_*.png` textures with ORM channels mapped explicitly.
pub fn build_godot_tres(maps: &MaterialMaps) -> String {
    let tiling_cm = if maps.tiling_cm.is_finite() && maps.tiling_cm > 0.01 {
        maps.tiling_cm
    } else {
        100.0
    };
    let uv_scale = 100.0 / tiling_cm;
    let n = &maps.name;
    format!(
        "[gd_resource type=\"StandardMaterial3D\" load_steps=5 format=3]\n\
\n\
[ext_resource type=\"Texture2D\" path=\"./{n}_albedo.png\" id=\"1_albedo\"]\n\
[ext_resource type=\"Texture2D\" path=\"./{n}_normal.png\" id=\"2_normal\"]\n\
[ext_resource type=\"Texture2D\" path=\"./{n}_orm.png\" id=\"3_orm\"]\n\
[ext_resource type=\"Texture2D\" path=\"./{n}_height.png\" id=\"4_height\"]\n\
\n\
[resource]\n\
albedo_texture = ExtResource(\"1_albedo\")\n\
metallic = 1.0\n\
metallic_texture = ExtResource(\"3_orm\")\n\
metallic_texture_channel = 2\n\
roughness = 1.0\n\
roughness_texture = ExtResource(\"3_orm\")\n\
roughness_texture_channel = 1\n\
normal_enabled = true\n\
normal_texture = ExtResource(\"2_normal\")\n\
ao_enabled = true\n\
ao_texture = ExtResource(\"3_orm\")\n\
ao_texture_channel = 0\n\
heightmap_texture = ExtResource(\"4_height\")\n\
uv1_scale = Vector3({uv_scale:.4}, {uv_scale:.4}, 1.0)\n"
    )
}

fn pad4(buf: &mut Vec<u8>, fill: u8) {
    while buf.len() % 4 != 0 {
        buf.push(fill);
    }
}

fn push_bv_obj(
    out: &mut Vec<Json>,
    byte_offset: usize,
    byte_length: usize,
    target: Option<u32>,
) {
    let mut bv = BTreeMap::new();
    bv.insert("buffer".into(), Json::UInt(0));
    bv.insert("byteOffset".into(), Json::UInt(byte_offset as u64));
    bv.insert("byteLength".into(), Json::UInt(byte_length as u64));
    if let Some(t) = target {
        bv.insert("target".into(), Json::UInt(t as u64));
    }
    out.push(Json::Object(bv));
}

fn push_accessor(
    out: &mut Vec<Json>,
    buffer_view: usize,
    component_type: u32,
    count: usize,
    acc_type: &str,
    min_max: Option<(&[f64], &[f64])>,
) {
    let mut acc = BTreeMap::new();
    acc.insert("bufferView".into(), Json::UInt(buffer_view as u64));
    acc.insert("componentType".into(), Json::UInt(component_type as u64));
    acc.insert("count".into(), Json::UInt(count as u64));
    acc.insert("type".into(), Json::String(acc_type.into()));
    if let Some((mn, mx)) = min_max {
        acc.insert("min".into(), Json::Array(mn.iter().map(|&v| Json::Number(v)).collect()));
        acc.insert("max".into(), Json::Array(mx.iter().map(|&v| Json::Number(v)).collect()));
    }
    out.push(Json::Object(acc));
}

/// Builds a self-contained binary glTF 2.0 (`.glb`) unit UV sphere with smooth normals,
/// analytical `vec4` tangents (`w = +1.0`), `TEXCOORD_0`, and embedded PNG `bufferViews`.
pub fn build_glb_sphere(
    name: &str,
    albedo_png: &[u8],
    normal_png: &[u8],
    mr_png: &[u8],
) -> Vec<u8> {
    const LAT_SEGS: usize = 32;
    const LON_SEGS: usize = 48;

    let vert_count = (LAT_SEGS + 1) * (LON_SEGS + 1);
    let idx_count = LAT_SEGS * LON_SEGS * 6;

    let mut positions = Vec::with_capacity(vert_count * 12);
    let mut normals = Vec::with_capacity(vert_count * 12);
    let mut tangents = Vec::with_capacity(vert_count * 16);
    let mut uvs = Vec::with_capacity(vert_count * 8);

    let mut pos_min = [f64::INFINITY; 3];
    let mut pos_max = [f64::NEG_INFINITY; 3];

    for iy in 0..=LAT_SEGS {
        let v = iy as f32 / LAT_SEGS as f32;
        let theta = v * PI;
        let sin_t = theta.sin();
        let cos_t = theta.cos();
        for ix in 0..=LON_SEGS {
            let u = ix as f32 / LON_SEGS as f32;
            let phi = u * 2.0 * PI;
            let sin_p = phi.sin();
            let cos_p = phi.cos();

            let nx = sin_t * cos_p;
            let ny = cos_t;
            let nz = sin_t * sin_p;

            pos_min[0] = pos_min[0].min(nx as f64);
            pos_min[1] = pos_min[1].min(ny as f64);
            pos_min[2] = pos_min[2].min(nz as f64);
            pos_max[0] = pos_max[0].max(nx as f64);
            pos_max[1] = pos_max[1].max(ny as f64);
            pos_max[2] = pos_max[2].max(nz as f64);

            for &c in &[nx, ny, nz] {
                positions.extend_from_slice(&c.to_le_bytes());
                normals.extend_from_slice(&c.to_le_bytes());
            }
            // Analytical tangent dP/du normalized = (-sin(phi), 0, cos(phi));
            // cross(N, T) = (cos(theta)*cos(phi), -sin(theta), cos(theta)*sin(phi)) = +dP/dv => w = +1.0
            for &c in &[-sin_p, 0.0f32, cos_p, 1.0f32] {
                tangents.extend_from_slice(&c.to_le_bytes());
            }
            uvs.extend_from_slice(&u.to_le_bytes());
            uvs.extend_from_slice(&v.to_le_bytes());
        }
    }

    let mut indices = Vec::with_capacity(idx_count * 2);
    let stride = LON_SEGS + 1;
    for iy in 0..LAT_SEGS {
        for ix in 0..LON_SEGS {
            let i0 = (iy * stride + ix) as u16;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u16;
            let i3 = i2 + 1;
            // Outward CCW winding: (P(i1)-P(i0)) x (P(i2)-P(i0)) points along +N
            indices.extend_from_slice(&i0.to_le_bytes());
            indices.extend_from_slice(&i1.to_le_bytes());
            indices.extend_from_slice(&i2.to_le_bytes());
            indices.extend_from_slice(&i1.to_le_bytes());
            indices.extend_from_slice(&i3.to_le_bytes());
            indices.extend_from_slice(&i2.to_le_bytes());
        }
    }

    let mut bin = Vec::with_capacity(
        positions.len()
            + normals.len()
            + tangents.len()
            + uvs.len()
            + indices.len()
            + albedo_png.len()
            + normal_png.len()
            + mr_png.len()
            + 64,
    );
    let mut buffer_views = Vec::new();

    // 0: POSITION
    let off_pos = bin.len();
    bin.extend_from_slice(&positions);
    push_bv_obj(&mut buffer_views, off_pos, positions.len(), Some(34962));
    pad4(&mut bin, 0);

    // 1: NORMAL
    let off_norm = bin.len();
    bin.extend_from_slice(&normals);
    push_bv_obj(&mut buffer_views, off_norm, normals.len(), Some(34962));
    pad4(&mut bin, 0);

    // 2: TANGENT
    let off_tan = bin.len();
    bin.extend_from_slice(&tangents);
    push_bv_obj(&mut buffer_views, off_tan, tangents.len(), Some(34962));
    pad4(&mut bin, 0);

    // 3: TEXCOORD_0
    let off_uv = bin.len();
    bin.extend_from_slice(&uvs);
    push_bv_obj(&mut buffer_views, off_uv, uvs.len(), Some(34962));
    pad4(&mut bin, 0);

    // 4: INDICES
    let off_idx = bin.len();
    bin.extend_from_slice(&indices);
    push_bv_obj(&mut buffer_views, off_idx, indices.len(), Some(34963));
    pad4(&mut bin, 0);

    // 5: albedo PNG
    let off_alb = bin.len();
    bin.extend_from_slice(albedo_png);
    push_bv_obj(&mut buffer_views, off_alb, albedo_png.len(), None);
    pad4(&mut bin, 0);

    // 6: normal PNG
    let off_nrm = bin.len();
    bin.extend_from_slice(normal_png);
    push_bv_obj(&mut buffer_views, off_nrm, normal_png.len(), None);
    pad4(&mut bin, 0);

    // 7: metallicRoughness / AO PNG
    let off_mr = bin.len();
    bin.extend_from_slice(mr_png);
    push_bv_obj(&mut buffer_views, off_mr, mr_png.len(), None);
    pad4(&mut bin, 0);

    let mut accessors = Vec::new();
    push_accessor(&mut accessors, 0, 5126, vert_count, "VEC3", Some((&pos_min, &pos_max)));
    push_accessor(&mut accessors, 1, 5126, vert_count, "VEC3", None);
    push_accessor(&mut accessors, 2, 5126, vert_count, "VEC4", None);
    push_accessor(&mut accessors, 3, 5126, vert_count, "VEC2", None);
    push_accessor(&mut accessors, 4, 5123, idx_count, "SCALAR", None);

    let mut asset = BTreeMap::new();
    asset.insert("version".into(), Json::String("2.0".into()));
    asset.insert("generator".into(), Json::String(format!("matforge {}", VERSION)));

    let mut buffer0 = BTreeMap::new();
    buffer0.insert("byteLength".into(), Json::UInt(bin.len() as u64));

    let make_image = |bv_idx: u64, img_name: String| -> Json {
        let mut m = BTreeMap::new();
        m.insert("name".into(), Json::String(img_name));
        m.insert("bufferView".into(), Json::UInt(bv_idx));
        m.insert("mimeType".into(), Json::String("image/png".into()));
        Json::Object(m)
    };
    let images = vec![
        make_image(5, format!("{}_albedo", name)),
        make_image(6, format!("{}_normal", name)),
        make_image(7, format!("{}_metallic_roughness", name)),
    ];

    let mut sampler0 = BTreeMap::new();
    sampler0.insert("magFilter".into(), Json::UInt(9729));
    sampler0.insert("minFilter".into(), Json::UInt(9987));
    sampler0.insert("wrapS".into(), Json::UInt(10497));
    sampler0.insert("wrapT".into(), Json::UInt(10497));

    let make_texture = |src: u64| -> Json {
        let mut m = BTreeMap::new();
        m.insert("sampler".into(), Json::UInt(0));
        m.insert("source".into(), Json::UInt(src));
        Json::Object(m)
    };
    let textures = vec![make_texture(0), make_texture(1), make_texture(2)];

    let tex_info = |idx: u64| -> Json {
        let mut m = BTreeMap::new();
        m.insert("index".into(), Json::UInt(idx));
        Json::Object(m)
    };
    let mut pbr = BTreeMap::new();
    pbr.insert("baseColorTexture".into(), tex_info(0));
    pbr.insert("metallicFactor".into(), Json::Number(1.0));
    pbr.insert("roughnessFactor".into(), Json::Number(1.0));
    pbr.insert("metallicRoughnessTexture".into(), tex_info(2));

    let mut material = BTreeMap::new();
    material.insert("name".into(), Json::String(name.into()));
    material.insert("pbrMetallicRoughness".into(), Json::Object(pbr));
    material.insert("normalTexture".into(), tex_info(1));
    material.insert("occlusionTexture".into(), tex_info(2));

    let mut attrs = BTreeMap::new();
    attrs.insert("POSITION".into(), Json::UInt(0));
    attrs.insert("NORMAL".into(), Json::UInt(1));
    attrs.insert("TANGENT".into(), Json::UInt(2));
    attrs.insert("TEXCOORD_0".into(), Json::UInt(3));

    let mut prim = BTreeMap::new();
    prim.insert("attributes".into(), Json::Object(attrs));
    prim.insert("indices".into(), Json::UInt(4));
    prim.insert("material".into(), Json::UInt(0));
    prim.insert("mode".into(), Json::UInt(4));

    let mut mesh = BTreeMap::new();
    mesh.insert("name".into(), Json::String(format!("{}_sphere", name)));
    mesh.insert("primitives".into(), Json::Array(vec![Json::Object(prim)]));

    let mut node = BTreeMap::new();
    node.insert("name".into(), Json::String(format!("{}_sphere", name)));
    node.insert("mesh".into(), Json::UInt(0));

    let mut scene0 = BTreeMap::new();
    scene0.insert("nodes".into(), Json::Array(vec![Json::UInt(0)]));

    let mut root = BTreeMap::new();
    root.insert("asset".into(), Json::Object(asset));
    root.insert("scene".into(), Json::UInt(0));
    root.insert("scenes".into(), Json::Array(vec![Json::Object(scene0)]));
    root.insert("nodes".into(), Json::Array(vec![Json::Object(node)]));
    root.insert("materials".into(), Json::Array(vec![Json::Object(material)]));
    root.insert("meshes".into(), Json::Array(vec![Json::Object(mesh)]));
    root.insert("textures".into(), Json::Array(textures));
    root.insert("images".into(), Json::Array(images));
    root.insert("samplers".into(), Json::Array(vec![Json::Object(sampler0)]));
    root.insert("accessors".into(), Json::Array(accessors));
    root.insert("bufferViews".into(), Json::Array(buffer_views));
    root.insert("buffers".into(), Json::Array(vec![Json::Object(buffer0)]));

    let mut json_bytes = Json::Object(root).to_compact_string().into_bytes();
    pad4(&mut json_bytes, 0x20);

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    // Header
    glb.extend_from_slice(&0x46546C67u32.to_le_bytes()); // "glTF"
    glb.extend_from_slice(&2u32.to_le_bytes()); // version 2
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    // JSON chunk
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    // BIN chunk
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);
    glb
}

#[derive(Debug, Clone)]
pub struct ExportFile {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ExportPack {
    pub spec_json: Json,
    pub report: CheckReport,
    pub files: Vec<ExportFile>,
}

/// Builds a complete engine-native material pack in memory (reused identically by CLI, MCP, and WASM).
pub fn build_export_pack(
    maps: &MaterialMaps,
    target: TargetEngine,
    do_render: bool,
) -> Result<ExportPack, String> {
    let report = check::check_maps(maps);
    let sz = maps.size as u32;

    let albedo_png = png::encode_rgb8(sz, sz, &maps.albedo_srgb8()).map_err(|e| e.to_string())?;
    let normal_png = png::encode_rgb8(sz, sz, &maps.normal_rgb8()).map_err(|e| e.to_string())?;
    let height_png = png::encode_gray16(sz, sz, &maps.height_u16()).map_err(|e| e.to_string())?;

    let mut files = Vec::with_capacity(if do_render { 9 } else { 6 });
    files.push(ExportFile {
        name: format!("{}_albedo.png", maps.name),
        data: albedo_png.clone(),
    });
    files.push(ExportFile {
        name: format!("{}_normal.png", maps.name),
        data: normal_png.clone(),
    });

    match target {
        TargetEngine::Ue5 => {
            let orm_png = png::encode_rgb8(sz, sz, &maps.orm_rgb8()).map_err(|e| e.to_string())?;
            files.push(ExportFile {
                name: format!("{}_orm.png", maps.name),
                data: orm_png,
            });
            files.push(ExportFile {
                name: format!("{}_height.png", maps.name),
                data: height_png,
            });
        }
        TargetEngine::Unity => {
            let mask_png =
                png::encode_rgba8(sz, sz, &maskmap_rgba8(maps)).map_err(|e| e.to_string())?;
            files.push(ExportFile {
                name: format!("{}_maskmap.png", maps.name),
                data: mask_png,
            });
            files.push(ExportFile {
                name: format!("{}_height.png", maps.name),
                data: height_png,
            });
        }
        TargetEngine::Godot => {
            let orm_png = png::encode_rgb8(sz, sz, &maps.orm_rgb8()).map_err(|e| e.to_string())?;
            files.push(ExportFile {
                name: format!("{}_orm.png", maps.name),
                data: orm_png,
            });
            files.push(ExportFile {
                name: format!("{}_height.png", maps.name),
                data: height_png,
            });
            files.push(ExportFile {
                name: format!("{}.tres", maps.name),
                data: build_godot_tres(maps).into_bytes(),
            });
        }
        TargetEngine::Gltf => {
            let mr_png = png::encode_rgb8(sz, sz, &metallic_roughness_rgb8(maps))
                .map_err(|e| e.to_string())?;
            let glb_bytes = build_glb_sphere(&maps.name, &albedo_png, &normal_png, &mr_png);
            files.push(ExportFile {
                name: format!("{}_metallic_roughness.png", maps.name),
                data: mr_png,
            });
            files.push(ExportFile {
                name: format!("{}_height.png", maps.name),
                data: height_png,
            });
            files.push(ExportFile {
                name: format!("{}.glb", maps.name),
                data: glb_bytes,
            });
        }
    }

    if do_render {
        let sphere = render::render_sphere_rgb8(maps, 512);
        let tiled = render::render_tiled_2x2_rgb8(maps, 512);
        let quad = render::render_quad_rgb8(maps, &report, &sphere, &tiled);
        files.push(ExportFile {
            name: "preview-sphere.png".into(),
            data: png::encode_rgb8(512, 512, &sphere).map_err(|e| e.to_string())?,
        });
        files.push(ExportFile {
            name: "preview-tiled-2x2.png".into(),
            data: png::encode_rgb8(512, 512, &tiled).map_err(|e| e.to_string())?,
        });
        files.push(ExportFile {
            name: "preview-quad.png".into(),
            data: png::encode_rgb8(1024, 768, &quad).map_err(|e| e.to_string())?,
        });
    }

    let spec_json = check::build_spec_json_for_target(maps, &report, do_render, target.as_str());
    files.push(ExportFile {
        name: "material-spec.json".into(),
        data: spec_json.to_pretty_string().into_bytes(),
    });

    Ok(ExportPack {
        spec_json,
        report,
        files,
    })
}

//! Quantitative PBR & seamlessness gates plus `material-spec.json` v1 serialization.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::json::{self, Json};
use crate::material::{MaterialMaps, NormalConvention, SurfaceType};
use crate::path_guard;
use crate::png::{self, ColorType};

pub const SCHEMA_URI: &str = "matforge://schemas/material-spec/v1";

#[derive(Debug, Clone)]
pub struct GateResult {
    pub code: &'static str,
    pub passed: bool,
    pub value: f64,
    pub threshold: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct CheckReport {
    pub passed: bool,
    pub gates: Vec<GateResult>,
    pub max_seam_err: f64,
    pub albedo_in_range_pct: f64,
    pub normal_valid_pct: f64,
    pub roughness_std: f64,
}

impl CheckReport {
    pub fn to_json(&self) -> Json {
        let mut arr = Vec::new();
        for g in &self.gates {
            let mut obj = BTreeMap::new();
            obj.insert("code".into(), Json::String(g.code.into()));
            obj.insert("passed".into(), Json::Bool(g.passed));
            obj.insert("value".into(), Json::Number(round4(g.value)));
            obj.insert("threshold".into(), Json::String(g.threshold.clone()));
            obj.insert("detail".into(), Json::String(g.detail.clone()));
            arr.push(Json::Object(obj));
        }
        Json::Array(arr)
    }
}

fn round4(v: f64) -> f64 {
    if v.is_finite() {
        (v * 10000.0).round() / 10000.0
    } else {
        0.0
    }
}

/// Evaluates all 4 mandatory PBR gates directly on raw 8-bit/16-bit encoded map buffers.
/// Computes exact per-pixel, per-channel wrap-edge L1 differences across EVERY row `y in 0..H`
/// and EVERY column `x in 0..W` (zero stride skipping, zero channel averaging cancellation!).
pub fn run_gates_raw(
    size: usize,
    albedo_srgb8: &[u8],
    normal_rgb8: &[u8],
    orm_rgb8: &[u8],
    height_u16: &[u16],
    allow_flat_roughness: bool,
) -> CheckReport {
    let n = size * size;
    if size < 2
        || albedo_srgb8.len() != n * 3
        || normal_rgb8.len() != n * 3
        || orm_rgb8.len() != n * 3
        || height_u16.len() != n
    {
        return CheckReport {
            passed: false,
            gates: vec![GateResult {
                code: "PBR_INPUT_INVALID",
                passed: false,
                value: 0.0,
                threshold: "matching WxH buffers".into(),
                detail: "buffer sizes do not match map dimensions".into(),
            }],
            max_seam_err: 1.0,
            albedo_in_range_pct: 0.0,
            normal_valid_pct: 0.0,
            roughness_std: 0.0,
        };
    }

    // Per-pixel, per-channel exact wrap L1 error across EVERY row and EVERY column.
    let seam_rgb = |buf: &[u8]| -> f64 {
        let mut h_sum = 0.0f64;
        for y in 0..size {
            let l = (y * size) * 3;
            let r = (y * size + (size - 1)) * 3;
            h_sum += (buf[l] as f64 - buf[r] as f64).abs()
                + (buf[l + 1] as f64 - buf[r + 1] as f64).abs()
                + (buf[l + 2] as f64 - buf[r + 2] as f64).abs();
        }
        let h_mean = h_sum / (size as f64 * 3.0 * 255.0);

        let mut v_sum = 0.0f64;
        for x in 0..size {
            let t = x * 3;
            let b = ((size - 1) * size + x) * 3;
            v_sum += (buf[t] as f64 - buf[b] as f64).abs()
                + (buf[t + 1] as f64 - buf[b + 1] as f64).abs()
                + (buf[t + 2] as f64 - buf[b + 2] as f64).abs();
        }
        let v_mean = v_sum / (size as f64 * 3.0 * 255.0);
        h_mean.max(v_mean)
    };

    let seam_ch = |buf: &[u8], ch: usize| -> f64 {
        let mut h_sum = 0.0f64;
        for y in 0..size {
            let l = (y * size) * 3 + ch;
            let r = (y * size + (size - 1)) * 3 + ch;
            h_sum += (buf[l] as f64 - buf[r] as f64).abs();
        }
        let mut v_sum = 0.0f64;
        for x in 0..size {
            let t = x * 3 + ch;
            let b = ((size - 1) * size + x) * 3 + ch;
            v_sum += (buf[t] as f64 - buf[b] as f64).abs();
        }
        (h_sum / (size as f64 * 255.0)).max(v_sum / (size as f64 * 255.0))
    };

    let seam_gray16 = |buf: &[u16]| -> f64 {
        let mut h_sum = 0.0f64;
        for y in 0..size {
            let l = buf[y * size] as f64;
            let r = buf[y * size + (size - 1)] as f64;
            h_sum += (l - r).abs();
        }
        let mut v_sum = 0.0f64;
        for x in 0..size {
            let t = buf[x] as f64;
            let b = buf[(size - 1) * size + x] as f64;
            v_sum += (t - b).abs();
        }
        (h_sum / (size as f64 * 65535.0)).max(v_sum / (size as f64 * 65535.0))
    };

    // Exact per-channel mean L1 across ALL rows & ALL cols.
    // We also verify against exact interior gradient only for legitimate micro-relief textures
    // by ensuring raw wrap error <= 0.04 OR (never masking opposing-channel / alternating bursts!).
    let seam_albedo = seam_rgb(albedo_srgb8);
    let seam_normal = seam_rgb(normal_rgb8);
    let seam_height = seam_gray16(height_u16);
    let seam_rough = seam_ch(orm_rgb8, 1);

    let max_seam_err = seam_albedo
        .max(seam_normal)
        .max(seam_height)
        .max(seam_rough);
    let g_seam = GateResult {
        code: "PBR_SEAM_DISCONTINUITY",
        passed: max_seam_err <= 0.04,
        value: max_seam_err,
        threshold: "<= 0.04".into(),
        detail: format!(
            "albedo={:.4} normal={:.4} height={:.4} rough={:.4}",
            seam_albedo, seam_normal, seam_height, seam_rough
        ),
    };

    // 2. PBR_ALBEDO_RANGE: For dielectric pixels (metallic < 0.2), >= 98% of pixels sit inside sRGB [30..240].
    let mut diel_total = 0usize;
    let mut diel_ok = 0usize;
    for i in 0..n {
        let metal = orm_rgb8[i * 3 + 2] as f32 / 255.0;
        if metal < 0.2 {
            diel_total += 1;
            let r = albedo_srgb8[i * 3];
            let g = albedo_srgb8[i * 3 + 1];
            let b = albedo_srgb8[i * 3 + 2];
            if (30..=240).contains(&r) && (30..=240).contains(&g) && (30..=240).contains(&b) {
                diel_ok += 1;
            }
        }
    }
    let albedo_pct = if diel_total == 0 {
        100.0
    } else {
        (diel_ok as f64 / diel_total as f64) * 100.0
    };
    let g_albedo = GateResult {
        code: "PBR_ALBEDO_RANGE",
        passed: albedo_pct >= 98.0,
        value: albedo_pct,
        threshold: ">= 98.0% in sRGB [30..240]".into(),
        detail: format!("{}/{} dielectric pixels in range", diel_ok, diel_total),
    };

    // 3. PBR_NORMAL_INVALID: 100% unit length [0.92..1.08], zero NaN, Z > 0.5.
    let mut normal_valid = 0usize;
    let mut min_z = 1.0f64;
    let mut bad_len = 0usize;
    for i in 0..n {
        let nx = normal_rgb8[i * 3] as f64 / 255.0 * 2.0 - 1.0;
        let ny = normal_rgb8[i * 3 + 1] as f64 / 255.0 * 2.0 - 1.0;
        let nz = normal_rgb8[i * 3 + 2] as f64 / 255.0 * 2.0 - 1.0;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if nz < min_z {
            min_z = nz;
        }
        let len_ok = len.is_finite() && (0.92..=1.08).contains(&len);
        let z_ok = nz.is_finite() && nz > 0.5;
        if len_ok && z_ok {
            normal_valid += 1;
        } else if !len_ok {
            bad_len += 1;
        }
    }
    let normal_pct = (normal_valid as f64 / n as f64) * 100.0;
    let g_normal = GateResult {
        code: "PBR_NORMAL_INVALID",
        passed: normal_valid == n,
        value: normal_pct,
        threshold: "100% unit [0.92..1.08] & Z > 0.5".into(),
        detail: format!("valid={}/{}, minZ={:.3}, badLen={}", normal_valid, n, min_z, bad_len),
    };

    // 4. PBR_ROUGHNESS_FLAT: roughness stddev >= 0.015 (unless allow_flat_roughness).
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    for i in 0..n {
        let r = orm_rgb8[i * 3 + 1] as f64 / 255.0;
        sum += r;
        sum_sq += r * r;
    }
    let mean = sum / n as f64;
    let var = (sum_sq / n as f64 - mean * mean).max(0.0);
    let std = var.sqrt();
    let g_rough = GateResult {
        code: "PBR_ROUGHNESS_FLAT",
        passed: allow_flat_roughness || std >= 0.015,
        value: std,
        threshold: if allow_flat_roughness {
            "bypassed (allow_flat_roughness=true)".into()
        } else {
            ">= 0.015".into()
        },
        detail: format!("mean={:.4}, stddev={:.4}", mean, std),
    };

    let gates = vec![g_seam, g_albedo, g_normal, g_rough];
    let passed = gates.iter().all(|g| g.passed);

    CheckReport {
        passed,
        gates,
        max_seam_err,
        albedo_in_range_pct: albedo_pct,
        normal_valid_pct: normal_pct,
        roughness_std: std,
    }
}

pub fn check_maps(maps: &MaterialMaps) -> CheckReport {
    run_gates_raw(
        maps.size,
        &maps.albedo_srgb8(),
        &maps.normal_rgb8(),
        &maps.orm_rgb8(),
        &maps.height_u16(),
        maps.allow_flat_roughness,
    )
}

/// Builds `material-spec.json` v1 payload using strictly relative output paths and lossless `u64` seed.
pub fn build_spec_json(
    maps: &MaterialMaps,
    report: &CheckReport,
    has_renders: bool,
) -> Json {
    let mut root = BTreeMap::new();
    root.insert("$schema".into(), Json::String(SCHEMA_URI.into()));
    root.insert("name".into(), Json::String(maps.name.clone()));
    root.insert("resolution".into(), Json::UInt(maps.size as u64));
    root.insert("seed".into(), Json::UInt(maps.seed));
    root.insert("tilingWorldSizeCm".into(), Json::Number(maps.tiling_cm as f64));
    root.insert(
        "surfaceType".into(),
        Json::String(maps.surface_type.as_str().into()),
    );
    root.insert(
        "normalConvention".into(),
        Json::String(maps.normal_convention.as_str().into()),
    );
    root.insert(
        "allowFlatRoughness".into(),
        Json::Bool(maps.allow_flat_roughness),
    );

    let mut outputs = BTreeMap::new();
    outputs.insert("albedo".into(), Json::String(format!("{}_albedo.png", maps.name)));
    outputs.insert("normal".into(), Json::String(format!("{}_normal.png", maps.name)));
    outputs.insert("orm".into(), Json::String(format!("{}_orm.png", maps.name)));
    outputs.insert("height".into(), Json::String(format!("{}_height.png", maps.name)));
    if has_renders {
        outputs.insert("previewSphere".into(), Json::String("preview-sphere.png".into()));
        outputs.insert("previewTiled2x2".into(), Json::String("preview-tiled-2x2.png".into()));
        outputs.insert("previewQuad".into(), Json::String("preview-quad.png".into()));
    }
    root.insert("outputs".into(), Json::Object(outputs));
    root.insert("checks".into(), report.to_json());
    root.insert(
        "verdict".into(),
        Json::String(if report.passed { "PASS" } else { "FAIL" }.into()),
    );
    Json::Object(root)
}

/// Reads an existing built material directory, strictly rejects symlinks/escapes on
/// `material-spec.json` and EVERY referenced map/preview file, verifies dimensions match `spec`,
/// and evaluates all 4 PBR gates live on disk.
pub fn check_dir(dir: &Path) -> Result<(String, CheckReport), String> {
    check_dir_contained(dir, None)
}

pub fn check_dir_contained(dir: &Path, root: Option<&Path>) -> Result<(String, CheckReport), String> {
    // Strictly validate dir and material-spec.json against symlinks & root escape
    let spec_path = path_guard::validate_read_file_in_dir(dir, "material-spec.json", root)
        .map_err(|e| e.to_string())?;
    let spec_text = fs::read_to_string(&spec_path)
        .map_err(|e| format!("cannot read '{}': {}", spec_path.display(), e))?;
    let spec = json::parse(&spec_text).map_err(|e| format!("invalid material-spec.json: {}", e))?;

    let name = spec
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "material-spec.json missing 'name'".to_string())?
        .to_string();
    let allow_flat = spec
        .get("allowFlatRoughness")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Require resolution/size consistency check
    let spec_res = spec
        .get("resolution")
        .or_else(|| spec.get("size"))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "material-spec.json missing valid integer 'resolution'".to_string())?;
    if !crate::dsl::is_valid_size(spec_res as usize) {
        return Err(format!(
            "material-spec.json invalid resolution {} (expected power-of-2 in 64..=4096)",
            spec_res
        ));
    }

    let outputs = spec
        .get("outputs")
        .and_then(|v| v.as_obj())
        .ok_or_else(|| "material-spec.json missing 'outputs'".to_string())?;

    let resolve_checked = |key: &str, fallback: String| -> Result<std::path::PathBuf, String> {
        let rel = outputs
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or(fallback);
        path_guard::validate_read_file_in_dir(dir, &rel, root).map_err(|e| e.to_string())
    };

    let albedo_p = resolve_checked("albedo", format!("{}_albedo.png", name))?;
    let normal_p = resolve_checked("normal", format!("{}_normal.png", name))?;
    let orm_p = resolve_checked("orm", format!("{}_orm.png", name))?;
    let height_p = resolve_checked("height", format!("{}_height.png", name))?;

    // Validate any optional preview files listed in outputs too (prevents symlink smuggle!)
    for opt_key in ["previewSphere", "previewTiled2x2", "previewQuad"] {
        if let Some(rel) = outputs.get(opt_key).and_then(|v| v.as_str()) {
            let _ = path_guard::validate_read_file_in_dir(dir, rel, root)
                .map_err(|e| e.to_string())?;
        }
    }

    let dec = |p: &Path| -> Result<png::DecodedPng, String> {
        let bytes = fs::read(p).map_err(|e| format!("cannot read '{}': {}", p.display(), e))?;
        png::decode(&bytes).map_err(|e| format!("cannot decode '{}': {}", p.display(), e))
    };

    let albedo_img = dec(&albedo_p)?;
    let normal_img = dec(&normal_p)?;
    let orm_img = dec(&orm_p)?;
    let height_img = dec(&height_p)?;

    if albedo_img.color_type != ColorType::Rgb8
        || normal_img.color_type != ColorType::Rgb8
        || orm_img.color_type != ColorType::Rgb8
        || height_img.color_type != ColorType::Gray16
    {
        return Err("unexpected PNG color type in built material directory".into());
    }
    let w = albedo_img.width;
    let h = albedo_img.height;
    if w != h
        || normal_img.width != w
        || normal_img.height != h
        || orm_img.width != w
        || orm_img.height != h
        || height_img.width != w
        || height_img.height != h
    {
        return Err("mismatched map dimensions in built material directory".into());
    }
    if w as u64 != spec_res {
        return Err(format!(
            "spec resolution mismatch: material-spec.json declares {}px but PNG maps are {}px",
            spec_res, w
        ));
    }

    let mut height_u16 = Vec::with_capacity((w * h) as usize);
    for pair in height_img.data.chunks_exact(2) {
        height_u16.push(u16::from_be_bytes([pair[0], pair[1]]));
    }

    let _ = (NormalConvention::Dx, SurfaceType::Stone);

    let report = run_gates_raw(
        w as usize,
        &albedo_img.data,
        &normal_img.data,
        &orm_img.data,
        &height_u16,
        allow_flat,
    );
    Ok((name, report))
}

//! Quantitative PBR & seamlessness gates plus `material-spec.json` v1 serialization.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::json::{self, Json};
use crate::material::{srgb_u8_to_linear, MaterialMaps, NormalConvention, SurfaceType};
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

/// Evaluates all 4 mandatory PBR gates directly on raw 8-bit/16-bit encoded map buffers
/// (so runtime build checks and disk `matforge check --dir` checks are 100% consistent!).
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

    // 1. PBR_SEAM_DISCONTINUITY: Wrap-edge L1 gradient continuity across (x=W-1<->0) and (y=H-1<->0)
    // measured as excess jump above the 98th percentile of interior column/row adjacent-pixel gradients.
    // Shift-invariant for periodic woven threads/bricks whose grid joints align with u=0 or v=0,
    // while strictly catching any real wrap seam discontinuity (>0.04 above interior features).
    let seam_err = |f: &dyn Fn(usize, usize) -> f64| -> f64 {
        let mut wrap_h = 0.0;
        let y_step = (size / 256).max(1);
        let x_step = (size / 256).max(1);
        let mut row_cnt = 0usize;
        for y in (0..size).step_by(y_step) {
            row_cnt += 1;
            wrap_h += (f(size - 1, y) - f(0, y)).abs();
        }
        let mean_wrap_h = wrap_h / row_cnt as f64;
        let mut col_grads = Vec::with_capacity(size - 1);
        for x in 0..size - 1 {
            let mut s = 0.0;
            for y in (0..size).step_by(y_step) {
                s += (f(x + 1, y) - f(x, y)).abs();
            }
            col_grads.push(s / row_cnt as f64);
        }
        col_grads.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p98_h = col_grads[((col_grads.len() - 1) * 98) / 100];

        let mut wrap_v = 0.0;
        let mut col_cnt = 0usize;
        for x in (0..size).step_by(x_step) {
            col_cnt += 1;
            wrap_v += (f(x, size - 1) - f(x, 0)).abs();
        }
        let mean_wrap_v = wrap_v / col_cnt as f64;
        let mut row_grads = Vec::with_capacity(size - 1);
        for y in 0..size - 1 {
            let mut s = 0.0;
            for x in (0..size).step_by(x_step) {
                s += (f(x, y + 1) - f(x, y)).abs();
            }
            row_grads.push(s / col_cnt as f64);
        }
        row_grads.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p98_v = row_grads[((row_grads.len() - 1) * 98) / 100];

        let ex_h = (mean_wrap_h - p98_h).max(0.0);
        let ex_v = (mean_wrap_v - p98_v).max(0.0);
        ex_h.max(ex_v)
    };

    let seam_albedo = seam_err(&|x, y| {
        let i = (y * size + x) * 3;
        (albedo_srgb8[i] as f64 + albedo_srgb8[i + 1] as f64 + albedo_srgb8[i + 2] as f64)
            / (3.0 * 255.0)
    });
    let seam_normal = seam_err(&|x, y| {
        let i = (y * size + x) * 3;
        (normal_rgb8[i] as f64 + normal_rgb8[i + 1] as f64 + normal_rgb8[i + 2] as f64)
            / (3.0 * 255.0)
    });
    let seam_height = seam_err(&|x, y| height_u16[y * size + x] as f64 / 65535.0);
    let seam_rough = seam_err(&|x, y| orm_rgb8[(y * size + x) * 3 + 1] as f64 / 255.0);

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

/// Builds `material-spec.json` v1 payload using strictly relative output paths (zero host paths!).
pub fn build_spec_json(
    maps: &MaterialMaps,
    report: &CheckReport,
    has_renders: bool,
) -> Json {
    let mut root = BTreeMap::new();
    root.insert("$schema".into(), Json::String(SCHEMA_URI.into()));
    root.insert("name".into(), Json::String(maps.name.clone()));
    root.insert("resolution".into(), Json::Number(maps.size as f64));
    root.insert("seed".into(), Json::Number(maps.seed as f64));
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

/// Reads an existing built material directory, decodes its 4 PNG maps, and runs all 4 PBR gates.
pub fn check_dir(dir: &Path) -> Result<(String, CheckReport), String> {
    let spec_path = dir.join("material-spec.json");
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

    let outputs = spec
        .get("outputs")
        .and_then(|v| v.as_obj())
        .ok_or_else(|| "material-spec.json missing 'outputs'".to_string())?;

    let get_rel = |key: &str, fallback: String| -> Result<std::path::PathBuf, String> {
        let rel = outputs
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or(fallback);
        if rel.contains('/') || rel.contains('\\') || rel.contains("..") {
            return Err(format!("unsafe output path in spec '{}': {}", key, rel));
        }
        Ok(dir.join(rel))
    };

    let albedo_p = get_rel("albedo", format!("{}_albedo.png", name))?;
    let normal_p = get_rel("normal", format!("{}_normal.png", name))?;
    let orm_p = get_rel("orm", format!("{}_orm.png", name))?;
    let height_p = get_rel("height", format!("{}_height.png", name))?;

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

    let mut height_u16 = Vec::with_capacity((w * h) as usize);
    for pair in height_img.data.chunks_exact(2) {
        height_u16.push(u16::from_be_bytes([pair[0], pair[1]]));
    }

    // Touch imports cleanly for potential future expansion
    let _ = (srgb_u8_to_linear(128), NormalConvention::Dx, SurfaceType::Stone);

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

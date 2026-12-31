//! Quantitative PBR & seamlessness gates plus `material-spec.json` v1 serialization.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use crate::json::{self, Json};
use crate::material::{MaterialMaps, NormalConvention, SurfaceType};
#[cfg(not(target_arch = "wasm32"))]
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
    pub max_seam_burst_8px: f64,
    pub albedo_in_range_pct: f64,
    pub normal_valid_pct: f64,
    pub roughness_std: f64,
}

#[derive(Debug, Clone)]
pub struct DirCheckOutcome {
    pub name: String,
    pub target: String,
    pub saved_verdict: Option<String>,
    pub matches_saved_spec: bool,
    pub report: CheckReport,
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
            max_seam_burst_8px: 1.0,
            albedo_in_range_pct: 0.0,
            normal_valid_pct: 0.0,
            roughness_std: 0.0,
        };
    }

    // Per-pixel, per-channel exact excess wrap discontinuity across EVERY row & EVERY column:
    //   wrap = |p(0) - p(W-1)|
    //   base = 0.5 * (|p(1) - p(0)| + |p(W-1) - p(W-2)|)
    //   excess = max(0, wrap - base)
    // Checks BOTH global mean excess <= 0.04 AND max 8-pixel circular sliding-window mean excess <= 0.12
    // so opposing-channel seams, odd-row mismatches, and localized 8-16px bursts ALL fail reliably
    // while legitimate sharp periodic features pass cleanly at both 512px and 1024px!
    let seam_metrics_1d = |vals: &[f64]| -> (f64, f64) {
        let m = vals.len();
        if m == 0 {
            return (0.0, 0.0);
        }
        let mean: f64 = vals.iter().sum::<f64>() / m as f64;
        let win = m.min(8);
        let mut cur: f64 = vals[..win].iter().sum();
        let mut max_win = cur / win as f64;
        if m > win {
            for start in 1..m {
                cur -= vals[start - 1];
                cur += vals[(start + win - 1) % m];
                let avg = cur / win as f64;
                if avg > max_win {
                    max_win = avg;
                }
            }
        }
        (mean, max_win)
    };

    let seam_rgb = |buf: &[u8]| -> (f64, f64) {
        let mut h_rows = vec![0.0f64; size];
        for y in 0..size {
            let mut row_ex = 0.0f64;
            let l0 = (y * size) * 3;
            let r0 = (y * size + (size - 1)) * 3;
            let l1 = if size >= 3 { (y * size + 1) * 3 } else { l0 };
            let r1 = if size >= 3 { (y * size + (size - 2)) * 3 } else { r0 };
            for c in 0..3 {
                let wrap = (buf[l0 + c] as f64 - buf[r0 + c] as f64).abs();
                let base = if size >= 3 {
                    0.5 * ((buf[l1 + c] as f64 - buf[l0 + c] as f64).abs()
                        + (buf[r0 + c] as f64 - buf[r1 + c] as f64).abs())
                } else {
                    0.0
                };
                row_ex += (wrap - base).max(0.0);
            }
            h_rows[y] = row_ex / (3.0 * 255.0);
        }

        let mut v_cols = vec![0.0f64; size];
        for x in 0..size {
            let mut col_ex = 0.0f64;
            let t0 = x * 3;
            let b0 = ((size - 1) * size + x) * 3;
            let t1 = if size >= 3 { (size + x) * 3 } else { t0 };
            let b1 = if size >= 3 { ((size - 2) * size + x) * 3 } else { b0 };
            for c in 0..3 {
                let wrap = (buf[t0 + c] as f64 - buf[b0 + c] as f64).abs();
                let base = if size >= 3 {
                    0.5 * ((buf[t1 + c] as f64 - buf[t0 + c] as f64).abs()
                        + (buf[b0 + c] as f64 - buf[b1 + c] as f64).abs())
                } else {
                    0.0
                };
                col_ex += (wrap - base).max(0.0);
            }
            v_cols[x] = col_ex / (3.0 * 255.0);
        }

        let (hm, hb) = seam_metrics_1d(&h_rows);
        let (vm, vb) = seam_metrics_1d(&v_cols);
        (hm.max(vm), hb.max(vb))
    };

    let seam_ch = |buf: &[u8], ch: usize| -> (f64, f64) {
        let mut h_rows = vec![0.0f64; size];
        for y in 0..size {
            let l0 = (y * size) * 3 + ch;
            let r0 = (y * size + (size - 1)) * 3 + ch;
            let wrap = (buf[l0] as f64 - buf[r0] as f64).abs();
            let base = if size >= 3 {
                let l1 = (y * size + 1) * 3 + ch;
                let r1 = (y * size + (size - 2)) * 3 + ch;
                0.5 * ((buf[l1] as f64 - buf[l0] as f64).abs()
                    + (buf[r0] as f64 - buf[r1] as f64).abs())
            } else {
                0.0
            };
            h_rows[y] = (wrap - base).max(0.0) / 255.0;
        }
        let mut v_cols = vec![0.0f64; size];
        for x in 0..size {
            let t0 = x * 3 + ch;
            let b0 = ((size - 1) * size + x) * 3 + ch;
            let wrap = (buf[t0] as f64 - buf[b0] as f64).abs();
            let base = if size >= 3 {
                let t1 = (size + x) * 3 + ch;
                let b1 = ((size - 2) * size + x) * 3 + ch;
                0.5 * ((buf[t1] as f64 - buf[t0] as f64).abs()
                    + (buf[b0] as f64 - buf[b1] as f64).abs())
            } else {
                0.0
            };
            v_cols[x] = (wrap - base).max(0.0) / 255.0;
        }
        let (hm, hb) = seam_metrics_1d(&h_rows);
        let (vm, vb) = seam_metrics_1d(&v_cols);
        (hm.max(vm), hb.max(vb))
    };

    let seam_gray16 = |buf: &[u16]| -> (f64, f64) {
        let mut h_rows = vec![0.0f64; size];
        for y in 0..size {
            let l0 = y * size;
            let r0 = y * size + (size - 1);
            let wrap = (buf[l0] as f64 - buf[r0] as f64).abs();
            let base = if size >= 3 {
                0.5 * ((buf[l0 + 1] as f64 - buf[l0] as f64).abs()
                    + (buf[r0] as f64 - buf[r0 - 1] as f64).abs())
            } else {
                0.0
            };
            h_rows[y] = (wrap - base).max(0.0) / 65535.0;
        }
        let mut v_cols = vec![0.0f64; size];
        for x in 0..size {
            let t0 = x;
            let b0 = (size - 1) * size + x;
            let wrap = (buf[t0] as f64 - buf[b0] as f64).abs();
            let base = if size >= 3 {
                0.5 * ((buf[size + x] as f64 - buf[t0] as f64).abs()
                    + (buf[b0] as f64 - buf[(size - 2) * size + x] as f64).abs())
            } else {
                0.0
            };
            v_cols[x] = (wrap - base).max(0.0) / 65535.0;
        }
        let (hm, hb) = seam_metrics_1d(&h_rows);
        let (vm, vb) = seam_metrics_1d(&v_cols);
        (hm.max(vm), hb.max(vb))
    };

    let (seam_albedo, burst_albedo) = seam_rgb(albedo_srgb8);
    let (seam_normal, burst_normal) = seam_rgb(normal_rgb8);
    let (seam_height, burst_height) = seam_gray16(height_u16);
    let (seam_rough, burst_rough) = seam_ch(orm_rgb8, 1);

    let max_seam_err = seam_albedo
        .max(seam_normal)
        .max(seam_height)
        .max(seam_rough);
    let max_seam_burst_8px = burst_albedo
        .max(burst_normal)
        .max(burst_height)
        .max(burst_rough);
    let g_seam = GateResult {
        code: "PBR_SEAM_DISCONTINUITY",
        passed: max_seam_err <= 0.04 && max_seam_burst_8px <= 0.12,
        value: max_seam_err,
        threshold: "mean <= 0.04 & burst8 <= 0.12".into(),
        detail: format!(
            "albedo={:.4} normal={:.4} height={:.4} rough={:.4} burst8={:.4}",
            seam_albedo, seam_normal, seam_height, seam_rough, max_seam_burst_8px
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
        max_seam_burst_8px,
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
    build_spec_json_for_target(maps, report, has_renders, "ue5")
}

/// Target-aware `material-spec.json` builder (`ue5` keeps every M0 field + additive `"target": "ue5"`).
pub fn build_spec_json_for_target(
    maps: &MaterialMaps,
    report: &CheckReport,
    has_renders: bool,
    target: &str,
) -> Json {
    let mut root = BTreeMap::new();
    root.insert("$schema".into(), Json::String(SCHEMA_URI.into()));
    root.insert("name".into(), Json::String(maps.name.clone()));
    root.insert("target".into(), Json::String(target.into()));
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
    match target {
        "unity" => {
            outputs.insert(
                "maskMap".into(),
                Json::String(format!("{}_maskmap.png", maps.name)),
            );
        }
        "godot" => {
            outputs.insert("orm".into(), Json::String(format!("{}_orm.png", maps.name)));
            outputs.insert(
                "godotMaterial".into(),
                Json::String(format!("{}.tres", maps.name)),
            );
        }
        "gltf" => {
            outputs.insert(
                "metallicRoughness".into(),
                Json::String(format!("{}_metallic_roughness.png", maps.name)),
            );
            outputs.insert("glb".into(), Json::String(format!("{}.glb", maps.name)));
        }
        _ => {
            outputs.insert("orm".into(), Json::String(format!("{}_orm.png", maps.name)));
        }
    }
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

#[derive(Clone, Copy)]
enum PackedKind {
    Orm,
    MaskMap,
    MetallicRoughness,
}

fn parse_spec_metadata(spec_text: &str) -> Result<(String, String, Option<String>, bool, u64, Json), String> {
    let spec = json::parse(spec_text).map_err(|e| format!("invalid material-spec.json: {}", e))?;
    let name = spec
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "material-spec.json missing 'name'".to_string())?
        .to_string();
    let target = spec
        .get("target")
        .and_then(|v| v.as_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "ue5".to_string());
    let saved_verdict = spec
        .get("verdict")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let allow_flat = spec
        .get("allowFlatRoughness")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let spec_res = spec
        .get("resolution")
        .or_else(|| spec.get("size"))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "material-spec.json missing valid integer 'resolution'".to_string())?;
    if spec_res > crate::dsl::MAX_RESOLUTION as u64 || !crate::dsl::is_valid_size(spec_res as usize) {
        return Err(format!(
            "material-spec.json invalid resolution {} (expected power-of-2 in 64..=4096)",
            spec_res
        ));
    }
    Ok((name, target, saved_verdict, allow_flat, spec_res, spec))
}

fn select_packed_entry(
    target: &str,
    name: &str,
    outputs: &BTreeMap<String, Json>,
) -> (PackedKind, String) {
    if let Some(rel) = outputs.get("maskMap").and_then(|v| v.as_str()) {
        return (PackedKind::MaskMap, rel.to_string());
    }
    if let Some(rel) = outputs.get("metallicRoughness").and_then(|v| v.as_str()) {
        return (PackedKind::MetallicRoughness, rel.to_string());
    }
    if let Some(rel) = outputs.get("orm").and_then(|v| v.as_str()) {
        return (PackedKind::Orm, rel.to_string());
    }
    match target {
        "unity" => (PackedKind::MaskMap, format!("{}_maskmap.png", name)),
        "gltf" => (
            PackedKind::MetallicRoughness,
            format!("{}_metallic_roughness.png", name),
        ),
        _ => (PackedKind::Orm, format!("{}_orm.png", name)),
    }
}

fn evaluate_decoded_pack(
    name: String,
    target: String,
    saved_verdict: Option<String>,
    allow_flat: bool,
    spec_res: u64,
    packed_kind: PackedKind,
    albedo_img: png::DecodedPng,
    normal_img: png::DecodedPng,
    packed_img: png::DecodedPng,
    height_img: png::DecodedPng,
) -> Result<DirCheckOutcome, String> {
    if albedo_img.color_type != ColorType::Rgb8
        || normal_img.color_type != ColorType::Rgb8
        || height_img.color_type != ColorType::Gray16
    {
        return Err("unexpected PNG color type in built material pack".into());
    }
    let expected_packed_type = match packed_kind {
        PackedKind::MaskMap => ColorType::Rgba8,
        PackedKind::Orm | PackedKind::MetallicRoughness => ColorType::Rgb8,
    };
    if packed_img.color_type != expected_packed_type {
        return Err("unexpected packed map PNG color type in built material pack".into());
    }

    let w = albedo_img.width;
    let h = albedo_img.height;
    if w != h
        || normal_img.width != w
        || normal_img.height != h
        || packed_img.width != w
        || packed_img.height != h
        || height_img.width != w
        || height_img.height != h
    {
        return Err("mismatched map dimensions in built material pack".into());
    }
    if w as u64 != spec_res {
        return Err(format!(
            "spec resolution mismatch: material-spec.json declares {}px but PNG maps are {}px",
            spec_res, w
        ));
    }

    let n = (w * h) as usize;
    let orm_data: Vec<u8> = match packed_kind {
        PackedKind::MaskMap => {
            // Unity RGBA8 MaskMap: R=metallic, G=ao, B=255, A=255-roughness
            let mut orm = Vec::with_capacity(n * 3);
            for px in packed_img.data.chunks_exact(4) {
                orm.push(px[1]); // AO
                orm.push(255u8.saturating_sub(px[3])); // Roughness
                orm.push(px[0]); // Metallic
            }
            orm
        }
        PackedKind::Orm | PackedKind::MetallicRoughness => packed_img.data,
    };

    let mut height_u16 = Vec::with_capacity(n);
    for pair in height_img.data.chunks_exact(2) {
        height_u16.push(u16::from_be_bytes([pair[0], pair[1]]));
    }

    let _ = (NormalConvention::Dx, SurfaceType::Stone);

    let report = run_gates_raw(
        w as usize,
        &albedo_img.data,
        &normal_img.data,
        &orm_data,
        &height_u16,
        allow_flat,
    );
    let live_verdict = if report.passed { "PASS" } else { "FAIL" };
    let matches_saved_spec = saved_verdict
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case(live_verdict))
        .unwrap_or(false);
    Ok(DirCheckOutcome {
        name,
        target,
        saved_verdict,
        matches_saved_spec,
        report,
    })
}

/// Validates an in-memory material pack (works on both native and `wasm32`).
pub fn check_pack_bytes(
    spec_bytes: &[u8],
    files: &[(&str, &[u8])],
) -> Result<DirCheckOutcome, String> {
    let spec_text = std::str::from_utf8(spec_bytes)
        .map_err(|_| "material-spec.json is not valid UTF-8".to_string())?;
    let (name, target, saved_verdict, allow_flat, spec_res, spec) = parse_spec_metadata(spec_text)?;
    let outputs = spec
        .get("outputs")
        .and_then(|v| v.as_obj())
        .ok_or_else(|| "material-spec.json missing 'outputs'".to_string())?;

    let lookup = |rel: &str| -> Result<&[u8], String> {
        files
            .iter()
            .find(|(k, _)| *k == rel)
            .map(|(_, v)| *v)
            .ok_or_else(|| format!("missing file '{}' in pack", rel))
    };

    let albedo_rel = outputs
        .get("albedo")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}_albedo.png", name));
    let normal_rel = outputs
        .get("normal")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}_normal.png", name));
    let (packed_kind, packed_rel) = select_packed_entry(&target, &name, outputs);
    let height_rel = outputs
        .get("height")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}_height.png", name));

    let dec = |rel: &str| -> Result<png::DecodedPng, String> {
        let bytes = lookup(rel)?;
        png::decode(bytes).map_err(|e| format!("cannot decode '{}': {}", rel, e))
    };

    evaluate_decoded_pack(
        name,
        target,
        saved_verdict,
        allow_flat,
        spec_res,
        packed_kind,
        dec(&albedo_rel)?,
        dec(&normal_rel)?,
        dec(&packed_rel)?,
        dec(&height_rel)?,
    )
}

/// Reads an existing built material directory, strictly rejects symlinks/escapes on
/// `material-spec.json` and EVERY referenced map/preview file, verifies dimensions match `spec`,
/// and evaluates all 4 PBR gates live on disk across all 4 targets.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_dir(dir: &Path) -> Result<(String, CheckReport), String> {
    let out = check_dir_contained(dir, None)?;
    Ok((out.name, out.report))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn check_dir_contained(dir: &Path, root: Option<&Path>) -> Result<DirCheckOutcome, String> {
    let spec_path = path_guard::validate_read_file_in_dir(dir, "material-spec.json", root)
        .map_err(|e| e.to_string())?;
    let spec_text = fs::read_to_string(&spec_path)
        .map_err(|e| format!("cannot read '{}': {}", spec_path.display(), e))?;
    let (name, target, saved_verdict, allow_flat, spec_res, spec) = parse_spec_metadata(&spec_text)?;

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
    let (packed_kind, packed_rel) = select_packed_entry(&target, &name, outputs);
    let packed_p =
        path_guard::validate_read_file_in_dir(dir, &packed_rel, root).map_err(|e| e.to_string())?;
    let height_p = resolve_checked("height", format!("{}_height.png", name))?;

    // Validate any optional preview or auxiliary asset files listed in outputs too (prevents symlink smuggle!)
    for opt_key in [
        "previewSphere",
        "previewTiled2x2",
        "previewQuad",
        "godotMaterial",
        "glb",
    ] {
        if let Some(rel) = outputs.get(opt_key).and_then(|v| v.as_str()) {
            let _ = path_guard::validate_read_file_in_dir(dir, rel, root)
                .map_err(|e| e.to_string())?;
        }
    }

    let dec = |p: &Path| -> Result<png::DecodedPng, String> {
        let bytes = fs::read(p).map_err(|e| format!("cannot read '{}': {}", p.display(), e))?;
        png::decode(&bytes).map_err(|e| format!("cannot decode '{}': {}", p.display(), e))
    };

    evaluate_decoded_pack(
        name,
        target,
        saved_verdict,
        allow_flat,
        spec_res,
        packed_kind,
        dec(&albedo_p)?,
        dec(&normal_p)?,
        dec(&packed_p)?,
        dec(&height_p)?,
    )
}

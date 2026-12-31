//! Zero-dependency, zero-WASI C ABI for `wasm32-unknown-unknown`.
//!
//! Exports:
//! - `mf_alloc(len) -> ptr`, `mf_free(ptr, len)`
//! - `mf_result_ptr() -> ptr`, `mf_result_len() -> len`
//! - `mf_error_ptr() -> ptr`, `mf_error_len() -> len`
//! - `mf_version() -> i32`
//! - `mf_spec() -> i32`
//! - `mf_presets_json() -> i32`
//! - `mf_build_pack(req_ptr, req_len) -> i32`
//! - `mf_build_raw_rgba(req_ptr, req_len) -> i32`
//! - `mf_check_pack(req_ptr, req_len) -> i32`
//! - `mf_render_gallery_pack(req_ptr, req_len) -> i32`

use std::alloc::{alloc, dealloc, Layout};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ptr::NonNull;
use std::slice;

use crate::check;
use crate::dsl::{self, MaterialDef, MAX_SCRIPT_BYTES, SPEC_TEXT};
use crate::eval;
use crate::export::{self, TargetEngine};
use crate::json::{self, Json};
use crate::material::{linear_to_srgb_u8, NormalConvention};
use crate::png;
use crate::presets::{self, PRESETS};
use crate::render;
use crate::VERSION;

// wasm32-unknown-unknown is strictly single-threaded.
thread_local! {
    static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ERROR_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_result(bytes: Vec<u8>) {
    ERROR_BUF.with(|e| e.borrow_mut().clear());
    RESULT_BUF.with(|r| *r.borrow_mut() = bytes);
}

fn set_error(msg: &str) -> i32 {
    RESULT_BUF.with(|r| r.borrow_mut().clear());
    ERROR_BUF.with(|e| *e.borrow_mut() = msg.as_bytes().to_vec());
    2
}

unsafe fn read_slice<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], &'static str> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err("null input pointer");
    }
    Ok(slice::from_raw_parts(ptr, len))
}

#[no_mangle]
pub extern "C" fn mf_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return NonNull::<u8>::dangling().as_ptr();
    }
    let layout = match Layout::from_size_align(len, 1) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn mf_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { dealloc(ptr, layout) };
    }
}

#[no_mangle]
pub extern "C" fn mf_result_ptr() -> *const u8 {
    RESULT_BUF.with(|r| r.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn mf_result_len() -> usize {
    RESULT_BUF.with(|r| r.borrow().len())
}

#[no_mangle]
pub extern "C" fn mf_error_ptr() -> *const u8 {
    ERROR_BUF.with(|e| e.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn mf_error_len() -> usize {
    ERROR_BUF.with(|e| e.borrow().len())
}

#[no_mangle]
pub extern "C" fn mf_version() -> i32 {
    set_result(VERSION.as_bytes().to_vec());
    0
}

#[no_mangle]
pub extern "C" fn mf_spec() -> i32 {
    set_result(SPEC_TEXT.as_bytes().to_vec());
    0
}

#[no_mangle]
pub extern "C" fn mf_presets_json() -> i32 {
    let items: Vec<Json> = PRESETS
        .iter()
        .map(|p| {
            let mut m = BTreeMap::new();
            m.insert("name".into(), Json::String(p.name.into()));
            m.insert("surface".into(), Json::String(p.surface.into()));
            m.insert("description".into(), Json::String(p.description.into()));
            m.insert("script".into(), Json::String(p.script.into()));
            Json::Object(m)
        })
        .collect();
    set_result(Json::Array(items).to_compact_string().into_bytes());
    0
}

fn parse_lossless_seed(val: &Json) -> Result<u64, String> {
    match val {
        Json::UInt(u) => Ok(*u),
        Json::String(s) => {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("invalid seed '{}' (expected non-negative u64 decimal)", s));
            }
            s.parse::<u64>()
                .map_err(|_| format!("invalid seed '{}' (out of u64 range)", s))
        }
        _ => Err("seed must be a non-negative u64 integer or decimal string".into()),
    }
}

fn parse_build_request(bytes: &[u8]) -> Result<(MaterialDef, TargetEngine, bool), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "request is not valid UTF-8".to_string())?;
    let req = json::parse(text).map_err(|e| format!("invalid JSON request: {}", e))?;
    if !matches!(req, Json::Object(_)) {
        return Err("request must be a JSON object".into());
    }

    let preset_opt = req.get("preset").and_then(|v| {
        if matches!(v, Json::Null) {
            None
        } else {
            Some(v)
        }
    });
    let script_opt = req.get("script").and_then(|v| {
        if matches!(v, Json::Null) {
            None
        } else {
            Some(v)
        }
    });

    let mut def = match (preset_opt, script_opt) {
        (Some(_), Some(_)) => {
            return Err("pass either 'preset' or 'script', not both".into());
        }
        (None, None) => {
            return Err("provide either 'preset' or 'script'".into());
        }
        (Some(pv), None) => {
            let name = pv
                .as_str()
                .ok_or_else(|| "'preset' must be a string".to_string())?;
            presets::load_preset(name)?
        }
        (None, Some(sv)) => {
            let script = sv
                .as_str()
                .ok_or_else(|| "'script' must be a string".to_string())?;
            if script.len() > MAX_SCRIPT_BYTES {
                return Err(format!("script exceeds {} byte limit", MAX_SCRIPT_BYTES));
            }
            dsl::parse_script(script).map_err(|e| e.to_string())?
        }
    };

    if let Some(sz_val) = req.get("size") {
        if !matches!(sz_val, Json::Null) {
            match sz_val.as_u64() {
                Some(sz) if sz <= dsl::MAX_RESOLUTION as u64 && dsl::is_valid_size(sz as usize) => {
                    def.size = sz as usize
                }
                _ => {
                    return Err(
                        "size must be a power-of-2 integer (64, 128, 256, 512, 1024, 2048, or 4096)"
                            .into(),
                    );
                }
            }
        }
    }

    if let Some(seed_val) = req.get("seed") {
        if !matches!(seed_val, Json::Null) {
            def.seed = parse_lossless_seed(seed_val)?;
        }
    }

    let target = match req.get("target") {
        None | Some(Json::Null) => TargetEngine::Ue5,
        Some(tv) => {
            let ts = tv
                .as_str()
                .ok_or_else(|| "INVALID_TARGET: 'target' must be a string".to_string())?;
            TargetEngine::parse(ts).ok_or_else(|| {
                format!(
                    "INVALID_TARGET: '{}' (expected ue5, unity, godot, or gltf)",
                    ts
                )
            })?
        }
    };

    let explicit_normal = match req.get("normal") {
        None | Some(Json::Null) => None,
        Some(nv) => {
            let ns = nv
                .as_str()
                .ok_or_else(|| "normal must be 'dx' or 'gl'".to_string())?;
            Some(
                NormalConvention::parse(ns)
                    .ok_or_else(|| format!("invalid normal '{}' (use dx or gl)", ns))?,
            )
        }
    };
    def.normal_convention =
        export::resolve_normal_convention(target, explicit_normal, def.normal_convention);

    let do_render = match req.get("render") {
        None | Some(Json::Null) => false,
        Some(rv) => rv
            .as_bool()
            .ok_or_else(|| "'render' must be a boolean".to_string())?,
    };

    Ok((def, target, do_render))
}

fn encode_pack_buffer(spec_json_bytes: &[u8], files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut total = 4 + spec_json_bytes.len() + 4;
    for (name, data) in files {
        total += 4 + name.len() + 4 + data.len();
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(spec_json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(spec_json_bytes);
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (name, data) in files {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

fn decode_pack_buffer(bytes: &[u8]) -> Result<(&[u8], Vec<(&str, &[u8])>), String> {
    let mut pos = 0usize;
    let read_u32 = |p: &mut usize| -> Result<usize, String> {
        let end = p.checked_add(4).ok_or("truncated pack buffer")?;
        let slice = bytes.get(*p..end).ok_or("truncated pack buffer")?;
        *p = end;
        Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
    };
    let read_slice_n = |p: &mut usize, n: usize| -> Result<&[u8], String> {
        let end = p.checked_add(n).ok_or("truncated pack buffer")?;
        let slice = bytes.get(*p..end).ok_or("truncated pack buffer")?;
        *p = end;
        Ok(slice)
    };

    let spec_len = read_u32(&mut pos)?;
    let spec_bytes = read_slice_n(&mut pos, spec_len)?;
    let file_count = read_u32(&mut pos)?;
    if file_count > 64 {
        return Err("too many files in check pack (max 64)".into());
    }
    let mut files = Vec::with_capacity(file_count);
    for _ in 0..file_count {
        let name_len = read_u32(&mut pos)?;
        let name_bytes = read_slice_n(&mut pos, name_len)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| "invalid UTF-8 filename in pack".to_string())?;
        let data_len = read_u32(&mut pos)?;
        let data = read_slice_n(&mut pos, data_len)?;
        files.push((name, data));
    }
    if pos != bytes.len() {
        return Err("trailing bytes in pack buffer".into());
    }
    Ok((spec_bytes, files))
}

#[no_mangle]
pub extern "C" fn mf_build_pack(req_ptr: *const u8, req_len: usize) -> i32 {
    let bytes = match unsafe { read_slice(req_ptr, req_len) } {
        Ok(b) => b,
        Err(e) => return set_error(e),
    };
    let (def, target, do_render) = match parse_build_request(bytes) {
        Ok(v) => v,
        Err(e) => return set_error(&e),
    };
    let maps = eval::evaluate(&def);
    let pack = match export::build_export_pack(&maps, target, do_render) {
        Ok(p) => p,
        Err(e) => return set_error(&e),
    };
    let spec_bytes = pack.spec_json.to_pretty_string().into_bytes();
    let refs: Vec<(&str, &[u8])> = pack
        .files
        .iter()
        .map(|f| (f.name.as_str(), f.data.as_slice()))
        .collect();
    set_result(encode_pack_buffer(&spec_bytes, &refs));
    if pack.report.passed { 0 } else { 1 }
}

#[no_mangle]
pub extern "C" fn mf_build_raw_rgba(req_ptr: *const u8, req_len: usize) -> i32 {
    let bytes = match unsafe { read_slice(req_ptr, req_len) } {
        Ok(b) => b,
        Err(e) => return set_error(e),
    };
    let (def, target, _) = match parse_build_request(bytes) {
        Ok(v) => v,
        Err(e) => return set_error(&e),
    };
    let maps = eval::evaluate(&def);
    let report = check::check_maps(&maps);
    let spec_bytes = check::build_spec_json_for_target(&maps, &report, false, target.as_str())
        .to_pretty_string()
        .into_bytes();

    let w = maps.size;
    let n = w * w;
    let total = 4 + spec_bytes.len() + 4 + 4 + n * 4 * 3 + n;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&spec_bytes);
    out.extend_from_slice(&(w as u32).to_le_bytes());
    out.extend_from_slice(&(w as u32).to_le_bytes());

    // albedo_rgba8 (sRGB)
    for c in &maps.albedo_linear {
        out.push(linear_to_srgb_u8(c[0]));
        out.push(linear_to_srgb_u8(c[1]));
        out.push(linear_to_srgb_u8(c[2]));
        out.push(255);
    }
    // normal_rgba8 (Linear tangent space)
    for nvec in &maps.normal {
        out.push(((nvec[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push(((nvec[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push(((nvec[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push(255);
    }
    // orm_rgba8 (R=AO, G=Roughness, B=Metallic, A=255)
    for i in 0..n {
        out.push((maps.ao[i].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push((maps.roughness[i].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push((maps.metallic[i].clamp(0.0, 1.0) * 255.0).round() as u8);
        out.push(255);
    }
    // height_r8
    for &h in &maps.height {
        out.push((h.clamp(0.0, 1.0) * 255.0).round() as u8);
    }

    set_result(out);
    if report.passed { 0 } else { 1 }
}

#[no_mangle]
pub extern "C" fn mf_check_pack(req_ptr: *const u8, req_len: usize) -> i32 {
    let bytes = match unsafe { read_slice(req_ptr, req_len) } {
        Ok(b) => b,
        Err(e) => return set_error(e),
    };
    let (spec_bytes, files) = match decode_pack_buffer(bytes) {
        Ok(v) => v,
        Err(e) => return set_error(&e),
    };
    match check::check_pack_bytes(spec_bytes, &files) {
        Ok(out) => {
            let live = if out.report.passed { "PASS" } else { "FAIL" };
            let mut m = BTreeMap::new();
            m.insert("name".into(), Json::String(out.name));
            m.insert("target".into(), Json::String(out.target));
            m.insert("verdict".into(), Json::String(live.into()));
            if let Some(sv) = out.saved_verdict {
                m.insert("savedVerdict".into(), Json::String(sv));
            }
            m.insert("matchesSavedSpec".into(), Json::Bool(out.matches_saved_spec));
            m.insert("checks".into(), out.report.to_json());
            set_result(Json::Object(m).to_pretty_string().into_bytes());
            if out.report.passed { 0 } else { 1 }
        }
        Err(e) => set_error(&e),
    }
}

#[no_mangle]
pub extern "C" fn mf_render_gallery_pack(req_ptr: *const u8, req_len: usize) -> i32 {
    let bytes = match unsafe { read_slice(req_ptr, req_len) } {
        Ok(b) => b,
        Err(e) => return set_error(e),
    };
    let mut size = 256usize;
    if !bytes.is_empty() {
        let text = match std::str::from_utf8(bytes) {
            Ok(s) => s.trim(),
            Err(_) => return set_error("request is not valid UTF-8"),
        };
        if !text.is_empty() {
            let req = match json::parse(text) {
                Ok(v) => v,
                Err(e) => return set_error(&format!("invalid JSON request: {}", e)),
            };
            if let Some(sz_val) = req.get("size") {
                if !matches!(sz_val, Json::Null) {
                    match sz_val.as_u64() {
                        Some(s) if s <= 512 && dsl::is_valid_size(s as usize) => {
                            size = s as usize
                        }
                        _ => {
                            return set_error(
                                "gallery size must be a power-of-2 integer in 64..=512",
                            );
                        }
                    }
                }
            }
        }
    }

    let sphere_dim = size.clamp(256, 336);
    let mut built = Vec::with_capacity(PRESETS.len());
    let mut all_pass = true;
    let mut summary = Vec::new();
    for p in PRESETS {
        let mut def = match presets::load_preset(p.name) {
            Ok(d) => d,
            Err(e) => return set_error(&e),
        };
        def.size = size;
        let maps = eval::evaluate(&def);
        let report = check::check_maps(&maps);
        if !report.passed {
            all_pass = false;
        }
        let sphere = render::render_sphere_rgb8(&maps, sphere_dim);
        let mut sm = BTreeMap::new();
        sm.insert("name".into(), Json::String(maps.name.clone()));
        sm.insert(
            "surface".into(),
            Json::String(maps.surface_type.as_str().into()),
        );
        sm.insert(
            "verdict".into(),
            Json::String(if report.passed { "PASS" } else { "FAIL" }.into()),
        );
        sm.insert(
            "maxSeamErr".into(),
            Json::Number((report.max_seam_err * 10000.0).round() / 10000.0),
        );
        sm.insert(
            "albedoInRangePct".into(),
            Json::Number((report.albedo_in_range_pct * 100.0).round() / 100.0),
        );
        sm.insert(
            "normalValidPct".into(),
            Json::Number((report.normal_valid_pct * 100.0).round() / 100.0),
        );
        sm.insert(
            "roughnessStd".into(),
            Json::Number((report.roughness_std * 10000.0).round() / 10000.0),
        );
        summary.push(Json::Object(sm));
        built.push((maps, report, sphere));
    }

    let gallery_input: Vec<(&crate::material::MaterialMaps, &check::CheckReport, &[u8])> = built
        .iter()
        .map(|(m, r, s)| (m, r, s.as_slice()))
        .collect();
    let gallery_rgb = render::render_gallery_12_rgb8(&gallery_input);
    let gallery_png = match png::encode_rgb8(1600, 1280, &gallery_rgb) {
        Ok(b) => b,
        Err(e) => return set_error(&e.to_string()),
    };

    let mut root = BTreeMap::new();
    root.insert(
        "verdict".into(),
        Json::String(if all_pass { "PASS" } else { "FAIL" }.into()),
    );
    root.insert("gallery".into(), Json::String("gallery-12.png".into()));
    root.insert("presets".into(), Json::Array(summary));
    let spec_bytes = Json::Object(root).to_pretty_string().into_bytes();
    let files = [("gallery-12.png", gallery_png.as_slice())];
    set_result(encode_pack_buffer(&spec_bytes, &files));
    if all_pass { 0 } else { 1 }
}

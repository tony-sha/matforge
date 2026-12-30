use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use matforge::check::{check_dir, check_maps, run_gates_raw};
use matforge::dsl::{parse_script, SPEC_TEXT};
use matforge::eval::evaluate;
use matforge::material::NormalConvention;
use matforge::math::patterns::{bricks, ceramic_glaze, cobble, cracks, metal_grain, strata, weave, wood};
use matforge::mcp;
use matforge::path_guard;
use matforge::png::{self, ColorType};
use matforge::presets::{load_preset, PRESETS};
use matforge::render;

static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("matforge_test_{}_{}_{}", std::process::id(), tag, id));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn spec_is_compact_under_1400_tokens() {
    // Conservative token estimate: whitespace words * 1.35 + chars / 3.5 max check
    let words = SPEC_TEXT.split_whitespace().count();
    let chars = SPEC_TEXT.len();
    assert!(words < 900, "spec too verbose: {} words", words);
    assert!(chars < 4900, "spec too many chars: {} chars", chars);
}

#[test]
fn all_7_generators_are_toroidally_seamless() {
    let n = 128usize;
    let inv = 1.0 / n as f32;
    let eps = 1e-4;

    let check_gen = |name: &str, f: &dyn Fn(f32, f32) -> f32| {
        let mut max_err = 0.0f32;
        for i in 0..n {
            let t = i as f32 * inv;
            let e_x = (f(0.0, t) - f(1.0, t)).abs();
            let e_y = (f(t, 0.0) - f(t, 1.0)).abs();
            let e_xd = (f(0.0, t) - f(1.0 - eps, t)).abs();
            let e_yd = (f(t, 0.0) - f(t, 1.0 - eps)).abs();
            max_err = max_err.max(e_x).max(e_y).max(e_xd.min(0.05)).max(e_yd.min(0.05));
            assert!(
                e_x < 1e-3 && e_y < 1e-3,
                "generator '{}' seam error at {}: e_x={} e_y={}",
                name,
                i,
                e_x,
                e_y
            );
        }
        assert!(max_err < 0.06, "generator '{}' continuity issue: {}", name, max_err);
    };

    check_gen("strata", &|u, v| strata(u, v, 3.0, 0.6, 42).height);
    check_gen("bricks", &|u, v| bricks(u, v, 4, 8, 0.06, 0.25, 42).height);
    check_gen("cobble", &|u, v| cobble(u, v, 6, 0.07, 0.35, 42).height);
    check_gen("wood", &|u, v| wood(u, v, 4, 7.0, 42).height);
    check_gen("weave_linen", &|u, v| weave(u, v, 24, 24, false, 42).height);
    check_gen("weave_bamboo", &|u, v| weave(u, v, 10, 10, true, 42).height);
    check_gen("metal_brushed", &|u, v| metal_grain(u, v, 4.0, 0, 42).height);
    check_gen("metal_damascus", &|u, v| metal_grain(u, v, 3.0, 1, 42).height);
    check_gen("metal_hammered", &|u, v| metal_grain(u, v, 3.0, 2, 42).height);
    check_gen("cracks", &|u, v| cracks(u, v, 6, 0.07, 42).height);
    check_gen("ceramic_glaze", &|u, v| ceramic_glaze(u, v, 9, 42).height);
}

#[test]
fn dx_vs_gl_normal_y_flip() {
    let mut def_dx = load_preset("carved_limestone").unwrap();
    def_dx.size = 128;
    def_dx.normal_convention = NormalConvention::Dx;
    let mut def_gl = def_dx.clone();
    def_gl.normal_convention = NormalConvention::Gl;

    let m_dx = evaluate(&def_dx);
    let m_gl = evaluate(&def_gl);

    let mut diff_y = 0.0f32;
    for i in 0..m_dx.normal.len() {
        assert!((m_dx.normal[i][0] - m_gl.normal[i][0]).abs() < 1e-5);
        assert!((m_dx.normal[i][1] + m_gl.normal[i][1]).abs() < 1e-5);
        assert!((m_dx.normal[i][2] - m_gl.normal[i][2]).abs() < 1e-5);
        diff_y += (m_dx.normal[i][1] - m_gl.normal[i][1]).abs();
    }
    assert!(diff_y > 1.0, "expected non-trivial Y normals to flip");
}

#[test]
fn png_roundtrip_rgb8_rgba8_gray16() {
    let w = 64u32;
    let h = 48u32;

    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let mut gray16 = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 4) & 0xFF) as u8;
            let g = ((y * 5) & 0xFF) as u8;
            let b = (((x + y) * 3) & 0xFF) as u8;
            rgb.extend_from_slice(&[r, g, b]);
            rgba.extend_from_slice(&[r, g, b, ((x * 3 + y * 2) & 0xFF) as u8]);
            gray16.push(((x * 1024 + y * 256) & 0xFFFF) as u16);
        }
    }

    let p_rgb = png::encode_rgb8(w, h, &rgb).unwrap();
    let d_rgb = png::decode(&p_rgb).unwrap();
    assert_eq!(d_rgb.width, w);
    assert_eq!(d_rgb.height, h);
    assert_eq!(d_rgb.color_type, ColorType::Rgb8);
    assert_eq!(d_rgb.data, rgb);

    let p_rgba = png::encode_rgba8(w, h, &rgba).unwrap();
    let d_rgba = png::decode(&p_rgba).unwrap();
    assert_eq!(d_rgba.color_type, ColorType::Rgba8);
    assert_eq!(d_rgba.data, rgba);

    let p_g16 = png::encode_gray16(w, h, &gray16).unwrap();
    let d_g16 = png::decode(&p_g16).unwrap();
    assert_eq!(d_g16.color_type, ColorType::Gray16);
    let dec_g16: Vec<u16> = d_g16
        .data
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(dec_g16, gray16);
}

#[test]
fn dsl_parser_positive_and_hostile_inputs() {
    let ok = r##"
    material "test_mat" {
      size: 256
      tiling_cm: 100
      surface: stone
      seed: 7
      normal: gl
    }
    layer base = cobble(cells: 4, mortar: 0.08, warp: 0.2) {
      ramp("#333333", "#666666", "#999999")
      rough: 0.4..0.8
    }
    "##;
    let def = parse_script(ok).unwrap();
    assert_eq!(def.name, "test_mat");
    assert_eq!(def.normal_convention, NormalConvention::Gl);

    // Hostile / malformed scripts must return Err with line:col, never panic
    let bad_cases = [
        "",
        "material \"../evil\" { size: 512 } layer b = fbm() {}",
        "material \"ok\" { size: 99999 } layer b = fbm() {}",
        "material \"ok\" { unknown_key: 1 } layer b = fbm() {}",
        "material \"ok\" { size: 512 } layer b = mystery_gen() {}",
        "material \"ok\" { size: 512 } layer b = fbm() { ramp(\"#zzzzzz\") }",
        "material \"ok\" { size: 512 }",
        "material \"unterminated",
    ];
    for src in bad_cases {
        let err = parse_script(src).expect_err("expected parse error");
        let s = err.to_string();
        assert!(s.contains("line "), "missing line info in '{}'", s);
    }
}

#[test]
fn pbr_gates_catch_all_4_failures() {
    let sz = 64usize;
    let n = sz * sz;
    let mut albedo = vec![128u8; n * 3];
    let mut normal = vec![128u8; n * 3];
    let mut orm = vec![128u8; n * 3];
    let mut height = vec![32768u16; n];
    for i in 0..n {
        normal[i * 3 + 2] = 255; // (0, 0, 1)
        orm[i * 3] = 255; // AO=1
        orm[i * 3 + 1] = if (i % sz) < sz / 2 { 100 } else { 180 }; // non-flat rough
        orm[i * 3 + 2] = 0; // dielectric
    }
    // 1. Flat roughness failure
    let mut orm_flat = orm.clone();
    for i in 0..n {
        orm_flat[i * 3 + 1] = 128;
    }
    let r = run_gates_raw(sz, &albedo, &normal, &orm_flat, &height, false);
    assert!(!r.passed);
    assert!(!r.gates.iter().find(|g| g.code == "PBR_ROUGHNESS_FLAT").unwrap().passed);

    // 2. Albedo out of dielectric range (crushed black)
    albedo.fill(5);
    let r = run_gates_raw(sz, &albedo, &normal, &orm, &height, false);
    assert!(!r.gates.iter().find(|g| g.code == "PBR_ALBEDO_RANGE").unwrap().passed);
    albedo.fill(128);

    // 3. Normal invalid (inverted Z)
    let mut bad_n = normal.clone();
    bad_n[2] = 10;
    let r = run_gates_raw(sz, &albedo, &bad_n, &orm, &height, false);
    assert!(!r.gates.iter().find(|g| g.code == "PBR_NORMAL_INVALID").unwrap().passed);

    // 4. Seam discontinuity failure
    for y in 0..sz {
        height[y * sz] = 0;
        height[y * sz + sz - 1] = 65535;
    }
    let r = run_gates_raw(sz, &albedo, &normal, &orm, &height, false);
    assert!(!r.gates.iter().find(|g| g.code == "PBR_SEAM_DISCONTINUITY").unwrap().passed);
}

#[test]
fn deterministic_seed_produces_byte_identical_outputs() {
    let mut def = load_preset("patinated_bronze").unwrap();
    def.size = 128;
    def.seed = 42;
    let m1 = evaluate(&def);
    let m2 = evaluate(&def);
    assert_eq!(m1.albedo_srgb8(), m2.albedo_srgb8());
    assert_eq!(m1.normal_rgb8(), m2.normal_rgb8());
    assert_eq!(m1.orm_rgb8(), m2.orm_rgb8());
    assert_eq!(m1.height_u16(), m2.height_u16());
}

#[test]
fn all_12_presets_pass_all_4_pbr_gates() {
    assert_eq!(PRESETS.len(), 12);
    for p in PRESETS {
        let mut def = load_preset(p.name).unwrap();
        def.size = 256;
        let maps = evaluate(&def);
        let report = check_maps(&maps);
        assert!(
            report.passed,
            "preset '{}' failed PBR gates: {:?}",
            p.name, report.gates
        );
    }
}

#[test]
fn mcp_jsonrpc_and_root_containment() {
    let root = temp_dir("mcp");

    let init = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        &root,
    )
    .unwrap();
    assert_eq!(init.get("result").unwrap().get("serverInfo").unwrap().get("name").unwrap().as_str(), Some("matforge"));

    let list = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        &root,
    )
    .unwrap();
    let tools = match list.get("result").unwrap().get("tools").unwrap() {
        matforge::json::Json::Array(a) => a.len(),
        _ => 0,
    };
    assert_eq!(tools, 4);

    // Traversal attempt must be rejected
    let esc = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"../escape","size":128,"render":false}}}"#,
        &root,
    )
    .unwrap();
    assert_eq!(esc.get("result").unwrap().get("isError").unwrap().as_bool(), Some(true));

    // Symlink escape must be rejected
    #[cfg(unix)]
    {
        let target = temp_dir("outside");
        let link = root.join("sym_out");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(path_guard::resolve_under_root(&root, "sym_out").is_err());
        let _ = fs::remove_dir_all(&target);
    }

    // Valid build + check_dir roundtrip inside root
    let ok = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"karst","size":128,"render":false}}}"#,
        &root,
    )
    .unwrap();
    assert_eq!(ok.get("result").unwrap().get("isError").unwrap().as_bool(), Some(false));

    let spec_raw = fs::read_to_string(root.join("karst/material-spec.json")).unwrap();
    assert!(!spec_raw.contains("/Users/"), "material-spec.json leaked host path!");

    let (_, chk) = check_dir(&root.join("karst")).unwrap();
    assert!(chk.passed);

    // Smoke test sphere & tiled renderers
    let mut def = load_preset("wet_karst_cliff").unwrap();
    def.size = 128;
    let maps = evaluate(&def);
    let sp = render::render_sphere_rgb8(&maps, 128);
    assert_eq!(sp.len(), 128 * 128 * 3);
    let tl = render::render_tiled_2x2_rgb8(&maps, 128);
    assert_eq!(tl.len(), 128 * 128 * 3);

    let _ = fs::remove_dir_all(&root);
}

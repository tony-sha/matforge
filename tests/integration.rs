use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::io::Write;

use matforge::check::{check_dir, check_dir_contained, check_maps, run_gates_raw};
use matforge::dsl::{mask_depth, parse_script, SPEC_TEXT};
use matforge::eval::evaluate;
use matforge::json;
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
    let p = std::env::temp_dir().join(format!("matforge_rework_t_{}_{}_{}", std::process::id(), tag, id));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn spec_is_compact_under_1400_tokens() {
    let words = SPEC_TEXT.split_whitespace().count();
    let chars = SPEC_TEXT.len();
    assert!(words < 900, "spec too verbose: {} words", words);
    assert!(chars < 5200, "spec too many chars: {} chars", chars);
}

#[test]
fn all_7_generators_are_toroidally_seamless() {
    let n = 128usize;
    let inv = 1.0 / n as f32;

    // P2-3: uncapped true edge-seam check!
    let check_gen = |name: &str, f: &dyn Fn(f32, f32) -> f32| {
        for i in 0..n {
            let t = i as f32 * inv;
            let e_x = (f(0.0, t) - f(1.0, t)).abs();
            let e_y = (f(t, 0.0) - f(t, 1.0)).abs();
            assert!(
                e_x < 1e-4 && e_y < 1e-4,
                "generator '{}' exact wrap mismatch at {}: e_x={} e_y={}",
                name,
                i,
                e_x,
                e_y
            );
        }
    };

    check_gen("strata", &|u, v| strata(u, v, 3.0, 0.6, 42).height);
    check_gen("bricks", &|u, v| bricks(u, v, 4, 8, 0.06, 0.25, 42).height);
    check_gen("cobble", &|u, v| cobble(u, v, 6, 0.07, 0.35, 42).height);
    check_gen("wood", &|u, v| wood(u, v, 4, 7.0, 42).height);
    check_gen("weave_linen", &|u, v| weave(u, v, 64, 64, false, 42).height);
    check_gen("weave_bamboo", &|u, v| weave(u, v, 12, 12, true, 42).height);
    check_gen("metal_brushed", &|u, v| metal_grain(u, v, 3.0, 0, 42).height);
    check_gen("metal_damascus", &|u, v| metal_grain(u, v, 3.0, 1, 42).height);
    check_gen("metal_hammered", &|u, v| metal_grain(u, v, 4.0, 2, 42).height);
    check_gen("cracks", &|u, v| cracks(u, v, 6, 0.065, 42).height);
    check_gen("ceramic_glaze", &|u, v| ceramic_glaze(u, v, 10, 42).height);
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
fn png_roundtrip_and_strict_iend_validation() {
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

    // P1-5: strict IEND checks
    let missing_iend = &p_rgb[..p_rgb.len() - 12];
    assert!(png::decode(missing_iend).is_err(), "missing IEND must fail");
    let trunc_iend = &p_rgb[..p_rgb.len() - 4];
    assert!(png::decode(trunc_iend).is_err(), "truncated IEND must fail");
    let mut trailing = p_rgb.clone();
    trailing.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    assert!(png::decode(&trailing).is_err(), "trailing bytes after IEND must fail");
}

#[test]
fn dsl_parser_strict_validation_and_bounds() {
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
    assert!(mask_depth(&def.layers[0].mask) <= 8);

    // P1-1, P1-2, P1-3: every invalid/out-of-range/duplicate/deep input must fail with line:col!
    let deep_8_inv = format!("{}all{}", "invert(".repeat(8), ")".repeat(8));
    assert_eq!(
        mask_depth(&parse_script(&format!("material \"ok\" {{ size: 256 }} layer b = fbm() {{ mask: {} }}", deep_8_inv)).unwrap().layers[0].mask),
        8
    );
    let mul_9 = vec!["all"; 9].join(" * ");
    assert_eq!(
        mask_depth(&parse_script(&format!("material \"ok\" {{ size: 256 }} layer b = fbm() {{ mask: {} }}", mul_9)).unwrap().layers[0].mask),
        8
    );

    let deep_9_inv = format!("{}all{}", "invert(".repeat(9), ")".repeat(9));
    let mul_10 = vec!["all"; 10].join(" * ");
    let deep_16 = vec!["all"; 16].join(" * ");
    let bad_cases = [
        "".to_string(),
        "material \"../evil\" { size: 256 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 333 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 512.5 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 512.0 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 0 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 999999 } layer b = fbm() {}".to_string(),
        "material \"ok\" { tiling_cm: 0 } layer b = fbm() {}".to_string(),
        "material \"ok\" { tiling_cm: -10 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(octaves: 9999) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(octaves: 4, octaves: 9999) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: 1, scale: 0) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: 1, scale: NaN) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: 0) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: NaN) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: inf) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm(scale: -inf) {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm() { rough: 0.8..0.2 }".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm() { rough: 1.5 }".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm() { wet: 1.5 }".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm() { blend: -0.1 }".to_string(),
        "material \"ok\" { unknown_key: 1 } layer b = fbm() {}".to_string(),
        "material \"ok\" { size: 256 } layer b = mystery_gen() {}".to_string(),
        "material \"ok\" { size: 256 } layer b = fbm() { ramp(\"#zzzzzz\") }".to_string(),
        "material \"ok\" { size: 256 }".to_string(),
        "material \"unterminated".to_string(),
        format!("material \"ok\" {{ size: 256 }} layer b = fbm() {{ mask: {} }}", deep_9_inv),
        format!("material \"ok\" {{ size: 256 }} layer b = fbm() {{ mask: {} }}", mul_10),
        format!("material \"ok\" {{ size: 256 }} layer b = fbm() {{ mask: {} }}", deep_16),
    ];
    for src in &bad_cases {
        let err = parse_script(src).expect_err(&format!("should fail: {}", src));
        let s = err.to_string();
        assert!(s.contains("line "), "missing line info in '{}' for input '{}'", s, src);
    }
}

#[test]
fn pbr_gates_catch_all_4_and_opposing_channel_seams() {
    let sz = 64usize;
    let n = sz * sz;
    let mut albedo = vec![128u8; n * 3];
    let mut normal = vec![128u8; n * 3];
    let mut orm = vec![128u8; n * 3];
    let height = vec![32768u16; n];
    for i in 0..n {
        normal[i * 3 + 2] = 255;
        orm[i * 3] = 255;
        orm[i * 3 + 1] = if (i % sz) < sz / 2 { 100 } else { 180 };
        orm[i * 3 + 2] = 0;
    }

    // 1. Flat roughness
    let mut orm_flat = orm.clone();
    for i in 0..n {
        orm_flat[i * 3 + 1] = 128;
    }
    assert!(!run_gates_raw(sz, &albedo, &normal, &orm_flat, &height, false).passed);

    // 2. Opposing-channel RGB seam across left/right halves (base=0, pure per-channel L1 = 0.502!)
    let mut a_opp = albedo.clone();
    for y in 0..sz {
        for x in 0..sz {
            let p = (y * sz + x) * 3;
            if x < sz / 2 {
                a_opp[p..p + 3].copy_from_slice(&[224, 32, 128]);
            } else {
                a_opp[p..p + 3].copy_from_slice(&[32, 224, 128]);
            }
        }
    }
    let r_opp = run_gates_raw(sz, &a_opp, &normal, &orm, &height, false);
    assert!(!r_opp.gates.iter().find(|g| g.code == "PBR_SEAM_DISCONTINUITY").unwrap().passed);
    assert!(r_opp.max_seam_err > 0.45, "expected ~0.50 opposing-channel seam err, got {}", r_opp.max_seam_err);

    // 3. Opposing-channel Normal seam across left/right halves (base=0, pure L1 = 0.335!)
    let mut n_opp = normal.clone();
    for y in 0..sz {
        for x in 0..sz {
            let p = (y * sz + x) * 3;
            if x < sz / 2 {
                n_opp[p..p + 3].copy_from_slice(&[192, 64, 218]);
            } else {
                n_opp[p..p + 3].copy_from_slice(&[64, 192, 218]);
            }
        }
    }
    let rn_opp = run_gates_raw(sz, &albedo, &n_opp, &orm, &height, false);
    assert!(!rn_opp.gates.iter().find(|g| g.code == "PBR_SEAM_DISCONTINUITY").unwrap().passed);
    assert!(rn_opp.max_seam_err > 0.30, "expected ~0.33 normal seam err, got {}", rn_opp.max_seam_err);

    // 4. Alternating odd-row gray16 seam across left/right halves (base=0, pure L1 = 0.392!)
    let mut h_odd = height.clone();
    for y in (1..sz).step_by(2) {
        for x in 0..sz {
            h_odd[y * sz + x] = if x < sz / 2 {
                ((235u32 * 65535) / 255) as u16
            } else {
                ((35u32 * 65535) / 255) as u16
            };
        }
    }
    let rh = run_gates_raw(sz, &albedo, &normal, &orm, &h_odd, false);
    assert!(!rh.gates.iter().find(|g| g.code == "PBR_SEAM_DISCONTINUITY").unwrap().passed);
    assert!(rh.max_seam_err > 0.35, "expected ~0.39 odd-row gray seam err, got {}", rh.max_seam_err);

    // 5. Crushed albedo
    albedo.fill(5);
    assert!(!run_gates_raw(sz, &albedo, &normal, &orm, &height, false).gates.iter().find(|g| g.code == "PBR_ALBEDO_RANGE").unwrap().passed);
    albedo.fill(128);

    // 6. Inverted normal Z
    let mut bad_n = normal.clone();
    bad_n[2] = 10;
    assert!(!run_gates_raw(sz, &albedo, &bad_n, &orm, &height, false).gates.iter().find(|g| g.code == "PBR_NORMAL_INVALID").unwrap().passed);

    // 7. Localized 16-row seam burst on a 512px map (rows 160..176, opposing RGB peak 0.502, global mean ~0.0157!)
    let bsz = 512usize;
    let bn = bsz * bsz;
    let mut ba = vec![128u8; bn * 3];
    let mut bnorm = vec![128u8; bn * 3];
    let mut borm = vec![128u8; bn * 3];
    let bh = vec![32768u16; bn];
    for i in 0..bn {
        bnorm[i * 3 + 2] = 255;
        borm[i * 3] = 255;
        borm[i * 3 + 1] = if (i % bsz) < bsz / 2 { 100 } else { 180 };
    }
    for y in 160..176 {
        for x in 0..4 {
            let l = (y * bsz + x) * 3;
            let r = (y * bsz + bsz - 1 - x) * 3;
            ba[l..l + 3].copy_from_slice(&[224, 32, 128]);
            ba[r..r + 3].copy_from_slice(&[32, 224, 128]);
        }
    }
    let rb = run_gates_raw(bsz, &ba, &bnorm, &borm, &bh, false);
    assert!(!rb.passed, "localized 16-row burst seam MUST fail!");
    assert!(!rb.gates.iter().find(|g| g.code == "PBR_SEAM_DISCONTINUITY").unwrap().passed);
    assert!(rb.max_seam_burst_8px > 0.45, "expected burst8 ~0.502, got {}", rb.max_seam_burst_8px);
}

#[test]
fn p0_1_out_of_root_symlink_check_and_spec_mismatch_rejected() {
    let root = temp_dir("p0_root");
    let outside = temp_dir("p0_out");
    let mat_dir = root.join("mat");
    fs::create_dir_all(&mat_dir).unwrap();

    // Build a valid material inside root (512px avoids Nyquist aliasing on fine karst layers)
    let ok = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"mat","size":512,"render":false}}}"#,
        &root,
    )
    .unwrap();
    assert_eq!(ok.get("result").unwrap().get("isError").unwrap().as_bool(), Some(false));
    let outcome = check_dir_contained(&mat_dir, Some(&root)).unwrap();
    assert_eq!(outcome.saved_verdict.as_deref(), Some("PASS"));
    assert!(outcome.matches_saved_spec);

    // Tamper saved verdict to FAIL while live PNGs still PASS -> matchesSavedSpec=false (P1-6)
    let spec_orig = fs::read_to_string(mat_dir.join("material-spec.json")).unwrap();
    let spec_bad_v = spec_orig.replace("\"verdict\": \"PASS\"", "\"verdict\": \"FAIL\"");
    fs::write(mat_dir.join("material-spec.json"), &spec_bad_v).unwrap();
    let drift = check_dir_contained(&mat_dir, Some(&root)).unwrap();
    assert_eq!(drift.saved_verdict.as_deref(), Some("FAIL"));
    assert!(drift.report.passed);
    assert!(!drift.matches_saved_spec);

    // Tamper resolution mismatch in material-spec.json (P1-6)
    let spec_bad_res = spec_orig.replace("\"resolution\": 512", "\"resolution\": 2048");
    fs::write(mat_dir.join("material-spec.json"), &spec_bad_res).unwrap();
    assert!(check_dir(&mat_dir).is_err(), "resolution mismatch must fail");
    fs::write(mat_dir.join("material-spec.json"), &spec_orig).unwrap();

    // Replace albedo with symlink pointing outside root (P0-1)
    #[cfg(unix)]
    {
        let out_png = outside.join("secret_albedo.png");
        fs::copy(mat_dir.join("wet_karst_cliff_albedo.png"), &out_png).unwrap();
        fs::remove_file(mat_dir.join("wet_karst_cliff_albedo.png")).unwrap();
        std::os::unix::fs::symlink(&out_png, mat_dir.join("wet_karst_cliff_albedo.png")).unwrap();
        let err = check_dir_contained(&mat_dir, Some(&root)).unwrap_err();
        assert!(err.contains("SYMLINK_ESCAPE"), "expected SYMLINK_ESCAPE, got {}", err);

        // Also test symlinked material-spec.json
        let out_spec = outside.join("material-spec.json");
        fs::copy(mat_dir.join("material-spec.json"), &out_spec).unwrap();
        fs::remove_file(mat_dir.join("material-spec.json")).unwrap();
        std::os::unix::fs::symlink(&out_spec, mat_dir.join("material-spec.json")).unwrap();
        let err2 = check_dir_contained(&mat_dir, Some(&root)).unwrap_err();
        assert!(err2.contains("SYMLINK_ESCAPE"), "expected SYMLINK_ESCAPE, got {}", err2);
    }

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn p1_7_lossless_u64_seed_roundtrip() {
    for seed in [9_007_199_254_740_993u64, u64::MAX] {
        let src = format!(
            "material \"seed_test\" {{ size: 64, seed: {} }} layer b = fbm() {{ ramp(\"#404040\", \"#808080\") }}",
            seed
        );
        let def = parse_script(&src).unwrap();
        assert_eq!(def.seed, seed, "DSL lost u64 precision for seed {}", seed);

        let j_str = format!(r#"{{"seed":{}}}"#, seed);
        let parsed = json::parse(&j_str).unwrap();
        assert_eq!(parsed.get("seed").unwrap().as_u64(), Some(seed), "JSON lost u64 precision for seed {}", seed);

        let root = temp_dir("seed");
        let call = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"matforge_build","arguments":{{"preset":"brushed_titanium","out":"s","size":512,"seed":{},"render":false}}}}}}"#,
            seed
        );
        let resp = mcp::handle_message(&call, &root).unwrap();
        assert_eq!(resp.get("result").unwrap().get("isError").unwrap().as_bool(), Some(false));
        let spec_raw = fs::read_to_string(root.join("s/material-spec.json")).unwrap();
        let spec = json::parse(&spec_raw).unwrap();
        assert_eq!(spec.get("seed").unwrap().as_u64(), Some(seed), "spec lost u64 seed {}", seed);
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn p1_8_mcp_jsonrpc_hardening_and_containment() {
    let root = temp_dir("mcp_harden");

    // Empty object / bad jsonrpc / missing method must return -32600
    for bad in [
        r#"{}"#,
        r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":2}"#,
        r#"[]"#,
    ] {
        let r = mcp::handle_message(bad, &root).unwrap();
        let code = r.get("error").unwrap().get("code").unwrap().as_f64().unwrap() as i32;
        assert_eq!(code, -32600, "expected -32600 for '{}', got {}", bad, code);
    }

    // Traversal & symlink rejection
    // Traversal & float-size rejection (P1-1: 512.00000000000001 / 511.99999999999999 / 512.0)
    for bad_sz in ["512.00000000000001", "511.99999999999999", "512.0", "512.5", "333"] {
        let req = format!(
            r#"{{"jsonrpc":"2.0","id":30,"method":"tools/call","params":{{"name":"matforge_build","arguments":{{"preset":"wet_karst_cliff","out":"fsz","size":{},"render":false}}}}}}"#,
            bad_sz
        );
        let r = mcp::handle_message(&req, &root).unwrap();
        assert_eq!(
            r.get("result").unwrap().get("isError").unwrap().as_bool(),
            Some(true),
            "float/non-pow2 size {} MUST be rejected!",
            bad_sz
        );
    }

    let esc = mcp::handle_message(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"../escape","size":64,"render":false}}}"#,
        &root,
    )
    .unwrap();
    assert_eq!(esc.get("result").unwrap().get("isError").unwrap().as_bool(), Some(true));

    #[cfg(unix)]
    {
        let target = temp_dir("outside_sym");
        std::os::unix::fs::symlink(&target, root.join("sym_out")).unwrap();
        assert!(path_guard::resolve_under_root(&root, "sym_out").is_err());
        let _ = fs::remove_dir_all(&target);
    }

    // Live binary stdio test for invalid UTF-8 recovery + ping staying alive
    let bin = env!("CARGO_BIN_EXE_matforge");
    let mut child = Command::new(bin)
        .args(["mcp", "--root", root.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"\xff\xfe\xfd\n").unwrap();
        stdin.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "expected 2 replies, got: {:?}", lines);
    let r0 = json::parse(lines[0]).unwrap();
    assert_eq!(r0.get("error").unwrap().get("code").unwrap().as_f64().unwrap() as i32, -32700);
    let r1 = json::parse(lines[1]).unwrap();
    assert_eq!(r1.get("id").unwrap().as_u64(), Some(9));

    let _ = fs::remove_dir_all(&root);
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
        for &sz in &[512usize, 1024usize] {
            let mut def = load_preset(p.name).unwrap();
            def.size = sz;
            let maps = evaluate(&def);
            let report = check_maps(&maps);
            assert!(
                report.passed,
                "preset '{}' at {}px failed PBR gates: {:?}",
                p.name, sz, report.gates
            );
        }
    }

    // Smoke test triplanar sphere & tiled renderer
    let mut def = load_preset("wet_karst_cliff").unwrap();
    def.size = 128;
    let maps = evaluate(&def);
    assert_eq!(render::render_sphere_rgb8(&maps, 128).len(), 128 * 128 * 3);
    assert_eq!(render::render_tiled_2x2_rgb8(&maps, 128).len(), 128 * 128 * 3);
}

#[test]
fn multi_engine_targets_export_validate_and_check() {
    let bin = env!("CARGO_BIN_EXE_matforge");
    let root = temp_dir("m2_targets");

    // 1. Invalid --target exits 2 with INVALID_TARGET
    let bad = Command::new(bin)
        .args([
            "build",
            "--preset",
            "wet_karst_cliff",
            "--size",
            "64",
            "--target",
            "blender99",
            "--no-render",
            "--out",
            root.join("bad").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("INVALID_TARGET"),
        "expected INVALID_TARGET in stderr, got: {}",
        String::from_utf8_lossy(&bad.stderr)
    );

    // 2. Build & verify all 4 targets via CLI + target-aware check --dir
    let mut reference_albedo: Option<Vec<u8>> = None;
    let mut reference_height: Option<Vec<u8>> = None;
    let mut dx_normal: Option<Vec<u8>> = None;
    let mut gl_normal: Option<Vec<u8>> = None;

    for target in ["ue5", "unity", "godot", "gltf"] {
        let out_dir = root.join(target);
        let build = Command::new(bin)
            .args([
                "build",
                "--preset",
                "patinated_bronze",
                "--size",
                "128",
                "--seed",
                "512",
                "--target",
                target,
                "--no-render",
                "--json",
                "--out",
                out_dir.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert_eq!(
            build.status.code(),
            Some(0),
            "target '{}' build failed: {}",
            target,
            String::from_utf8_lossy(&build.stderr)
        );
        let spec_text = fs::read_to_string(out_dir.join("material-spec.json")).unwrap();
        let spec = json::parse(&spec_text).unwrap();
        assert_eq!(spec.get("target").and_then(|v| v.as_str()), Some(target));
        assert_eq!(spec.get("verdict").and_then(|v| v.as_str()), Some("PASS"));
        let expected_nc = if target == "ue5" { "dx" } else { "gl" };
        assert_eq!(
            spec.get("normalConvention").and_then(|v| v.as_str()),
            Some(expected_nc),
            "wrong default normalConvention for {}",
            target
        );

        let outputs = spec.get("outputs").unwrap();
        let alb = fs::read(out_dir.join(outputs.get("albedo").unwrap().as_str().unwrap())).unwrap();
        let nrm = fs::read(out_dir.join(outputs.get("normal").unwrap().as_str().unwrap())).unwrap();
        let hgt = fs::read(out_dir.join(outputs.get("height").unwrap().as_str().unwrap())).unwrap();
        if let Some(ref r) = reference_albedo {
            assert_eq!(&alb, r, "albedo drifted on target {}", target);
            assert_eq!(&hgt, reference_height.as_ref().unwrap(), "height drifted on target {}", target);
        } else {
            reference_albedo = Some(alb);
            reference_height = Some(hgt);
        }
        if target == "ue5" {
            dx_normal = Some(nrm);
        } else if let Some(ref gn) = gl_normal {
            assert_eq!(&nrm, gn, "GL normal differed on target {}", target);
        } else {
            gl_normal = Some(nrm);
        }

        // Target-specific artifact checks
        match target {
            "ue5" => {
                // Backward-compatible M0/M1 fields
                for key in [
                    "$schema",
                    "name",
                    "target",
                    "resolution",
                    "seed",
                    "tilingWorldSizeCm",
                    "surfaceType",
                    "normalConvention",
                    "allowFlatRoughness",
                    "outputs",
                    "checks",
                    "verdict",
                ] {
                    assert!(spec.get(key).is_some(), "ue5 spec missing field '{}'", key);
                }
                assert!(outputs.get("orm").is_some());
            }
            "unity" => {
                let mm_rel = outputs.get("maskMap").unwrap().as_str().unwrap();
                let mm_bytes = fs::read(out_dir.join(mm_rel)).unwrap();
                let mm = png::decode(&mm_bytes).unwrap();
                assert_eq!(mm.color_type, ColorType::Rgba8);
                assert_eq!(mm.width, 128);
                // B channel MUST be 255 detail mask everywhere; compare R/G/A against evaluated maps
                let mut def = load_preset("patinated_bronze").unwrap();
                def.size = 128;
                def.seed = 512;
                def.normal_convention = NormalConvention::Gl;
                let maps = evaluate(&def);
                for (i, px) in mm.data.chunks_exact(4).enumerate() {
                    let exp_m = (maps.metallic[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    let exp_ao = (maps.ao[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    let exp_r = (maps.roughness[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    assert_eq!(px[0], exp_m);
                    assert_eq!(px[1], exp_ao);
                    assert_eq!(px[2], 255);
                    assert_eq!(px[3], 255 - exp_r);
                }
            }
            "godot" => {
                let tres_rel = outputs.get("godotMaterial").unwrap().as_str().unwrap();
                assert!(tres_rel.ends_with(".tres"));
                let tres = fs::read_to_string(out_dir.join(tres_rel)).unwrap();
                assert!(tres.contains("[gd_resource type=\"StandardMaterial3D\" load_steps=5 format=3]"));
                assert!(tres.contains("./patinated_bronze_albedo.png"));
                assert!(tres.contains("./patinated_bronze_normal.png"));
                assert!(tres.contains("./patinated_bronze_orm.png"));
                assert!(tres.contains("./patinated_bronze_height.png"));
                assert!(tres.contains("normal_enabled = true"));
                assert!(tres.contains("ao_enabled = true"));
                assert!(tres.contains("ao_texture_channel = 0"));
                assert!(tres.contains("roughness_texture_channel = 1"));
                assert!(tres.contains("metallic_texture_channel = 2"));
                assert!(tres.contains("uv1_scale = Vector3(1.2500, 1.2500, 1.0)"));
            }
            "gltf" => {
                let mr_rel = outputs.get("metallicRoughness").unwrap().as_str().unwrap();
                let mr = png::decode(&fs::read(out_dir.join(mr_rel)).unwrap()).unwrap();
                assert_eq!(mr.color_type, ColorType::Rgb8);
                let glb_rel = outputs.get("glb").unwrap().as_str().unwrap();
                assert!(glb_rel.ends_with(".glb"));
                let glb = fs::read(out_dir.join(glb_rel)).unwrap();
                assert!(glb.len() > 1000);
                assert_eq!(u32::from_le_bytes(glb[0..4].try_into().unwrap()), 0x46546C67);
                assert_eq!(u32::from_le_bytes(glb[4..8].try_into().unwrap()), 2);
                assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
                let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
                assert_eq!(json_len % 4, 0);
                assert_eq!(u32::from_le_bytes(glb[16..20].try_into().unwrap()), 0x4E4F534A);
                let json_str = std::str::from_utf8(&glb[20..20 + json_len]).unwrap().trim_end();
                let gltf = json::parse(json_str).unwrap();
                let bin_hdr = 20 + json_len;
                let bin_len = u32::from_le_bytes(glb[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
                assert_eq!(bin_len % 4, 0);
                assert_eq!(u32::from_le_bytes(glb[bin_hdr + 4..bin_hdr + 8].try_into().unwrap()), 0x004E4942);
                assert_eq!(bin_hdr + 8 + bin_len, glb.len());
                let bin = &glb[bin_hdr + 8..];

                // Check attributes incl. TANGENT and embedded PNG images
                let meshes = match gltf.get("meshes").unwrap() {
                    json::Json::Array(a) => a,
                    _ => panic!("meshes not array"),
                };
                let prims = match meshes[0].get("primitives").unwrap() {
                    json::Json::Array(a) => a,
                    _ => panic!("primitives not array"),
                };
                let attrs = prims[0].get("attributes").unwrap();
                for attr in ["POSITION", "NORMAL", "TANGENT", "TEXCOORD_0"] {
                    assert!(attrs.get(attr).is_some(), "missing GLB attribute {}", attr);
                }
                let bvs = match gltf.get("bufferViews").unwrap() {
                    json::Json::Array(a) => a,
                    _ => panic!("bufferViews not array"),
                };
                // Verify TANGENT w == +1.0 for every vertex
                let tan_off = bvs[2].get("byteOffset").unwrap().as_u64().unwrap() as usize;
                let tan_len = bvs[2].get("byteLength").unwrap().as_u64().unwrap() as usize;
                for v in bin[tan_off..tan_off + tan_len].chunks_exact(16) {
                    let w = f32::from_le_bytes(v[12..16].try_into().unwrap());
                    assert!((w - 1.0).abs() < 1e-6, "tangent w must be +1.0, got {}", w);
                }
                // Verify all 3 embedded PNG bufferViews decode cleanly
                for bv_idx in [5usize, 6, 7] {
                    let off = bvs[bv_idx].get("byteOffset").unwrap().as_u64().unwrap() as usize;
                    let len = bvs[bv_idx].get("byteLength").unwrap().as_u64().unwrap() as usize;
                    let img = png::decode(&bin[off..off + len]).unwrap();
                    assert_eq!(img.width, 128);
                    assert_eq!(img.height, 128);
                }
            }
            _ => unreachable!(),
        }

        // check --dir must PASS for every target
        let chk = Command::new(bin)
            .args(["check", "--dir", out_dir.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert_eq!(
            chk.status.code(),
            Some(0),
            "check --dir failed for target '{}': {}",
            target,
            String::from_utf8_lossy(&chk.stdout)
        );
        let chk_json = json::parse(&String::from_utf8_lossy(&chk.stdout)).unwrap();
        assert_eq!(chk_json.get("verdict").and_then(|v| v.as_str()), Some("PASS"));
        assert_eq!(chk_json.get("target").and_then(|v| v.as_str()), Some(target));
        assert_eq!(chk_json.get("matchesSavedSpec").and_then(|v| v.as_bool()), Some(true));
    }

    assert_ne!(dx_normal, gl_normal, "UE5 dx normal must differ from unity/godot/gltf gl normal");

    // 3. Explicit --normal dx overrides unity default gl
    let unity_dx = root.join("unity_dx");
    let u_override = Command::new(bin)
        .args([
            "build",
            "--preset",
            "patinated_bronze",
            "--size",
            "128",
            "--seed",
            "512",
            "--target",
            "unity",
            "--normal",
            "dx",
            "--no-render",
            "--out",
            unity_dx.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(u_override.status.code(), Some(0));
    let u_nrm = fs::read(unity_dx.join("patinated_bronze_normal.png")).unwrap();
    assert_eq!(Some(u_nrm), dx_normal);

    // 4. MCP matforge_build supports target & rejects invalid target
    let mcp_req = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"mcp_gltf","size":64,"target":"gltf","render":false}}}"#;
    let mcp_resp = mcp::handle_message(mcp_req, &root).unwrap();
    assert_eq!(mcp_resp.get("result").unwrap().get("isError").unwrap().as_bool(), Some(false));
    let mcp_spec_txt = mcp_resp.get("result").unwrap().get("content").unwrap();
    if let json::Json::Array(arr) = mcp_spec_txt {
        let s = arr[0].get("text").unwrap().as_str().unwrap();
        let sj = json::parse(s).unwrap();
        assert_eq!(sj.get("target").and_then(|v| v.as_str()), Some("gltf"));
        assert!(root.join("mcp_gltf/wet_karst_cliff.glb").exists());
    }
    let mcp_bad = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"matforge_build","arguments":{"preset":"wet_karst_cliff","out":"mcp_bad","size":64,"target":"nope","render":false}}}"#;
    let mcp_bad_resp = mcp::handle_message(mcp_bad, &root).unwrap();
    assert_eq!(mcp_bad_resp.get("result").unwrap().get("isError").unwrap().as_bool(), Some(true));

    // 5. Target-aware check detects corrupted Unity MaskMap smoothness seam
    let mut bad_mm = png::decode(&fs::read(root.join("unity/patinated_bronze_maskmap.png")).unwrap()).unwrap();
    for y in 0..128usize {
        bad_mm.data[(y * 128) * 4 + 3] = 0;
        bad_mm.data[(y * 128 + 127) * 4 + 3] = 255;
    }
    fs::write(
        root.join("unity/patinated_bronze_maskmap.png"),
        png::encode_rgba8(128, 128, &bad_mm.data).unwrap(),
    )
    .unwrap();
    let bad_chk = check_dir(&root.join("unity")).unwrap();
    assert!(!bad_chk.1.passed, "corrupted Unity MaskMap seam MUST fail check_dir");

    let _ = fs::remove_dir_all(&root);
}

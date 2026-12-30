use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use matforge::check;
use matforge::dsl::{self, MAX_SCRIPT_BYTES, SPEC_TEXT};
use matforge::eval;
use matforge::json::Json;
use matforge::material::NormalConvention;
use matforge::mcp;
use matforge::path_guard;
use matforge::png;
use matforge::presets::{self, PRESETS};
use matforge::render;
use matforge::VERSION;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return ExitCode::SUCCESS;
    }

    let code = match args[0].as_str() {
        "--version" | "-V" | "version" => {
            println!("{}", VERSION);
            0
        }
        "spec" => {
            print!("{}", SPEC_TEXT);
            0
        }
        "presets" => cmd_presets(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "gallery" => cmd_gallery(&args[1..]),
        "mcp" => cmd_mcp(&args[1..]),
        other => {
            eprintln!("error: unknown command '{}'\n", other);
            print_help();
            2
        }
    };
    ExitCode::from(code as u8)
}

fn print_help() {
    println!(
        "matforge {} — Pure-Rust zero-dependency headless procedural PBR material engine

USAGE:
  matforge --version
  matforge spec
  matforge presets [--json]
  matforge build (<file.mf> | --preset <name>) --out <dir> [--size 64..4096] [--seed <u64>] [--normal|--normal-convention dx|gl] [--no-render] [--json]
  matforge check --dir <outDir> [--json]
  matforge gallery --out <dir> [--size 64..4096] [--json]
  matforge mcp --root <dir>

EXIT CODES:
  0  PASS
  1  PBR gate check FAIL
  2  usage / parse / symlink error",
        VERSION
    );
}

fn cmd_presets(args: &[String]) -> i32 {
    let as_json = args.iter().any(|a| a == "--json");
    if as_json {
        let items: Vec<Json> = PRESETS
            .iter()
            .map(|p| {
                let mut m = BTreeMap::new();
                m.insert("name".into(), Json::String(p.name.into()));
                m.insert("surface".into(), Json::String(p.surface.into()));
                m.insert("description".into(), Json::String(p.description.into()));
                Json::Object(m)
            })
            .collect();
        print!("{}", Json::Array(items).to_pretty_string());
    } else {
        for p in PRESETS {
            println!("{:<24} {:<10} {}", p.name, p.surface, p.description);
        }
    }
    0
}

fn cmd_build(args: &[String]) -> i32 {
    let mut script_path: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut out_dir: Option<String> = None;
    let mut size_override: Option<usize> = None;
    let mut seed_override: Option<u64> = None;
    let mut normal_override: Option<NormalConvention> = None;
    let mut do_render = true;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --preset requires a value");
                    return 2;
                }
                preset_name = Some(args[i].clone());
            }
            "--out" | "-o" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --out requires a directory");
                    return 2;
                }
                out_dir = Some(args[i].clone());
            }
            "--size" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --size requires a number");
                    return 2;
                }
                match args[i].parse::<usize>() {
                    Ok(s) if dsl::is_valid_size(s) => size_override = Some(s),
                    _ => {
                        eprintln!(
                            "error: invalid --size '{}' (must be power-of-2: 64, 128, 256, 512, 1024, 2048, or 4096)",
                            args[i]
                        );
                        return 2;
                    }
                }
            }
            "--seed" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --seed requires a u64");
                    return 2;
                }
                match args[i].parse::<u64>() {
                    Ok(s) => seed_override = Some(s),
                    Err(_) => {
                        eprintln!("error: invalid --seed '{}'", args[i]);
                        return 2;
                    }
                }
            }
            "--normal" | "--normal-convention" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --normal requires dx or gl");
                    return 2;
                }
                match NormalConvention::parse(&args[i]) {
                    Some(c) => normal_override = Some(c),
                    None => {
                        eprintln!("error: invalid --normal '{}' (use dx or gl)", args[i]);
                        return 2;
                    }
                }
            }
            "--no-render" => do_render = false,
            "--json" => as_json = true,
            flag if flag.starts_with('-') => {
                eprintln!("error: unknown option '{}'", flag);
                return 2;
            }
            pos => {
                if script_path.is_some() {
                    eprintln!("error: unexpected extra argument '{}'", pos);
                    return 2;
                }
                script_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let out_str = match out_dir {
        Some(o) => o,
        None => {
            eprintln!("error: --out <dir> is required");
            return 2;
        }
    };
    let out = PathBuf::from(&out_str);
    if let Err(e) = path_guard::ensure_safe_dir(&out) {
        eprintln!("error: {}", e);
        return 2;
    }

    let mut def = match (script_path, preset_name) {
        (Some(_), Some(_)) => {
            eprintln!("error: pass either <file.mf> OR --preset <name>, not both");
            return 2;
        }
        (None, None) => {
            eprintln!("error: pass either <file.mf> or --preset <name>");
            return 2;
        }
        (Some(p), None) => {
            let pp = Path::new(&p);
            if let Err(e) = path_guard::validate_no_symlink_or_traversal(pp) {
                eprintln!("error: {}", e);
                return 2;
            }
            let meta = match fs::symlink_metadata(pp) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("error: cannot read '{}': {}", p, e);
                    return 2;
                }
            };
            if meta.len() as usize > MAX_SCRIPT_BYTES {
                eprintln!("error: script exceeds {} byte limit", MAX_SCRIPT_BYTES);
                return 2;
            }
            let src = match fs::read_to_string(pp) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: cannot read '{}': {}", p, e);
                    return 2;
                }
            };
            match dsl::parse_script(&src) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("parse error: {}", e);
                    return 2;
                }
            }
        }
        (None, Some(name)) => match presets::load_preset(&name) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("error: {}", e);
                return 2;
            }
        },
    };

    if let Some(s) = size_override {
        def.size = s;
    }
    if let Some(sd) = seed_override {
        def.seed = sd;
    }
    if let Some(nc) = normal_override {
        def.normal_convention = nc;
    }

    let t0 = Instant::now();
    let maps = eval::evaluate(&def);
    let gen_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let report = check::check_maps(&maps);

    let sz = maps.size as u32;
    let encode_and_write = |filename: &str, bytes: Result<Vec<u8>, png::PngError>| -> Result<(), String> {
        let data = bytes.map_err(|e| e.to_string())?;
        path_guard::safe_write_file(&out, filename, &data).map_err(|e| e.to_string())?;
        Ok(())
    };

    let t_enc = Instant::now();
    if let Err(e) = encode_and_write(
        &format!("{}_albedo.png", maps.name),
        png::encode_rgb8(sz, sz, &maps.albedo_srgb8()),
    )
    .and_then(|_| {
        encode_and_write(
            &format!("{}_normal.png", maps.name),
            png::encode_rgb8(sz, sz, &maps.normal_rgb8()),
        )
    })
    .and_then(|_| {
        encode_and_write(
            &format!("{}_orm.png", maps.name),
            png::encode_rgb8(sz, sz, &maps.orm_rgb8()),
        )
    })
    .and_then(|_| {
        encode_and_write(
            &format!("{}_height.png", maps.name),
            png::encode_gray16(sz, sz, &maps.height_u16()),
        )
    }) {
        eprintln!("error: {}", e);
        return 2;
    }
    let enc_ms = t_enc.elapsed().as_secs_f64() * 1000.0;

    let mut render_ms = 0.0;
    if do_render {
        let tr = Instant::now();
        let sphere = render::render_sphere_rgb8(&maps, 512);
        let tiled = render::render_tiled_2x2_rgb8(&maps, 512);
        let quad = render::render_quad_rgb8(&maps, &report, &sphere, &tiled);
        if let Err(e) = encode_and_write("preview-sphere.png", png::encode_rgb8(512, 512, &sphere))
            .and_then(|_| {
                encode_and_write("preview-tiled-2x2.png", png::encode_rgb8(512, 512, &tiled))
            })
            .and_then(|_| encode_and_write("preview-quad.png", png::encode_rgb8(1024, 768, &quad)))
        {
            eprintln!("error: {}", e);
            return 2;
        }
        render_ms = tr.elapsed().as_secs_f64() * 1000.0;
    }

    let spec_json = check::build_spec_json(&maps, &report, do_render);
    if let Err(e) = path_guard::safe_write_file(
        &out,
        "material-spec.json",
        spec_json.to_pretty_string().as_bytes(),
    ) {
        eprintln!("error: {}", e);
        return 2;
    }

    if as_json {
        print!("{}", spec_json.to_pretty_string());
    } else {
        println!(
            "{}  {}px  seed={}  normal={}  gen={:.1}ms  enc={:.1}ms  render={:.1}ms  verdict={}",
            maps.name,
            maps.size,
            maps.seed,
            maps.normal_convention.as_str(),
            gen_ms,
            enc_ms,
            render_ms,
            if report.passed { "PASS" } else { "FAIL" }
        );
        for g in &report.gates {
            println!(
                "  [{}] {:<24} {:<10} ({})",
                if g.passed { "PASS" } else { "FAIL" },
                g.code,
                format!("{:.4}", g.value),
                g.detail
            );
        }
    }

    if report.passed { 0 } else { 1 }
}

fn cmd_check(args: &[String]) -> i32 {
    let mut dir_opt: Option<String> = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --dir requires a path");
                    return 2;
                }
                dir_opt = Some(args[i].clone());
            }
            "--json" => as_json = true,
            other => {
                eprintln!("error: unknown option '{}'", other);
                return 2;
            }
        }
        i += 1;
    }
    let dir_str = match dir_opt {
        Some(d) => d,
        None => {
            eprintln!("error: --dir <outDir> is required");
            return 2;
        }
    };
    let dir = Path::new(&dir_str);
    if let Err(e) = path_guard::validate_no_symlink_or_traversal(dir) {
        eprintln!("error: {}", e);
        return 2;
    }

    // Check directory & all referenced PNGs against symlinks/escapes and spec consistency
    let check_res = check::check_dir_contained(dir, None);
    match check_res {
        Ok(out) => {
            let live = if out.report.passed { "PASS" } else { "FAIL" };
            let saved_str = out.saved_verdict.clone().unwrap_or_else(|| "NONE".into());
            if as_json {
                let mut m = BTreeMap::new();
                m.insert("name".into(), Json::String(out.name));
                m.insert("verdict".into(), Json::String(live.into()));
                if let Some(sv) = out.saved_verdict {
                    m.insert("savedVerdict".into(), Json::String(sv));
                }
                m.insert("matchesSavedSpec".into(), Json::Bool(out.matches_saved_spec));
                m.insert("checks".into(), out.report.to_json());
                print!("{}", Json::Object(m).to_pretty_string());
            } else {
                println!(
                    "{}  saved={}  live={}  matchesSavedSpec={}",
                    out.name, saved_str, live, out.matches_saved_spec
                );
                for g in &out.report.gates {
                    println!(
                        "  [{}] {:<24} {:<10} ({})",
                        if g.passed { "PASS" } else { "FAIL" },
                        g.code,
                        format!("{:.4}", g.value),
                        g.detail
                    );
                }
            }
            if out.report.passed { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("error: {}", e);
            if e.contains("SYMLINK_ESCAPE") { 2 } else { 2 }
        }
    }
}

fn cmd_gallery(args: &[String]) -> i32 {
    let mut out_opt: Option<String> = None;
    let mut size: usize = 512;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --out requires a directory");
                    return 2;
                }
                out_opt = Some(args[i].clone());
            }
            "--size" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --size requires a number");
                    return 2;
                }
                match args[i].parse::<usize>() {
                    Ok(s) if dsl::is_valid_size(s) => size = s,
                    _ => {
                        eprintln!(
                            "error: invalid --size '{}' (must be power-of-2: 64, 128, 256, 512, 1024, 2048, or 4096)",
                            args[i]
                        );
                        return 2;
                    }
                }
            }
            "--json" => as_json = true,
            other => {
                eprintln!("error: unknown option '{}'", other);
                return 2;
            }
        }
        i += 1;
    }
    let out_str = match out_opt {
        Some(o) => o,
        None => {
            eprintln!("error: --out <dir> is required");
            return 2;
        }
    };
    let out = PathBuf::from(&out_str);
    if let Err(e) = path_guard::ensure_safe_dir(&out) {
        eprintln!("error: {}", e);
        return 2;
    }

    let mut built = Vec::with_capacity(PRESETS.len());
    let mut all_pass = true;
    let mut summary = Vec::new();

    for p in PRESETS {
        let mut def = match presets::load_preset(p.name) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("error: {}", e);
                return 2;
            }
        };
        def.size = size;
        let maps = eval::evaluate(&def);
        let report = check::check_maps(&maps);
        if !report.passed {
            all_pass = false;
        }
        let sphere = render::render_sphere_rgb8(&maps, 512);
        let tiled = render::render_tiled_2x2_rgb8(&maps, 512);
        let quad = render::render_quad_rgb8(&maps, &report, &sphere, &tiled);

        let sub = out.join(p.name);
        if let Err(e) = path_guard::ensure_safe_dir(&sub) {
            eprintln!("error: {}", e);
            return 2;
        }
        let sz = maps.size as u32;
        if let Err(e) = (|| -> Result<(), String> {
            path_guard::safe_write_file(
                &sub,
                &format!("{}_albedo.png", maps.name),
                &png::encode_rgb8(sz, sz, &maps.albedo_srgb8()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                &format!("{}_normal.png", maps.name),
                &png::encode_rgb8(sz, sz, &maps.normal_rgb8()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                &format!("{}_orm.png", maps.name),
                &png::encode_rgb8(sz, sz, &maps.orm_rgb8()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                &format!("{}_height.png", maps.name),
                &png::encode_gray16(sz, sz, &maps.height_u16()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                "preview-sphere.png",
                &png::encode_rgb8(512, 512, &sphere).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                "preview-tiled-2x2.png",
                &png::encode_rgb8(512, 512, &tiled).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            path_guard::safe_write_file(
                &sub,
                "preview-quad.png",
                &png::encode_rgb8(1024, 768, &quad).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            let spec_json = check::build_spec_json(&maps, &report, true);
            path_guard::safe_write_file(
                &sub,
                "material-spec.json",
                spec_json.to_pretty_string().as_bytes(),
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })() {
            eprintln!("error: {}", e);
            return 2;
        }

        let mut sm = BTreeMap::new();
        sm.insert("name".into(), Json::String(maps.name.clone()));
        sm.insert("surface".into(), Json::String(maps.surface_type.as_str().into()));
        sm.insert("verdict".into(), Json::String(if report.passed { "PASS" } else { "FAIL" }.into()));
        sm.insert("maxSeamErr".into(), Json::Number((report.max_seam_err * 10000.0).round() / 10000.0));
        sm.insert("albedoInRangePct".into(), Json::Number((report.albedo_in_range_pct * 100.0).round() / 100.0));
        sm.insert("normalValidPct".into(), Json::Number((report.normal_valid_pct * 100.0).round() / 100.0));
        sm.insert("roughnessStd".into(), Json::Number((report.roughness_std * 10000.0).round() / 10000.0));
        summary.push(Json::Object(sm));

        built.push((maps, report, sphere));
    }

    let gallery_input: Vec<(&matforge::material::MaterialMaps, &check::CheckReport, &[u8])> = built
        .iter()
        .map(|(m, r, s)| (m, r, s.as_slice()))
        .collect();
    let gallery_rgb = render::render_gallery_12_rgb8(&gallery_input);
    match png::encode_rgb8(1600, 1280, &gallery_rgb) {
        Ok(bytes) => {
            if let Err(e) = path_guard::safe_write_file(&out, "gallery-12.png", &bytes) {
                eprintln!("error: {}", e);
                return 2;
            }
        }
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    }

    if as_json {
        let mut root = BTreeMap::new();
        root.insert("verdict".into(), Json::String(if all_pass { "PASS" } else { "FAIL" }.into()));
        root.insert("gallery".into(), Json::String("gallery-12.png".into()));
        root.insert("presets".into(), Json::Array(summary));
        print!("{}", Json::Object(root).to_pretty_string());
    } else {
        for (m, r, _) in &built {
            println!(
                "  [{}] {:<24} seam={:.4} albedo={:.1}% normal={:.1}% roughStd={:.4}",
                if r.passed { "PASS" } else { "FAIL" },
                m.name,
                r.max_seam_err,
                r.albedo_in_range_pct,
                r.normal_valid_pct,
                r.roughness_std
            );
        }
        println!("gallery: {} presets -> {}", built.len(), if all_pass { "PASS" } else { "FAIL" });
    }

    if all_pass { 0 } else { 1 }
}

fn cmd_mcp(args: &[String]) -> i32 {
    let mut root_opt: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: --root requires a directory");
                    return 2;
                }
                root_opt = Some(args[i].clone());
            }
            other => {
                eprintln!("error: unknown option '{}'", other);
                return 2;
            }
        }
        i += 1;
    }
    let root_str = match root_opt {
        Some(r) => r,
        None => ".".to_string(),
    };
    let root = Path::new(&root_str);
    if let Err(e) = path_guard::validate_no_symlink_or_traversal(root) {
        eprintln!("error: {}", e);
        return 2;
    }
    if let Err(e) = mcp::serve_stdio(root) {
        eprintln!("error: {}", e);
        return 2;
    }
    0
}

//! Hardened JSON-RPC 2.0 stdio MCP server exposing matforge tools with strict `--root` containment.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::check;
use crate::dsl::{self, SPEC_TEXT};
use crate::eval;
use crate::json::{self, Json, MAX_JSON_BYTES};
use crate::material::NormalConvention;
use crate::path_guard;
use crate::png;
use crate::presets::PRESETS;
use crate::render;
use crate::VERSION;

/// Reads a single `\n`-delimited line as raw bytes with a hard `MAX_JSON_BYTES` cap
/// **before** UTF-8 decoding or trimming.
fn read_bounded_line(reader: &mut impl BufRead) -> io::Result<Option<Result<Vec<u8>, String>>> {
    let mut buf = Vec::new();
    let mut total = 0usize;
    let mut exceeded = false;

    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            if total == 0 {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let chunk_len = pos + 1;
            total += chunk_len;
            if total > MAX_JSON_BYTES {
                exceeded = true;
            } else {
                buf.extend_from_slice(&avail[..pos]);
            }
            reader.consume(chunk_len);
            break;
        } else {
            let chunk_len = avail.len();
            total += chunk_len;
            if total > MAX_JSON_BYTES {
                exceeded = true;
            } else {
                buf.extend_from_slice(avail);
            }
            reader.consume(chunk_len);
        }
    }

    if exceeded {
        return Ok(Some(Err(format!(
            "request exceeds {} byte limit",
            MAX_JSON_BYTES
        ))));
    }
    Ok(Some(Ok(buf)))
}

pub fn serve_stdio(root: &Path) -> Result<(), String> {
    if !root.exists() {
        fs::create_dir_all(root)
            .map_err(|e| format!("cannot create root '{}': {}", root.display(), e))?;
    }
    let root_canon = fs::canonicalize(root)
        .map_err(|e| format!("cannot canonicalize root '{}': {}", root.display(), e))?;

    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    loop {
        let line_res = match read_bounded_line(&mut reader) {
            Ok(Some(v)) => v,
            Ok(None) => break,
            Err(_) => break,
        };
        let resp = match line_res {
            Err(msg) => Some(jsonrpc_error(Json::Null, -32700, &format!("Parse error: {}", msg))),
            Ok(raw_bytes) => {
                // Trim ASCII whitespace without decoding invalid UTF-8 yet
                let start = raw_bytes
                    .iter()
                    .position(|b| !b.is_ascii_whitespace())
                    .unwrap_or(raw_bytes.len());
                if start == raw_bytes.len() {
                    continue;
                }
                let end = raw_bytes
                    .iter()
                    .rposition(|b| !b.is_ascii_whitespace())
                    .map(|p| p + 1)
                    .unwrap_or(start);
                match std::str::from_utf8(&raw_bytes[start..end]) {
                    Ok(trimmed) => handle_message(trimmed, &root_canon),
                    Err(_) => Some(jsonrpc_error(
                        Json::Null,
                        -32700,
                        "Parse error: invalid UTF-8 byte sequence",
                    )),
                }
            }
        };
        if let Some(r) = resp {
            let s = r.to_compact_string();
            let _ = writeln!(out, "{}", s);
            let _ = out.flush();
        }
    }
    Ok(())
}

pub fn handle_message(raw: &str, root: &Path) -> Option<Json> {
    if raw.len() > MAX_JSON_BYTES {
        return Some(jsonrpc_error(
            Json::Null,
            -32700,
            "Parse error: request exceeds 8 MiB limit",
        ));
    }
    let msg = match json::parse(raw) {
        Ok(v) => v,
        Err(e) => return Some(jsonrpc_error(Json::Null, -32700, &format!("Parse error: {}", e))),
    };
    if !matches!(msg, Json::Object(_)) {
        return Some(jsonrpc_error(
            Json::Null,
            -32600,
            "Invalid Request: expected JSON object",
        ));
    }
    let id_opt = msg.get("id").cloned();
    let jsonrpc_ok = msg.get("jsonrpc").and_then(|v| v.as_str()) == Some("2.0");
    if !jsonrpc_ok {
        return Some(jsonrpc_error(
            id_opt.unwrap_or(Json::Null),
            -32600,
            "Invalid Request: 'jsonrpc' must equal '2.0'",
        ));
    }
    let method = match msg.get("method").and_then(|v| v.as_str()) {
        Some(m) if !m.is_empty() => m,
        _ => {
            return Some(jsonrpc_error(
                id_opt.unwrap_or(Json::Null),
                -32600,
                "Invalid Request: missing or invalid 'method'",
            ));
        }
    };
    let params = msg
        .get("params")
        .cloned()
        .unwrap_or(Json::Object(BTreeMap::new()));

    // Notifications (no id) get no response
    let id = match id_opt {
        Some(i) => i,
        None => return None,
    };

    let result = match method {
        "initialize" => {
            let mut caps = BTreeMap::new();
            caps.insert("tools".into(), Json::Object(BTreeMap::new()));
            let mut server_info = BTreeMap::new();
            server_info.insert("name".into(), Json::String("matforge".into()));
            server_info.insert("version".into(), Json::String(VERSION.into()));
            let mut res = BTreeMap::new();
            res.insert("protocolVersion".into(), Json::String("2024-11-05".into()));
            res.insert("capabilities".into(), Json::Object(caps));
            res.insert("serverInfo".into(), Json::Object(server_info));
            Ok(Json::Object(res))
        }
        "ping" => Ok(Json::Object(BTreeMap::new())),
        "tools/list" => Ok(tools_list()),
        "tools/call" => handle_tool_call(&params, root),
        other => return Some(jsonrpc_error(id, -32601, &format!("Method not found: {}", other))),
    };

    Some(match result {
        Ok(val) => jsonrpc_result(id, val),
        Err((code, msg)) => jsonrpc_error(id, code, &msg),
    })
}

fn jsonrpc_result(id: Json, result: Json) -> Json {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), Json::String("2.0".into()));
    obj.insert("id".into(), id);
    obj.insert("result".into(), result);
    Json::Object(obj)
}

fn jsonrpc_error(id: Json, code: i32, message: &str) -> Json {
    let mut err = BTreeMap::new();
    err.insert("code".into(), Json::Number(code as f64));
    err.insert("message".into(), Json::String(message.into()));
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".into(), Json::String("2.0".into()));
    obj.insert("id".into(), id);
    obj.insert("error".into(), Json::Object(err));
    Json::Object(obj)
}

fn tool_schema(
    name: &str,
    description: &str,
    props: BTreeMap<String, Json>,
    required: &[&str],
) -> Json {
    let mut schema = BTreeMap::new();
    schema.insert("type".into(), Json::String("object".into()));
    schema.insert("properties".into(), Json::Object(props));
    schema.insert(
        "required".into(),
        Json::Array(required.iter().map(|s| Json::String((*s).into())).collect()),
    );
    let mut t = BTreeMap::new();
    t.insert("name".into(), Json::String(name.into()));
    t.insert("description".into(), Json::String(description.into()));
    t.insert("inputSchema".into(), Json::Object(schema));
    Json::Object(t)
}

fn prop_str(desc: &str) -> Json {
    let mut m = BTreeMap::new();
    m.insert("type".into(), Json::String("string".into()));
    m.insert("description".into(), Json::String(desc.into()));
    Json::Object(m)
}

fn prop_int(desc: &str) -> Json {
    let mut m = BTreeMap::new();
    m.insert("type".into(), Json::String("integer".into()));
    m.insert("description".into(), Json::String(desc.into()));
    Json::Object(m)
}

fn prop_bool(desc: &str) -> Json {
    let mut m = BTreeMap::new();
    m.insert("type".into(), Json::String("boolean".into()));
    m.insert("description".into(), Json::String(desc.into()));
    Json::Object(m)
}

fn tools_list() -> Json {
    let mut build_props = BTreeMap::new();
    build_props.insert("preset".into(), prop_str("Built-in preset name"));
    build_props.insert("file".into(), prop_str("Path to .mf script relative to --root"));
    build_props.insert("script".into(), prop_str("Inline .mf DSL script text"));
    build_props.insert("out".into(), prop_str("Output directory relative to --root"));
    build_props.insert("size".into(), prop_int("Power-of-2 resolution: 64..4096"));
    build_props.insert("seed".into(), prop_int("Lossless deterministic u64 seed"));
    build_props.insert("normal".into(), prop_str("Normal map convention: dx or gl"));
    build_props.insert("render".into(), prop_bool("Render studio preview PNGs (default true)"));

    let mut check_props = BTreeMap::new();
    check_props.insert("dir".into(), prop_str("Built material directory relative to --root"));

    let tools = vec![
        tool_schema(
            "matforge_spec",
            "Returns the compact matforge .mf DSL specification (<= 1,400 tokens).",
            BTreeMap::new(),
            &[],
        ),
        tool_schema(
            "matforge_presets",
            "Lists all 12 built-in studio-quality procedural PBR presets.",
            BTreeMap::new(),
            &[],
        ),
        tool_schema(
            "matforge_build",
            "Builds a seamless procedural PBR material set, runs all 4 PBR gates, and writes outputs under --root.",
            build_props,
            &["out"],
        ),
        tool_schema(
            "matforge_check",
            "Re-validates an existing built material directory under --root against all 4 PBR gates.",
            check_props,
            &["dir"],
        ),
    ];

    let mut res = BTreeMap::new();
    res.insert("tools".into(), Json::Array(tools));
    Json::Object(res)
}

fn text_result(text: String, is_error: bool) -> Json {
    let mut item = BTreeMap::new();
    item.insert("type".into(), Json::String("text".into()));
    item.insert("text".into(), Json::String(text));
    let mut res = BTreeMap::new();
    res.insert("content".into(), Json::Array(vec![Json::Object(item)]));
    res.insert("isError".into(), Json::Bool(is_error));
    Json::Object(res)
}

fn handle_tool_call(params: &Json, root: &Path) -> Result<Json, (i32, String)> {
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or((-32602, "tools/call missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or(Json::Object(BTreeMap::new()));

    match name {
        "matforge_spec" => Ok(text_result(SPEC_TEXT.to_string(), false)),
        "matforge_presets" => {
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
            Ok(text_result(Json::Array(items).to_pretty_string(), false))
        }
        "matforge_build" => {
            let out_rel = match args.get("out").and_then(|v| v.as_str()) {
                Some(s) => s,
                None => return Ok(text_result("missing required argument 'out'".into(), true)),
            };
            let out_dir = match path_guard::resolve_under_root(root, out_rel) {
                Ok(p) => p,
                Err(e) => return Ok(text_result(e.to_string(), true)),
            };
            if let Err(e) = path_guard::ensure_safe_dir(&out_dir) {
                return Ok(text_result(e.to_string(), true));
            }

            let mut def = if let Some(preset) = args.get("preset").and_then(|v| v.as_str()) {
                match crate::presets::load_preset(preset) {
                    Ok(d) => d,
                    Err(e) => return Ok(text_result(e, true)),
                }
            } else if let Some(script) = args.get("script").and_then(|v| v.as_str()) {
                match dsl::parse_script(script) {
                    Ok(d) => d,
                    Err(e) => return Ok(text_result(e.to_string(), true)),
                }
            } else if let Some(file_rel) = args.get("file").and_then(|v| v.as_str()) {
                let fp = match path_guard::resolve_under_root(root, file_rel) {
                    Ok(p) => p,
                    Err(e) => return Ok(text_result(e.to_string(), true)),
                };
                let src = match fs::read_to_string(&fp) {
                    Ok(s) => s,
                    Err(e) => return Ok(text_result(format!("cannot read script: {}", e), true)),
                };
                match dsl::parse_script(&src) {
                    Ok(d) => d,
                    Err(e) => return Ok(text_result(e.to_string(), true)),
                }
            } else {
                return Ok(text_result(
                    "provide one of 'preset', 'file', or 'script'".into(),
                    true,
                ));
            };

            if let Some(sz_val) = args.get("size") {
                match sz_val.as_u64() {
                    Some(sz) if dsl::is_valid_size(sz as usize) => def.size = sz as usize,
                    _ => {
                        return Ok(text_result(
                            "size must be a power-of-2 integer (64, 128, 256, 512, 1024, 2048, or 4096)".into(),
                            true,
                        ));
                    }
                }
            }
            if let Some(seed_val) = args.get("seed") {
                match seed_val.as_u64() {
                    Some(seed) => def.seed = seed,
                    None => {
                        return Ok(text_result(
                            "seed must be an exact non-negative u64 integer".into(),
                            true,
                        ));
                    }
                }
            }
            if let Some(ns) = args.get("normal").and_then(|v| v.as_str()) {
                match NormalConvention::parse(ns) {
                    Some(c) => def.normal_convention = c,
                    None => return Ok(text_result("normal must be 'dx' or 'gl'".into(), true)),
                }
            }
            let do_render = args.get("render").and_then(|v| v.as_bool()).unwrap_or(true);

            let maps = eval::evaluate(&def);
            let report = check::check_maps(&maps);

            let sz = maps.size as u32;
            let write_res = (|| -> Result<(), String> {
                let a = png::encode_rgb8(sz, sz, &maps.albedo_srgb8()).map_err(|e| e.to_string())?;
                let n = png::encode_rgb8(sz, sz, &maps.normal_rgb8()).map_err(|e| e.to_string())?;
                let o = png::encode_rgb8(sz, sz, &maps.orm_rgb8()).map_err(|e| e.to_string())?;
                let h = png::encode_gray16(sz, sz, &maps.height_u16()).map_err(|e| e.to_string())?;
                path_guard::safe_write_file(&out_dir, &format!("{}_albedo.png", maps.name), &a)
                    .map_err(|e| e.to_string())?;
                path_guard::safe_write_file(&out_dir, &format!("{}_normal.png", maps.name), &n)
                    .map_err(|e| e.to_string())?;
                path_guard::safe_write_file(&out_dir, &format!("{}_orm.png", maps.name), &o)
                    .map_err(|e| e.to_string())?;
                path_guard::safe_write_file(&out_dir, &format!("{}_height.png", maps.name), &h)
                    .map_err(|e| e.to_string())?;
                if do_render {
                    let sp = render::render_sphere_rgb8(&maps, 512);
                    let tl = render::render_tiled_2x2_rgb8(&maps, 512);
                    let qd = render::render_quad_rgb8(&maps, &report, &sp, &tl);
                    path_guard::safe_write_file(
                        &out_dir,
                        "preview-sphere.png",
                        &png::encode_rgb8(512, 512, &sp).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                    path_guard::safe_write_file(
                        &out_dir,
                        "preview-tiled-2x2.png",
                        &png::encode_rgb8(512, 512, &tl).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                    path_guard::safe_write_file(
                        &out_dir,
                        "preview-quad.png",
                        &png::encode_rgb8(1024, 768, &qd).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                }
                let spec_json = check::build_spec_json(&maps, &report, do_render);
                path_guard::safe_write_file(
                    &out_dir,
                    "material-spec.json",
                    spec_json.to_pretty_string().as_bytes(),
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            })();

            if let Err(e) = write_res {
                return Ok(text_result(e, true));
            }
            let spec_json = check::build_spec_json(&maps, &report, do_render);
            Ok(text_result(spec_json.to_pretty_string(), !report.passed))
        }
        "matforge_check" => {
            let dir_rel = match args.get("dir").and_then(|v| v.as_str()) {
                Some(s) => s,
                None => return Ok(text_result("missing required argument 'dir'".into(), true)),
            };
            let dir = match path_guard::resolve_under_root(root, dir_rel) {
                Ok(p) => p,
                Err(e) => return Ok(text_result(e.to_string(), true)),
            };
            match check::check_dir_contained(&dir, Some(root)) {
                Ok(out) => {
                    let live = if out.report.passed { "PASS" } else { "FAIL" };
                    let mut m = BTreeMap::new();
                    m.insert("name".into(), Json::String(out.name));
                    m.insert("verdict".into(), Json::String(live.into()));
                    if let Some(sv) = out.saved_verdict {
                        m.insert("savedVerdict".into(), Json::String(sv));
                    }
                    m.insert("matchesSavedSpec".into(), Json::Bool(out.matches_saved_spec));
                    m.insert("checks".into(), out.report.to_json());
                    Ok(text_result(Json::Object(m).to_pretty_string(), !out.report.passed))
                }
                Err(e) => Ok(text_result(e, true)),
            }
        }
        other => Err((-32601, format!("Unknown tool: {}", other))),
    }
}

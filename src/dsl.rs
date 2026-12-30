//! Compact agent-native `.mf` DSL parser and strict validator.

use std::fmt;

use crate::material::{parse_hex_color, NormalConvention, SurfaceType};

pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
pub const MAX_RESOLUTION: usize = 4096;
pub const MAX_LAYERS: usize = 24;
pub const MAX_MASK_DEPTH: usize = 8;

/// Strict power-of-2 allowed resolutions only: 64, 128, 256, 512, 1024, 2048, 4096.
pub fn is_valid_size(s: usize) -> bool {
    matches!(s, 64 | 128 | 256 | 512 | 1024 | 2048 | 4096)
}

/// Entire language specification printed by `matforge spec` (compact, <= 1,400 tokens).
pub const SPEC_TEXT: &str = r##"# matforge DSL v1 (.mf)

Pure-Rust zero-dependency headless procedural PBR material engine.
Every generator is exact toroidal-periodic (0.0000 wrap seam).

## Header
material "<name>" {
  size: 64|128|256|512|1024|2048|4096  # power-of-2 integer (default 1024)
  tiling_cm: <float>                   # >0..100000 world size cm (default 200)
  surface: wet_rock|stone|fabric|wood|metal|clay|asphalt|ceramic|organic
  seed: <u64>                          # lossless deterministic u64 (default 42)
  normal: dx | gl                      # dx = UE5 -Y (default), gl = Godot/Three +Y
  normal_strength: <0.01..20.0>        # default 5.5
  ao_strength: <0.0..2.0>              # default 0.85
  allow_flat_roughness: true|false     # default false
}

## Layers (up to 24, evaluated top-to-bottom)
layer <id> = <generator> {
  mask: <mask_expr>                # default: all (combine with '*', depth <= 8)
  ramp("#RRGGBB", ...)             # 1..8 sRGB stops (dielectric safe: #1E..#F0)
  rough: <lo>..<hi> | <val>        # roughness range [0.0..1.0], lo <= hi
  metal: <lo>..<hi> | <val>        # metallic range [0.0..1.0], lo <= hi
  height_blend: <0.0..1.0>         # how strongly layer overrides base height
  height_scale: <0.0..2.0>         # height amplitude multiplier (default 1.0)
  height_offset: <-0.6..0.6>       # additive height offset
  wet: <0.0..1.0>                  # darkening + glossy wetness in crevices/lows
  blend: <0.0..1.0>                # layer color/rough/metal opacity (default 1.0)
  drive: height | mask | accent    # channel driving ramp & rough (default height)
  seed_offset: <u64>               # optional extra hash offset
}

## Generators (positional or named args)
- fbm(scale: 4, octaves: 4, warp: 0.2)         # scale 0..256, octaves 1..12
- ridged(scale: 4, octaves: 4, warp: 0.2)
- voronoi(cells: 6, jitter: 0.85, warp: 0.1)
- strata(scale: 3, warp: 0.6)
- bricks(cols: 4, rows: 8, mortar: 0.06, warp: 0.25)
- cobble(cells: 6, mortar: 0.07, warp: 0.35)
- wood(planks: 4, ring_scale: 7)
- weave(threads_x: 28, threads_y: 28, bamboo: false)
- metal_grain(scale: 4, mode: brushed|damascus|hammered)
- cracks(cells: 7, width: 0.065)               # alias: mud_cracks
- ceramic_glaze(cells: 9)

## Masks (multiply with '*', AST depth <= 8)
- all | self_mask | base_mask | accent
- height(lo, hi) | cavity(lo, hi) | slope(lo, hi) | ao(lo, hi)
- noise(scale, lo, hi) | invert(<expr>)

## CLI & Outputs
- matforge build <file.mf|--preset name> --out <dir> [--size N] [--seed N] [--normal|--normal-convention dx|gl] [--no-render] [--json]
- matforge check --dir <dir> [--json]
- matforge gallery --out <dir> [--size 64..4096] [--json]
- matforge presets [--json] | matforge mcp --root <dir>
Outputs: <name>_albedo.png (RGB8), <name>_normal.png (RGB8), <name>_orm.png (R=AO G=Rough B=Metal),
<name>_height.png (Gray16), preview-sphere.png, preview-tiled-2x2.png, preview-quad.png, material-spec.json.
Gates: PBR_SEAM_DISCONTINUITY (<=0.04), PBR_ALBEDO_RANGE (98% in [30..240]),
PBR_NORMAL_INVALID (100% unit & Z>0.5), PBR_ROUGHNESS_FLAT (stddev >= 0.015).
Exit: 0 PASS | 1 gate FAIL | 2 usage/parse/symlink error.
"##;

#[derive(Debug, Clone)]
pub struct DslError {
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub hint: String,
}

impl fmt::Display for DslError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.hint.is_empty() {
            write!(f, "line {}:{}: {}", self.line, self.col, self.message)
        } else {
            write!(
                f,
                "line {}:{}: {} (hint: {})",
                self.line, self.col, self.message, self.hint
            )
        }
    }
}

impl std::error::Error for DslError {}

#[derive(Debug, Clone)]
pub struct MaterialDef {
    pub name: String,
    pub size: usize,
    pub tiling_cm: f32,
    pub surface_type: SurfaceType,
    pub seed: u64,
    pub normal_convention: NormalConvention,
    pub normal_strength: f32,
    pub ao_strength: f32,
    pub allow_flat_roughness: bool,
    pub layers: Vec<LayerDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveChannel {
    Height,
    Mask,
    Accent,
}

#[derive(Debug, Clone)]
pub struct LayerDef {
    pub id: String,
    pub generator: Generator,
    pub mask: MaskExpr,
    pub ramp: Vec<[f32; 3]>,
    pub rough_min: f32,
    pub rough_max: f32,
    pub metal_min: f32,
    pub metal_max: f32,
    pub height_blend: f32,
    pub height_scale: f32,
    pub height_offset: f32,
    pub wet: f32,
    pub blend: f32,
    pub drive: DriveChannel,
    pub seed_offset: u64,
}

#[derive(Debug, Clone)]
pub enum Generator {
    Fbm { scale: f32, octaves: u32, warp: f32 },
    Ridged { scale: f32, octaves: u32, warp: f32 },
    Voronoi { cells: i32, jitter: f32, warp: f32 },
    Strata { scale: f32, warp: f32 },
    Bricks { cols: i32, rows: i32, mortar: f32, warp: f32 },
    Cobble { cells: i32, mortar: f32, warp: f32 },
    Wood { planks: i32, ring_scale: f32 },
    Weave { threads_x: i32, threads_y: i32, bamboo: bool },
    MetalGrain { scale: f32, mode: u8 },
    Cracks { cells: i32, width: f32 },
    CeramicGlaze { cells: i32 },
}

#[derive(Debug, Clone)]
pub enum MaskExpr {
    All,
    SelfMask,
    BaseMask,
    Accent,
    Height(f32, f32),
    Cavity(f32, f32),
    Slope(f32, f32),
    Ao(f32, f32),
    Noise { scale: f32, lo: f32, hi: f32 },
    Invert(Box<MaskExpr>),
    Mul(Box<MaskExpr>, Box<MaskExpr>),
}

/// Computes exact AST nesting depth of a `MaskExpr`:
/// leaf = 0, unary `invert(...)` and binary `*` = `1 + max(child depths)`.
/// Thus 8 nested `invert(...)` = depth 8 (allowed), 9 nested `invert(...)` = depth 9 (rejected),
/// 9 terms joined by `*` = depth 8 (allowed), 10+ terms = depth >= 9 (rejected).
pub fn mask_depth(expr: &MaskExpr) -> usize {
    match expr {
        MaskExpr::All
        | MaskExpr::SelfMask
        | MaskExpr::BaseMask
        | MaskExpr::Accent
        | MaskExpr::Height(_, _)
        | MaskExpr::Cavity(_, _)
        | MaskExpr::Slope(_, _)
        | MaskExpr::Ao(_, _)
        | MaskExpr::Noise { .. } => 0,
        MaskExpr::Invert(inner) => 1 + mask_depth(inner),
        MaskExpr::Mul(a, b) => 1 + mask_depth(a).max(mask_depth(b)),
    }
}

// --- Lexer ---
#[derive(Debug, Clone, PartialEq)]
enum TokKind {
    Ident(String),
    Str(String),
    /// Exact raw numeric lexeme preserved for lossless `u64` parsing & strict finite validation.
    Num(String),
    LBrace,
    RBrace,
    LParen,
    RParen,
    Colon,
    Comma,
    Eq,
    DotDot,
    Star,
    Eof,
}

#[derive(Debug, Clone)]
struct Tok {
    kind: TokKind,
    line: usize,
    col: usize,
}

fn lex(src: &str) -> Result<Vec<Tok>, DslError> {
    if src.len() > MAX_SCRIPT_BYTES {
        return Err(DslError {
            line: 1,
            col: 1,
            message: format!("script exceeds {} byte limit", MAX_SCRIPT_BYTES),
            hint: "split or simplify the .mf script".into(),
        });
    }
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut out = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            col += 1;
            continue;
        }
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if b == b'#' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let sl = line;
        let sc = col;
        match b {
            b'{' => {
                out.push(Tok { kind: TokKind::LBrace, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b'}' => {
                out.push(Tok { kind: TokKind::RBrace, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b'(' => {
                out.push(Tok { kind: TokKind::LParen, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b')' => {
                out.push(Tok { kind: TokKind::RParen, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b':' => {
                out.push(Tok { kind: TokKind::Colon, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b',' => {
                out.push(Tok { kind: TokKind::Comma, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b'=' => {
                out.push(Tok { kind: TokKind::Eq, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b'*' => {
                out.push(Tok { kind: TokKind::Star, line: sl, col: sc });
                i += 1;
                col += 1;
            }
            b'.' if i + 1 < bytes.len() && bytes[i + 1] == b'.' => {
                out.push(Tok { kind: TokKind::DotDot, line: sl, col: sc });
                i += 2;
                col += 2;
            }
            b'"' => {
                i += 1;
                col += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\n' {
                        return Err(DslError {
                            line: sl,
                            col: sc,
                            message: "unterminated string literal".into(),
                            hint: "close the string with '\"' on the same line".into(),
                        });
                    }
                    i += 1;
                    col += 1;
                }
                if i >= bytes.len() {
                    return Err(DslError {
                        line: sl,
                        col: sc,
                        message: "unterminated string literal".into(),
                        hint: "add closing '\"'".into(),
                    });
                }
                let s = std::str::from_utf8(&bytes[start..i]).map_err(|_| DslError {
                    line: sl,
                    col: sc,
                    message: "invalid UTF-8 in string".into(),
                    hint: "use valid UTF-8 text".into(),
                })?;
                i += 1;
                col += 1;
                out.push(Tok { kind: TokKind::Str(s.to_string()), line: sl, col: sc });
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                if b == b'-' {
                    i += 1;
                    col += 1;
                }
                // Check for `-inf` / `-NaN` explicitly for crisp error message
                if i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    let s_end = {
                        let mut k = i;
                        while k < bytes.len() && bytes[k].is_ascii_alphanumeric() {
                            k += 1;
                        }
                        k
                    };
                    let kw = std::str::from_utf8(&bytes[start..s_end]).unwrap_or("");
                    return Err(DslError {
                        line: sl,
                        col: sc,
                        message: format!("invalid numeric literal '{}'", kw),
                        hint: "use a finite decimal or integer".into(),
                    });
                }
                let mut saw_digit = false;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    saw_digit = true;
                    i += 1;
                    col += 1;
                }
                if !saw_digit {
                    return Err(DslError {
                        line: sl,
                        col: sc,
                        message: "expected digits after '-'".into(),
                        hint: "write a finite numeric literal such as -0.2 or 0.5".into(),
                    });
                }
                if i < bytes.len() && bytes[i] == b'.' {
                    let is_range = i + 1 < bytes.len() && bytes[i + 1] == b'.';
                    if !is_range {
                        i += 1;
                        col += 1;
                        let mut frac = false;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            frac = true;
                            i += 1;
                            col += 1;
                        }
                        if !frac {
                            return Err(DslError {
                                line: sl,
                                col: sc,
                                message: "expected digits after decimal point".into(),
                                hint: "write e.g. 1.0 instead of 1.".into(),
                            });
                        }
                    }
                }
                if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
                    i += 1;
                    col += 1;
                    if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                        i += 1;
                        col += 1;
                    }
                    let mut exp = false;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        exp = true;
                        i += 1;
                        col += 1;
                    }
                    if !exp {
                        return Err(DslError {
                            line: sl,
                            col: sc,
                            message: "invalid scientific exponent".into(),
                            hint: "write a finite decimal or integer".into(),
                        });
                    }
                }
                let s = std::str::from_utf8(&bytes[start..i]).unwrap().to_string();
                out.push(Tok { kind: TokKind::Num(s), line: sl, col: sc });
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
                {
                    i += 1;
                    col += 1;
                }
                let s = std::str::from_utf8(&bytes[start..i]).unwrap().to_string();
                out.push(Tok { kind: TokKind::Ident(s), line: sl, col: sc });
            }
            other => {
                return Err(DslError {
                    line: sl,
                    col: sc,
                    message: format!("unexpected character '{}'", other as char),
                    hint: "check syntax with `matforge spec`".into(),
                });
            }
        }
    }
    out.push(Tok { kind: TokKind::Eof, line, col });
    Ok(out)
}

// --- Parser ---
struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn skip_commas(&mut self) {
        while matches!(self.peek().kind, TokKind::Comma) {
            self.next();
        }
    }

    fn err_at(&self, line: usize, col: usize, msg: impl Into<String>, hint: impl Into<String>) -> DslError {
        DslError {
            line,
            col,
            message: msg.into(),
            hint: hint.into(),
        }
    }

    fn err(&self, msg: impl Into<String>, hint: impl Into<String>) -> DslError {
        let t = self.peek();
        self.err_at(t.line, t.col, msg, hint)
    }

    fn expect_ident(&mut self) -> Result<(String, usize, usize), DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Ident(s) => Ok((s, t.line, t.col)),
            _ => Err(self.err_at(
                t.line,
                t.col,
                format!("expected identifier, got {:?}", t.kind),
                "use lowercase identifier names like `base` or `scale`",
            )),
        }
    }

    fn expect_str(&mut self) -> Result<(String, usize, usize), DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Str(s) => Ok((s, t.line, t.col)),
            _ => Err(self.err_at(
                t.line,
                t.col,
                format!("expected quoted string, got {:?}", t.kind),
                "wrap names and hex colors in double quotes",
            )),
        }
    }

    fn expect_f64(&mut self) -> Result<(f64, usize, usize), DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Num(ref raw) => {
                let n = raw.parse::<f64>().map_err(|_| {
                    self.err_at(t.line, t.col, format!("invalid number '{}'", raw), "use finite decimal")
                })?;
                if !n.is_finite() {
                    return Err(self.err_at(
                        t.line,
                        t.col,
                        format!("non-finite number '{}' is forbidden", raw),
                        "use a finite decimal value",
                    ));
                }
                Ok((n, t.line, t.col))
            }
            TokKind::Ident(s) => Err(self.err_at(
                t.line,
                t.col,
                format!("expected finite number, got '{}'", s),
                "use a finite decimal or integer (NaN/inf are forbidden)",
            )),
            _ => Err(self.err_at(
                t.line,
                t.col,
                format!("expected number, got {:?}", t.kind),
                "provide a finite decimal or integer",
            )),
        }
    }

    fn expect_u64_exact(&mut self, field: &str) -> Result<(u64, usize, usize), DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Num(ref raw) => {
                if raw.starts_with('-') || raw.contains('.') || raw.contains('e') || raw.contains('E') {
                    return Err(self.err_at(
                        t.line,
                        t.col,
                        format!("{} must be a non-negative integer, got '{}'", field, raw),
                        "pass an exact integer without decimals or sign",
                    ));
                }
                let u = raw.parse::<u64>().map_err(|_| {
                    self.err_at(
                        t.line,
                        t.col,
                        format!("{} '{}' overflows u64", field, raw),
                        "pass a value in 0..=18446744073709551615",
                    )
                })?;
                Ok((u, t.line, t.col))
            }
            _ => Err(self.err_at(
                t.line,
                t.col,
                format!("{} expects an exact non-negative integer", field),
                "pass an integer like 42",
            )),
        }
    }

    fn expect_f32_range(&mut self, field: &str, min: f64, max: f64, inclusive_min: bool) -> Result<f32, DslError> {
        let (v, line, col) = self.expect_f64()?;
        let min_ok = if inclusive_min { v >= min } else { v > min };
        if !min_ok || v > max {
            let sym = if inclusive_min { "[" } else { "(" };
            return Err(self.err_at(
                line,
                col,
                format!("{} {} out of range {}{}, {}]", field, v, sym, min, max),
                format!("choose a finite value in {}{}, {}]", sym, min, max),
            ));
        }
        Ok(v as f32)
    }

    fn expect(&mut self, kind: &TokKind, hint: &str) -> Result<(), DslError> {
        let t = self.next();
        if &t.kind == kind {
            Ok(())
        } else {
            Err(self.err_at(
                t.line,
                t.col,
                format!("expected {:?}, got {:?}", kind, t.kind),
                hint,
            ))
        }
    }

    fn parse_material(&mut self) -> Result<MaterialDef, DslError> {
        let (kw, kl, kc) = self.expect_ident()?;
        if kw != "material" {
            return Err(self.err_at(
                kl,
                kc,
                format!("expected 'material' declaration, got '{}'", kw),
                "start script with: material \"my_mat\" { ... }",
            ));
        }
        let (name, nl, nc) = self.expect_str()?;
        if !is_safe_name(&name) {
            return Err(self.err_at(
                nl,
                nc,
                format!("invalid material name '{}'", name),
                "use letters, digits, underscores, or hyphens (no path separators)",
            ));
        }

        let mut def = MaterialDef {
            name,
            size: 1024,
            tiling_cm: 200.0,
            surface_type: SurfaceType::Stone,
            seed: 42,
            normal_convention: NormalConvention::Dx,
            normal_strength: 5.5,
            ao_strength: 0.85,
            allow_flat_roughness: false,
            layers: Vec::new(),
        };

        self.expect(&TokKind::LBrace, "add '{' after material name")?;
        loop {
            self.skip_commas();
            if matches!(self.peek().kind, TokKind::RBrace) {
                self.next();
                break;
            }
            if matches!(self.peek().kind, TokKind::Eof) {
                return Err(self.err("unclosed material block", "add closing '}'"));
            }
            let (key, kline, kcol) = self.expect_ident()?;
            self.expect(&TokKind::Colon, "separate key and value with ':'")?;
            match key.as_str() {
                "size" => {
                    let (s, sl, sc) = self.expect_u64_exact("size")?;
                    if !is_valid_size(s as usize) {
                        return Err(self.err_at(
                            sl,
                            sc,
                            format!("size {} must be a power of 2 in 64..=4096", s),
                            "use 64, 128, 256, 512, 1024, 2048, or 4096",
                        ));
                    }
                    def.size = s as usize;
                }
                "tiling_cm" => {
                    def.tiling_cm = self.expect_f32_range("tiling_cm", 0.0, 100_000.0, false)?;
                }
                "surface" => {
                    let (s, sl, sc) = self.expect_ident()?;
                    def.surface_type = SurfaceType::parse(&s).ok_or_else(|| {
                        self.err_at(
                            sl,
                            sc,
                            format!("unknown surface type '{}'", s),
                            "use wet_rock, stone, fabric, wood, metal, clay, asphalt, ceramic, or organic",
                        )
                    })?;
                }
                "seed" => {
                    let (sd, _, _) = self.expect_u64_exact("seed")?;
                    def.seed = sd;
                }
                "normal" => {
                    let (s, sl, sc) = self.expect_ident()?;
                    def.normal_convention = NormalConvention::parse(&s).ok_or_else(|| {
                        self.err_at(
                            sl,
                            sc,
                            format!("unknown normal convention '{}'", s),
                            "use 'dx' (DirectX -Y) or 'gl' (OpenGL +Y)",
                        )
                    })?;
                }
                "normal_strength" => {
                    def.normal_strength = self.expect_f32_range("normal_strength", 0.0, 20.0, false)?;
                }
                "ao_strength" => {
                    def.ao_strength = self.expect_f32_range("ao_strength", 0.0, 2.0, true)?;
                }
                "allow_flat_roughness" => {
                    let (s, sl, sc) = self.expect_ident()?;
                    def.allow_flat_roughness = match s.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(self.err_at(
                                sl,
                                sc,
                                format!("expected true/false, got '{}'", s),
                                "write allow_flat_roughness: true",
                            ))
                        }
                    };
                }
                other => {
                    return Err(self.err_at(
                        kline,
                        kcol,
                        format!("unknown material property '{}'", other),
                        "run `matforge spec` to see valid material properties",
                    ));
                }
            }
        }

        while !matches!(self.peek().kind, TokKind::Eof) {
            if def.layers.len() >= MAX_LAYERS {
                return Err(self.err(
                    format!("exceeded maximum of {} layers", MAX_LAYERS),
                    "combine layers or reduce layer count",
                ));
            }
            def.layers.push(self.parse_layer()?);
        }

        if def.layers.is_empty() {
            return Err(self.err(
                "material defines no layers",
                "add at least one `layer base = <generator> { ... }` block",
            ));
        }

        Ok(def)
    }

    fn parse_layer(&mut self) -> Result<LayerDef, DslError> {
        let (kw, kl, kc) = self.expect_ident()?;
        if kw != "layer" {
            return Err(self.err_at(
                kl,
                kc,
                format!("expected 'layer', got '{}'", kw),
                "define layers with: layer <id> = <generator>(...) { ... }",
            ));
        }
        let (id, _, _) = self.expect_ident()?;
        self.expect(&TokKind::Eq, "add '=' after layer name")?;
        let generator = self.parse_generator()?;

        let mut layer = LayerDef {
            id,
            generator,
            mask: MaskExpr::All,
            ramp: vec![
                parse_hex_color("#3a3f44").unwrap(),
                parse_hex_color("#686d72").unwrap(),
            ],
            rough_min: 0.45,
            rough_max: 0.78,
            metal_min: 0.0,
            metal_max: 0.0,
            height_blend: 1.0,
            height_scale: 1.0,
            height_offset: 0.0,
            wet: 0.0,
            blend: 1.0,
            drive: DriveChannel::Height,
            seed_offset: 0,
        };

        self.expect(&TokKind::LBrace, "add '{' after generator call")?;
        loop {
            self.skip_commas();
            if matches!(self.peek().kind, TokKind::RBrace) {
                self.next();
                break;
            }
            if matches!(self.peek().kind, TokKind::Eof) {
                return Err(self.err("unclosed layer block", "add closing '}'"));
            }
            let (key, kline, kcol) = self.expect_ident()?;
            if key == "ramp" && matches!(self.peek().kind, TokKind::LParen) {
                self.next();
                let mut stops = Vec::new();
                loop {
                    self.skip_commas();
                    if matches!(self.peek().kind, TokKind::RParen) {
                        self.next();
                        break;
                    }
                    let (hex, hl, hc) = self.expect_str()?;
                    let rgb = parse_hex_color(&hex).ok_or_else(|| {
                        self.err_at(
                            hl,
                            hc,
                            format!("invalid hex color '{}'", hex),
                            "use 6-digit hex like \"#3a4248\"",
                        )
                    })?;
                    stops.push(rgb);
                    if stops.len() > 8 {
                        return Err(self.err_at(
                            hl,
                            hc,
                            "ramp supports at most 8 stops",
                            "trim ramp to 2..8 hex colors",
                        ));
                    }
                }
                if stops.is_empty() {
                    return Err(self.err_at(
                        kline,
                        kcol,
                        "ramp() cannot be empty",
                        "pass at least one hex color like ramp(\"#404040\", \"#707070\")",
                    ));
                }
                layer.ramp = stops;
                continue;
            }
            self.expect(&TokKind::Colon, "separate layer property and value with ':'")?;
            match key.as_str() {
                "mask" => {
                    let ml = self.peek().line;
                    let mc = self.peek().col;
                    let expr = self.parse_mask(0)?;
                    let depth = mask_depth(&expr);
                    if depth > MAX_MASK_DEPTH {
                        return Err(self.err_at(
                            ml,
                            mc,
                            format!(
                                "mask expression depth {} exceeds maximum allowed depth {}",
                                depth, MAX_MASK_DEPTH
                            ),
                            "simplify mask expression (at most 8 nested levels)",
                        ));
                    }
                    layer.mask = expr;
                }
                "rough" => {
                    let (lo, hi, rl, rc) = self.parse_unit_range("rough")?;
                    if lo > hi {
                        return Err(self.err_at(
                            rl,
                            rc,
                            format!("rough range {}..{} has lo > hi", lo, hi),
                            "write rough: <min>..<max> with min <= max",
                        ));
                    }
                    layer.rough_min = lo;
                    layer.rough_max = hi;
                }
                "metal" => {
                    let (lo, hi, ml, mc) = self.parse_unit_range("metal")?;
                    if lo > hi {
                        return Err(self.err_at(
                            ml,
                            mc,
                            format!("metal range {}..{} has lo > hi", lo, hi),
                            "write metal: <min>..<max> with min <= max",
                        ));
                    }
                    layer.metal_min = lo;
                    layer.metal_max = hi;
                }
                "height_blend" => {
                    layer.height_blend = self.expect_f32_range("height_blend", 0.0, 1.0, true)?;
                }
                "height_scale" => {
                    layer.height_scale = self.expect_f32_range("height_scale", 0.0, 2.0, true)?;
                }
                "height_offset" => {
                    layer.height_offset = self.expect_f32_range("height_offset", -0.6, 0.6, true)?;
                }
                "wet" => {
                    layer.wet = self.expect_f32_range("wet", 0.0, 1.0, true)?;
                }
                "blend" => {
                    layer.blend = self.expect_f32_range("blend", 0.0, 1.0, true)?;
                }
                "seed_offset" => {
                    let (so, _, _) = self.expect_u64_exact("seed_offset")?;
                    layer.seed_offset = so;
                }
                "drive" => {
                    let (s, dl, dc) = self.expect_ident()?;
                    layer.drive = match s.as_str() {
                        "height" => DriveChannel::Height,
                        "mask" => DriveChannel::Mask,
                        "accent" => DriveChannel::Accent,
                        _ => {
                            return Err(self.err_at(
                                dl,
                                dc,
                                format!("unknown drive channel '{}'", s),
                                "use height, mask, or accent",
                            ))
                        }
                    };
                }
                other => {
                    return Err(self.err_at(
                        kline,
                        kcol,
                        format!("unknown layer property '{}'", other),
                        "run `matforge spec` for supported layer properties",
                    ));
                }
            }
        }
        Ok(layer)
    }

    fn parse_unit_range(&mut self, field: &str) -> Result<(f32, f32, usize, usize), DslError> {
        let rl = self.peek().line;
        let rc = self.peek().col;
        let a = self.expect_f32_range(field, 0.0, 1.0, true)?;
        if matches!(self.peek().kind, TokKind::DotDot) {
            self.next();
            let b = self.expect_f32_range(field, 0.0, 1.0, true)?;
            Ok((a, b, rl, rc))
        } else {
            Ok((a, a, rl, rc))
        }
    }

    fn parse_args(&mut self) -> Result<Vec<(Option<String>, ArgVal, usize, usize)>, DslError> {
        let mut args = Vec::new();
        if !matches!(self.peek().kind, TokKind::LParen) {
            return Ok(args);
        }
        self.next();
        loop {
            self.skip_commas();
            if matches!(self.peek().kind, TokKind::RParen) {
                self.next();
                break;
            }
            if args.len() > 12 {
                return Err(self.err("too many arguments", "check generator signature"));
            }
            if matches!(self.peek().kind, TokKind::Ident(_)) {
                let look_colon = self
                    .toks
                    .get(self.pos + 1)
                    .map(|t| t.kind == TokKind::Colon)
                    .unwrap_or(false);
                if look_colon {
                    let (name, _, _) = self.expect_ident()?;
                    self.next(); // ':'
                    let vl = self.peek().line;
                    let vc = self.peek().col;
                    let val = self.parse_arg_val()?;
                    args.push((Some(name), val, vl, vc));
                    continue;
                }
            }
            let al = self.peek().line;
            let ac = self.peek().col;
            let val = self.parse_arg_val()?;
            args.push((None, val, al, ac));
        }
        Ok(args)
    }

    fn parse_arg_val(&mut self) -> Result<ArgVal, DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Num(ref raw) => {
                let n = raw.parse::<f64>().map_err(|_| {
                    self.err_at(t.line, t.col, format!("invalid number '{}'", raw), "use finite decimal")
                })?;
                if !n.is_finite() {
                    return Err(self.err_at(
                        t.line,
                        t.col,
                        format!("non-finite number '{}' is forbidden", raw),
                        "use finite decimal",
                    ));
                }
                Ok(ArgVal::Num(n, raw.clone()))
            }
            TokKind::Ident(s) => Ok(ArgVal::Ident(s)),
            TokKind::Str(s) => Ok(ArgVal::Ident(s)),
            _ => Err(self.err_at(
                t.line,
                t.col,
                format!("expected argument value, got {:?}", t.kind),
                "pass a finite number, bool, or mode name",
            )),
        }
    }

    fn parse_generator(&mut self) -> Result<Generator, DslError> {
        let (name, gl, gc) = self.expect_ident()?;
        let args = self.parse_args()?;

        let find_arg = |idx: usize, key: &str| -> Option<&(Option<String>, ArgVal, usize, usize)> {
            if let Some(found) = args.iter().find(|(k, _, _, _)| k.as_deref() == Some(key)) {
                return Some(found);
            }
            args.get(idx).filter(|(k, _, _, _)| k.is_none())
        };

        let req_f32 = |idx: usize, key: &str, default: f64, min: f64, max: f64, inc_min: bool| -> Result<f32, DslError> {
            match find_arg(idx, key) {
                None => Ok(default as f32),
                Some((_, ArgVal::Num(n, _), al, ac)) => {
                    let ok_min = if inc_min { *n >= min } else { *n > min };
                    if !n.is_finite() || !ok_min || *n > max {
                        let sym = if inc_min { "[" } else { "(" };
                        return Err(self.err_at(
                            *al,
                            *ac,
                            format!("{} {} out of range {}{}, {}]", key, n, sym, min, max),
                            format!("pass a value in {}{}, {}]", sym, min, max),
                        ));
                    }
                    Ok(*n as f32)
                }
                Some((_, ArgVal::Ident(s), al, ac)) => Err(self.err_at(
                    *al,
                    *ac,
                    format!("{} expected number, got '{}'", key, s),
                    "pass a finite number",
                )),
            }
        };

        let req_int = |idx: usize, key: &str, default: i32, min: i32, max: i32| -> Result<i32, DslError> {
            match find_arg(idx, key) {
                None => Ok(default),
                Some((_, ArgVal::Num(n, raw), al, ac)) => {
                    if raw.contains('.') || raw.contains('e') || raw.contains('E') || !n.is_finite() {
                        return Err(self.err_at(
                            *al,
                            *ac,
                            format!("{} must be an integer, got '{}'", key, raw),
                            format!("pass an integer in {}..={}", min, max),
                        ));
                    }
                    let v = raw.parse::<i64>().map_err(|_| {
                        self.err_at(
                            *al,
                            *ac,
                            format!("{} '{}' out of range {}..={}", key, raw, min, max),
                            format!("pass an integer in {}..={}", min, max),
                        )
                    })?;
                    if v < min as i64 || v > max as i64 {
                        return Err(self.err_at(
                            *al,
                            *ac,
                            format!("{} {} out of range {}..={}", key, v, min, max),
                            format!("pass an integer in {}..={}", min, max),
                        ));
                    }
                    Ok(v as i32)
                }
                Some((_, ArgVal::Ident(s), al, ac)) => Err(self.err_at(
                    *al,
                    *ac,
                    format!("{} expected integer, got '{}'", key, s),
                    format!("pass an integer in {}..={}", min, max),
                )),
            }
        };

        let get_ident = |idx: usize, key: &str, default: &str| -> Result<(String, usize, usize), DslError> {
            match find_arg(idx, key) {
                None => Ok((default.to_string(), gl, gc)),
                Some((_, ArgVal::Ident(s), al, ac)) => Ok((s.clone(), *al, *ac)),
                Some((_, ArgVal::Num(_, raw), al, ac)) => Err(self.err_at(
                    *al,
                    *ac,
                    format!("{} expected identifier, got '{}'", key, raw),
                    "pass a named mode or boolean",
                )),
            }
        };

        // Check for duplicate or unknown named args (report value token line:col!)
        let check_keys = |allowed: &[&str]| -> Result<(), DslError> {
            let mut seen: Vec<&str> = Vec::new();
            for (k, _, al, ac) in &args {
                if let Some(name_k) = k {
                    if !allowed.contains(&name_k.as_str()) {
                        return Err(self.err_at(
                            *al,
                            *ac,
                            format!("unknown argument '{}' for generator '{}'", name_k, name),
                            format!("allowed args: {}", allowed.join(", ")),
                        ));
                    }
                    if seen.contains(&name_k.as_str()) {
                        return Err(self.err_at(
                            *al,
                            *ac,
                            format!("duplicate argument '{}' for generator '{}'", name_k, name),
                            "specify each named argument at most once",
                        ));
                    }
                    seen.push(name_k.as_str());
                }
            }
            Ok(())
        };

        match name.as_str() {
            "fbm" => {
                check_keys(&["scale", "octaves", "warp"])?;
                Ok(Generator::Fbm {
                    scale: req_f32(0, "scale", 4.0, 0.0, 256.0, false)?,
                    octaves: req_int(1, "octaves", 4, 1, 12)? as u32,
                    warp: req_f32(2, "warp", 0.15, 0.0, 4.0, true)?,
                })
            }
            "ridged" => {
                check_keys(&["scale", "octaves", "warp"])?;
                Ok(Generator::Ridged {
                    scale: req_f32(0, "scale", 4.0, 0.0, 256.0, false)?,
                    octaves: req_int(1, "octaves", 4, 1, 12)? as u32,
                    warp: req_f32(2, "warp", 0.15, 0.0, 4.0, true)?,
                })
            }
            "voronoi" => {
                check_keys(&["cells", "jitter", "warp"])?;
                Ok(Generator::Voronoi {
                    cells: req_int(0, "cells", 6, 1, 256)?,
                    jitter: req_f32(1, "jitter", 0.85, 0.0, 1.0, true)?,
                    warp: req_f32(2, "warp", 0.1, 0.0, 4.0, true)?,
                })
            }
            "strata" => {
                check_keys(&["scale", "warp"])?;
                Ok(Generator::Strata {
                    scale: req_f32(0, "scale", 3.0, 0.0, 256.0, false)?,
                    warp: req_f32(1, "warp", 0.6, 0.0, 4.0, true)?,
                })
            }
            "bricks" => {
                check_keys(&["cols", "rows", "mortar", "warp"])?;
                Ok(Generator::Bricks {
                    cols: req_int(0, "cols", 4, 1, 256)?,
                    rows: req_int(1, "rows", 8, 1, 256)?,
                    mortar: req_f32(2, "mortar", 0.06, 0.0, 0.45, false)?,
                    warp: req_f32(3, "warp", 0.2, 0.0, 4.0, true)?,
                })
            }
            "cobble" => {
                check_keys(&["cells", "mortar", "warp"])?;
                Ok(Generator::Cobble {
                    cells: req_int(0, "cells", 6, 2, 256)?,
                    mortar: req_f32(1, "mortar", 0.07, 0.0, 0.45, false)?,
                    warp: req_f32(2, "warp", 0.35, 0.0, 4.0, true)?,
                })
            }
            "wood" => {
                check_keys(&["planks", "ring_scale"])?;
                Ok(Generator::Wood {
                    planks: req_int(0, "planks", 4, 1, 256)?,
                    ring_scale: req_f32(1, "ring_scale", 7.0, 0.0, 256.0, false)?,
                })
            }
            "weave" => {
                check_keys(&["threads_x", "threads_y", "bamboo"])?;
                let (bamboo_s, bl, bc) = get_ident(2, "bamboo", "false")?;
                let bamboo = match bamboo_s.as_str() {
                    "true" | "bamboo" => true,
                    "false" | "linen" => false,
                    _ => {
                        return Err(self.err_at(
                            bl,
                            bc,
                            format!("invalid bamboo flag '{}'", bamboo_s),
                            "use true or false",
                        ))
                    }
                };
                Ok(Generator::Weave {
                    threads_x: req_int(0, "threads_x", 28, 2, 256)?,
                    threads_y: req_int(1, "threads_y", 28, 2, 256)?,
                    bamboo,
                })
            }
            "metal_grain" => {
                check_keys(&["scale", "mode"])?;
                let (mode_s, ml, mc) = get_ident(1, "mode", "brushed")?;
                let mode = match mode_s.to_ascii_lowercase().as_str() {
                    "brushed" => 0,
                    "damascus" => 1,
                    "hammered" => 2,
                    _ => {
                        return Err(self.err_at(
                            ml,
                            mc,
                            format!("unknown metal_grain mode '{}'", mode_s),
                            "use brushed, damascus, or hammered",
                        ))
                    }
                };
                Ok(Generator::MetalGrain {
                    scale: req_f32(0, "scale", 4.0, 0.0, 256.0, false)?,
                    mode,
                })
            }
            "cracks" | "mud_cracks" => {
                check_keys(&["cells", "width"])?;
                Ok(Generator::Cracks {
                    cells: req_int(0, "cells", 7, 2, 256)?,
                    width: req_f32(1, "width", 0.065, 0.0, 0.45, false)?,
                })
            }
            "ceramic_glaze" => {
                check_keys(&["cells"])?;
                Ok(Generator::CeramicGlaze {
                    cells: req_int(0, "cells", 9, 3, 256)?,
                })
            }
            other => Err(self.err_at(
                gl,
                gc,
                format!("unknown generator '{}'", other),
                "use fbm, ridged, voronoi, strata, bricks, cobble, wood, weave, metal_grain, cracks, or ceramic_glaze",
            )),
        }
    }

    fn parse_mask(&mut self, depth: usize) -> Result<MaskExpr, DslError> {
        if depth > MAX_MASK_DEPTH + 16 {
            return Err(self.err(
                format!("mask nesting depth exceeded maximum {}", MAX_MASK_DEPTH),
                "simplify mask expression (max depth 8)",
            ));
        }
        let mut lhs = self.parse_mask_atom(depth)?;
        let mut chain_count = 0usize;
        while matches!(self.peek().kind, TokKind::Star) {
            let st = self.next();
            chain_count += 1;
            if chain_count > 64 {
                return Err(self.err_at(
                    st.line,
                    st.col,
                    "too many chained '*' mask terms (max depth 8)",
                    "simplify mask expression",
                ));
            }
            let rhs = self.parse_mask_atom(depth + 1)?;
            lhs = MaskExpr::Mul(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mask_atom(&mut self, depth: usize) -> Result<MaskExpr, DslError> {
        let (name, ml, mc) = self.expect_ident()?;
        match name.as_str() {
            "all" => Ok(MaskExpr::All),
            "self_mask" => Ok(MaskExpr::SelfMask),
            "base_mask" => Ok(MaskExpr::BaseMask),
            "accent" => Ok(MaskExpr::Accent),
            "invert" => {
                self.expect(&TokKind::LParen, "write invert(<mask_expr>)")?;
                let inner = self.parse_mask(depth + 1)?;
                self.expect(&TokKind::RParen, "close invert() with ')'")?;
                Ok(MaskExpr::Invert(Box::new(inner)))
            }
            "height" | "cavity" | "slope" | "ao" => {
                self.expect(&TokKind::LParen, "write mask(lo, hi)")?;
                let lo = self.expect_f32_range(&name, 0.0, 1.0, true)?;
                self.skip_commas();
                let hi = self.expect_f32_range(&name, 0.0, 1.0, true)?;
                if lo > hi {
                    return Err(self.err_at(
                        ml,
                        mc,
                        format!("{}({}, {}) has lo > hi", name, lo, hi),
                        "ensure lo <= hi",
                    ));
                }
                self.expect(&TokKind::RParen, "close mask arguments with ')'")?;
                Ok(match name.as_str() {
                    "height" => MaskExpr::Height(lo, hi),
                    "cavity" => MaskExpr::Cavity(lo, hi),
                    "slope" => MaskExpr::Slope(lo, hi),
                    _ => MaskExpr::Ao(lo, hi),
                })
            }
            "noise" => {
                self.expect(&TokKind::LParen, "write noise(scale, lo, hi)")?;
                let scale = self.expect_f32_range("noise.scale", 0.0, 256.0, false)?;
                self.skip_commas();
                let lo = self.expect_f32_range("noise.lo", 0.0, 1.0, true)?;
                self.skip_commas();
                let hi = self.expect_f32_range("noise.hi", 0.0, 1.0, true)?;
                if lo > hi {
                    return Err(self.err_at(
                        ml,
                        mc,
                        format!("noise({}, {}, {}) has lo > hi", scale, lo, hi),
                        "ensure lo <= hi",
                    ));
                }
                self.expect(&TokKind::RParen, "close noise() with ')'")?;
                Ok(MaskExpr::Noise { scale, lo, hi })
            }
            other => Err(self.err_at(
                ml,
                mc,
                format!("unknown mask '{}'", other),
                "use all, self_mask, base_mask, accent, height(a,b), cavity(a,b), slope(a,b), ao(a,b), noise(s,a,b), or invert(m)",
            )),
        }
    }
}

enum ArgVal {
    Num(f64, String),
    Ident(String),
}

pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn parse_script(src: &str) -> Result<MaterialDef, DslError> {
    let toks = lex(src)?;
    let mut parser = Parser { toks, pos: 0 };
    parser.parse_material()
}

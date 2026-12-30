//! Compact agent-native `.mf` DSL parser and validator.

use std::fmt;

use crate::material::{parse_hex_color, NormalConvention, SurfaceType};

pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
pub const MAX_RESOLUTION: usize = 4096;
pub const MAX_LAYERS: usize = 24;
pub const MAX_MASK_DEPTH: usize = 8;

/// Entire language specification printed by `matforge spec` (compact, <= 1,400 tokens).
pub const SPEC_TEXT: &str = r##"# matforge DSL v1 (.mf)

Pure-Rust zero-dependency headless procedural PBR material engine.
Every generator is exact toroidal-periodic (0.0000 wrap seam).

## Header
material "<name>" {
  size: 512 | 1024 | 2048 | 4096   # default 1024 (max 4096)
  tiling_cm: <float>               # world size per tile in cm (default 200)
  surface: wet_rock|stone|fabric|wood|metal|clay|asphalt|ceramic|organic
  seed: <u64>                      # deterministic seed (default 42)
  normal: dx | gl                  # dx = UE5 -Y (default), gl = Godot/Three +Y
  normal_strength: <0.2..16.0>     # default 5.5
  ao_strength: <0.0..1.5>          # default 0.85
  allow_flat_roughness: true|false # default false
}

## Layers (up to 24, evaluated top-to-bottom)
layer <id> = <generator> {
  mask: <mask_expr>                # default: all (combine with '*')
  ramp("#RRGGBB", ...)             # 1..8 sRGB stops (dielectric safe: #1E..#F0)
  rough: <lo>..<hi> | <val>        # roughness range [0.02..1.0]
  metal: <lo>..<hi> | <val>        # metallic range [0.0..1.0]
  height_blend: <0.0..1.0>         # how strongly layer overrides base height
  height_scale: <0.0..1.5>         # height amplitude multiplier (default 1.0)
  height_offset: <-0.5..0.5>       # additive height offset
  wet: <0.0..1.0>                  # darkening + glossy wetness in crevices/lows
  blend: <0.0..1.0>                # layer color/rough/metal opacity (default 1.0)
  drive: height | mask | accent    # channel driving ramp & rough (default height)
  seed_offset: <u64>               # optional extra hash offset
}

## Generators (positional or named args)
- fbm(scale: 4, octaves: 4, warp: 0.2)
- ridged(scale: 4, octaves: 4, warp: 0.2)
- voronoi(cells: 6, jitter: 0.85, warp: 0.1)
- strata(scale: 3, warp: 0.6)
- bricks(cols: 4, rows: 8, mortar: 0.06, warp: 0.25)
- cobble(cells: 6, mortar: 0.07, warp: 0.35)
- wood(planks: 4, ring_scale: 7)
- weave(threads_x: 28, threads_y: 28, bamboo: false)
- metal_grain(scale: 4, mode: brushed|damascus|hammered)
- cracks(cells: 7, width: 0.065)            # alias: mud_cracks
- ceramic_glaze(cells: 9)

## Masks (multiply with '*', max depth 8)
- all | self_mask | base_mask | accent
- height(lo, hi) | cavity(lo, hi) | slope(lo, hi) | ao(lo, hi)
- noise(scale, lo, hi) | invert(<expr>)

## Example
material "mossy_rock" {
  size: 1024, tiling_cm: 200, surface: wet_rock, seed: 42, normal: dx
}
layer base = strata(scale: 3.0, warp: 0.65) {
  ramp("#2c3338", "#485157", "#6b7375")
  rough: 0.42..0.78
  wet: 0.35
}
layer moss = fbm(scale: 6.0, octaves: 4) {
  mask: cavity(0.22, 0.78) * noise(4.0, 0.32, 0.72)
  ramp("#2d4026", "#465e33", "#607741")
  rough: 0.75..0.94
  height_blend: 0.25
  height_offset: 0.05
}

## CLI & Outputs
- matforge build <file.mf|--preset name> --out <dir> [--size N] [--seed N] [--normal dx|gl] [--no-render] [--json]
- matforge check --dir <dir> [--json]
- matforge gallery --out <dir> [--size 256|512] [--json]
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

// --- Lexer ---
#[derive(Debug, Clone, PartialEq)]
enum TokKind {
    Ident(String),
    Str(String),
    Num(f64),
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
                        hint: "write a numeric literal such as -0.2 or 0.5".into(),
                    });
                }
                if i < bytes.len() && bytes[i] == b'.' {
                    let is_range = i + 1 < bytes.len() && bytes[i + 1] == b'.';
                    if !is_range {
                        i += 1;
                        col += 1;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                            col += 1;
                        }
                    }
                }
                let s = std::str::from_utf8(&bytes[start..i]).unwrap();
                let num = s.parse::<f64>().map_err(|_| DslError {
                    line: sl,
                    col: sc,
                    message: format!("invalid number '{}'", s),
                    hint: "use standard decimal notation".into(),
                })?;
                out.push(Tok { kind: TokKind::Num(num), line: sl, col: sc });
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

    fn err(&self, msg: impl Into<String>, hint: impl Into<String>) -> DslError {
        let t = self.peek();
        DslError {
            line: t.line,
            col: t.col,
            message: msg.into(),
            hint: hint.into(),
        }
    }

    fn expect_ident(&mut self) -> Result<String, DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Ident(s) => Ok(s),
            _ => Err(DslError {
                line: t.line,
                col: t.col,
                message: format!("expected identifier, got {:?}", t.kind),
                hint: "use lowercase identifier names like `base` or `scale`".into(),
            }),
        }
    }

    fn expect_str(&mut self) -> Result<String, DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Str(s) => Ok(s),
            _ => Err(DslError {
                line: t.line,
                col: t.col,
                message: format!("expected quoted string, got {:?}", t.kind),
                hint: "wrap names and hex colors in double quotes".into(),
            }),
        }
    }

    fn expect_num(&mut self) -> Result<f64, DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Num(n) if n.is_finite() => Ok(n),
            _ => Err(DslError {
                line: t.line,
                col: t.col,
                message: format!("expected number, got {:?}", t.kind),
                hint: "provide a finite decimal or integer".into(),
            }),
        }
    }

    fn expect(&mut self, kind: &TokKind, hint: &str) -> Result<(), DslError> {
        let t = self.next();
        if &t.kind == kind {
            Ok(())
        } else {
            Err(DslError {
                line: t.line,
                col: t.col,
                message: format!("expected {:?}, got {:?}", kind, t.kind),
                hint: hint.into(),
            })
        }
    }

    fn parse_material(&mut self) -> Result<MaterialDef, DslError> {
        let kw = self.expect_ident()?;
        if kw != "material" {
            return Err(self.err(
                format!("expected 'material' declaration, got '{}'", kw),
                "start script with: material \"my_mat\" { ... }",
            ));
        }
        let name = self.expect_str()?;
        if !is_safe_name(&name) {
            return Err(self.err(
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
            let key = self.expect_ident()?;
            self.expect(&TokKind::Colon, "separate key and value with ':'")?;
            match key.as_str() {
                "size" => {
                    let s = self.expect_num()? as usize;
                    if s < 64 || s > MAX_RESOLUTION {
                        return Err(self.err(
                            format!("size {} out of bounds", s),
                            "choose 512, 1024, 2048, or 4096",
                        ));
                    }
                    def.size = s;
                }
                "tiling_cm" => {
                    let v = self.expect_num()? as f32;
                    def.tiling_cm = v.clamp(1.0, 100_000.0);
                }
                "surface" => {
                    let s = self.expect_ident()?;
                    def.surface_type = SurfaceType::parse(&s).ok_or_else(|| {
                        self.err(
                            format!("unknown surface type '{}'", s),
                            "use wet_rock, stone, fabric, wood, metal, clay, asphalt, ceramic, or organic",
                        )
                    })?;
                }
                "seed" => {
                    let n = self.expect_num()?;
                    if n < 0.0 {
                        return Err(self.err("seed must be non-negative", "use 0..u64::MAX"));
                    }
                    def.seed = n as u64;
                }
                "normal" => {
                    let s = self.expect_ident()?;
                    def.normal_convention = NormalConvention::parse(&s).ok_or_else(|| {
                        self.err(
                            format!("unknown normal convention '{}'", s),
                            "use 'dx' (DirectX -Y) or 'gl' (OpenGL +Y)",
                        )
                    })?;
                }
                "normal_strength" => {
                    def.normal_strength = (self.expect_num()? as f32).clamp(0.1, 20.0);
                }
                "ao_strength" => {
                    def.ao_strength = (self.expect_num()? as f32).clamp(0.0, 2.0);
                }
                "allow_flat_roughness" => {
                    let s = self.expect_ident()?;
                    def.allow_flat_roughness = match s.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(self.err(
                                format!("expected true/false, got '{}'", s),
                                "write allow_flat_roughness: true",
                            ))
                        }
                    };
                }
                other => {
                    return Err(self.err(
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
        let kw = self.expect_ident()?;
        if kw != "layer" {
            return Err(self.err(
                format!("expected 'layer', got '{}'", kw),
                "define layers with: layer <id> = <generator>(...) { ... }",
            ));
        }
        let id = self.expect_ident()?;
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
            let key = self.expect_ident()?;
            if key == "ramp" && matches!(self.peek().kind, TokKind::LParen) {
                self.next();
                let mut stops = Vec::new();
                loop {
                    self.skip_commas();
                    if matches!(self.peek().kind, TokKind::RParen) {
                        self.next();
                        break;
                    }
                    let hex = self.expect_str()?;
                    let rgb = parse_hex_color(&hex).ok_or_else(|| {
                        self.err(
                            format!("invalid hex color '{}'", hex),
                            "use 6-digit hex like \"#3a4248\"",
                        )
                    })?;
                    stops.push(rgb);
                    if stops.len() > 8 {
                        return Err(self.err(
                            "ramp supports at most 8 stops",
                            "trim ramp to 2..8 hex colors",
                        ));
                    }
                }
                if stops.is_empty() {
                    return Err(self.err(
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
                    layer.mask = self.parse_mask(0)?;
                }
                "rough" => {
                    let (lo, hi) = self.parse_range()?;
                    layer.rough_min = lo.clamp(0.02, 1.0);
                    layer.rough_max = hi.clamp(0.02, 1.0);
                }
                "metal" => {
                    let (lo, hi) = self.parse_range()?;
                    layer.metal_min = lo.clamp(0.0, 1.0);
                    layer.metal_max = hi.clamp(0.0, 1.0);
                }
                "height_blend" => {
                    layer.height_blend = (self.expect_num()? as f32).clamp(0.0, 1.0);
                }
                "height_scale" => {
                    layer.height_scale = (self.expect_num()? as f32).clamp(0.0, 2.0);
                }
                "height_offset" => {
                    layer.height_offset = (self.expect_num()? as f32).clamp(-0.6, 0.6);
                }
                "wet" => {
                    layer.wet = (self.expect_num()? as f32).clamp(0.0, 1.0);
                }
                "blend" => {
                    layer.blend = (self.expect_num()? as f32).clamp(0.0, 1.0);
                }
                "seed_offset" => {
                    layer.seed_offset = self.expect_num()?.max(0.0) as u64;
                }
                "drive" => {
                    let s = self.expect_ident()?;
                    layer.drive = match s.as_str() {
                        "height" => DriveChannel::Height,
                        "mask" => DriveChannel::Mask,
                        "accent" => DriveChannel::Accent,
                        _ => {
                            return Err(self.err(
                                format!("unknown drive channel '{}'", s),
                                "use height, mask, or accent",
                            ))
                        }
                    };
                }
                other => {
                    return Err(self.err(
                        format!("unknown layer property '{}'", other),
                        "run `matforge spec` for supported layer properties",
                    ));
                }
            }
        }
        Ok(layer)
    }

    fn parse_range(&mut self) -> Result<(f32, f32), DslError> {
        let a = self.expect_num()? as f32;
        if matches!(self.peek().kind, TokKind::DotDot) {
            self.next();
            let b = self.expect_num()? as f32;
            Ok((a, b))
        } else {
            Ok((a, a))
        }
    }

    fn parse_args(&mut self) -> Result<Vec<(Option<String>, ArgVal)>, DslError> {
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
            // Named arg `ident: val` or bare ident / number / string
            if matches!(self.peek().kind, TokKind::Ident(_)) {
                let look_colon = self
                    .toks
                    .get(self.pos + 1)
                    .map(|t| t.kind == TokKind::Colon)
                    .unwrap_or(false);
                if look_colon {
                    let name = self.expect_ident()?;
                    self.next(); // ':'
                    let val = self.parse_arg_val()?;
                    args.push((Some(name), val));
                    continue;
                }
            }
            let val = self.parse_arg_val()?;
            args.push((None, val));
        }
        Ok(args)
    }

    fn parse_arg_val(&mut self) -> Result<ArgVal, DslError> {
        let t = self.next();
        match t.kind {
            TokKind::Num(n) if n.is_finite() => Ok(ArgVal::Num(n)),
            TokKind::Ident(s) => Ok(ArgVal::Ident(s)),
            TokKind::Str(s) => Ok(ArgVal::Ident(s)),
            _ => Err(DslError {
                line: t.line,
                col: t.col,
                message: format!("expected argument value, got {:?}", t.kind),
                hint: "pass a number, bool, or mode name".into(),
            }),
        }
    }

    fn parse_generator(&mut self) -> Result<Generator, DslError> {
        let name = self.expect_ident()?;
        let args = self.parse_args()?;

        let get_num = |idx: usize, key: &str, default: f32| -> f32 {
            for (k, v) in &args {
                if k.as_deref() == Some(key) {
                    if let ArgVal::Num(n) = v {
                        return *n as f32;
                    }
                }
            }
            if let Some((None, ArgVal::Num(n))) = args.get(idx) {
                return *n as f32;
            }
            default
        };
        let get_ident = |idx: usize, key: &str, default: &str| -> String {
            for (k, v) in &args {
                if k.as_deref() == Some(key) {
                    if let ArgVal::Ident(s) = v {
                        return s.clone();
                    }
                }
            }
            if let Some((None, ArgVal::Ident(s))) = args.get(idx) {
                return s.clone();
            }
            default.to_string()
        };

        match name.as_str() {
            "fbm" => Ok(Generator::Fbm {
                scale: get_num(0, "scale", 4.0).clamp(1.0, 64.0),
                octaves: (get_num(1, "octaves", 4.0).round() as u32).clamp(1, 8),
                warp: get_num(2, "warp", 0.15).clamp(0.0, 2.0),
            }),
            "ridged" => Ok(Generator::Ridged {
                scale: get_num(0, "scale", 4.0).clamp(1.0, 64.0),
                octaves: (get_num(1, "octaves", 4.0).round() as u32).clamp(1, 8),
                warp: get_num(2, "warp", 0.15).clamp(0.0, 2.0),
            }),
            "voronoi" => Ok(Generator::Voronoi {
                cells: (get_num(0, "cells", 6.0).round() as i32).clamp(1, 48),
                jitter: get_num(1, "jitter", 0.85).clamp(0.0, 1.0),
                warp: get_num(2, "warp", 0.1).clamp(0.0, 1.5),
            }),
            "strata" => Ok(Generator::Strata {
                scale: get_num(0, "scale", 3.0).clamp(1.0, 24.0),
                warp: get_num(1, "warp", 0.6).clamp(0.0, 2.0),
            }),
            "bricks" => Ok(Generator::Bricks {
                cols: (get_num(0, "cols", 4.0).round() as i32).clamp(1, 32),
                rows: (get_num(1, "rows", 8.0).round() as i32).clamp(1, 32),
                mortar: get_num(2, "mortar", 0.06).clamp(0.01, 0.25),
                warp: get_num(3, "warp", 0.2).clamp(0.0, 1.5),
            }),
            "cobble" => Ok(Generator::Cobble {
                cells: (get_num(0, "cells", 6.0).round() as i32).clamp(2, 32),
                mortar: get_num(1, "mortar", 0.07).clamp(0.02, 0.25),
                warp: get_num(2, "warp", 0.35).clamp(0.0, 1.5),
            }),
            "wood" => Ok(Generator::Wood {
                planks: (get_num(0, "planks", 4.0).round() as i32).clamp(1, 24),
                ring_scale: get_num(1, "ring_scale", 7.0).clamp(2.0, 32.0),
            }),
            "weave" => {
                let bamboo_s = get_ident(2, "bamboo", "false");
                Ok(Generator::Weave {
                    threads_x: (get_num(0, "threads_x", 28.0).round() as i32).clamp(2, 96),
                    threads_y: (get_num(1, "threads_y", 28.0).round() as i32).clamp(2, 96),
                    bamboo: bamboo_s == "true" || bamboo_s == "bamboo",
                })
            }
            "metal_grain" => {
                let mode_s = get_ident(1, "mode", "brushed");
                let mode = match mode_s.to_ascii_lowercase().as_str() {
                    "brushed" => 0,
                    "damascus" => 1,
                    "hammered" => 2,
                    _ => {
                        return Err(self.err(
                            format!("unknown metal_grain mode '{}'", mode_s),
                            "use brushed, damascus, or hammered",
                        ))
                    }
                };
                Ok(Generator::MetalGrain {
                    scale: get_num(0, "scale", 4.0).clamp(1.0, 24.0),
                    mode,
                })
            }
            "cracks" | "mud_cracks" => Ok(Generator::Cracks {
                cells: (get_num(0, "cells", 7.0).round() as i32).clamp(2, 32),
                width: get_num(1, "width", 0.065).clamp(0.015, 0.22),
            }),
            "ceramic_glaze" => Ok(Generator::CeramicGlaze {
                cells: (get_num(0, "cells", 9.0).round() as i32).clamp(3, 32),
            }),
            other => Err(self.err(
                format!("unknown generator '{}'", other),
                "use fbm, ridged, voronoi, strata, bricks, cobble, wood, weave, metal_grain, cracks, or ceramic_glaze",
            )),
        }
    }

    fn parse_mask(&mut self, depth: usize) -> Result<MaskExpr, DslError> {
        if depth > MAX_MASK_DEPTH {
            return Err(self.err(
                "mask nesting depth exceeded",
                "simplify mask expression (max depth 8)",
            ));
        }
        let mut lhs = self.parse_mask_atom(depth)?;
        while matches!(self.peek().kind, TokKind::Star) {
            self.next();
            let rhs = self.parse_mask_atom(depth + 1)?;
            lhs = MaskExpr::Mul(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mask_atom(&mut self, depth: usize) -> Result<MaskExpr, DslError> {
        let name = self.expect_ident()?;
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
                let lo = self.expect_num()? as f32;
                self.skip_commas();
                let hi = self.expect_num()? as f32;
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
                let scale = (self.expect_num()? as f32).clamp(1.0, 64.0);
                self.skip_commas();
                let lo = self.expect_num()? as f32;
                self.skip_commas();
                let hi = self.expect_num()? as f32;
                self.expect(&TokKind::RParen, "close noise() with ')'")?;
                Ok(MaskExpr::Noise { scale, lo, hi })
            }
            other => Err(self.err(
                format!("unknown mask '{}'", other),
                "use all, self_mask, base_mask, accent, height(a,b), cavity(a,b), slope(a,b), ao(a,b), noise(s,a,b), or invert(m)",
            )),
        }
    }
}

enum ArgVal {
    Num(f64),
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

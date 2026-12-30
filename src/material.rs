#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormalConvention {
    Dx,
    Gl,
}

impl NormalConvention {
    pub fn as_str(self) -> &'static str {
        match self {
            NormalConvention::Dx => "dx",
            NormalConvention::Gl => "gl",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "dx" | "directx" => Some(NormalConvention::Dx),
            "gl" | "opengl" => Some(NormalConvention::Gl),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceType {
    WetRock,
    Stone,
    Fabric,
    Wood,
    Metal,
    Clay,
    Asphalt,
    Ceramic,
    Organic,
}

impl SurfaceType {
    pub fn as_str(self) -> &'static str {
        match self {
            SurfaceType::WetRock => "wet_rock",
            SurfaceType::Stone => "stone",
            SurfaceType::Fabric => "fabric",
            SurfaceType::Wood => "wood",
            SurfaceType::Metal => "metal",
            SurfaceType::Clay => "clay",
            SurfaceType::Asphalt => "asphalt",
            SurfaceType::Ceramic => "ceramic",
            SurfaceType::Organic => "organic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "wet_rock" | "rock" => Some(SurfaceType::WetRock),
            "stone" | "masonry" | "concrete" => Some(SurfaceType::Stone),
            "fabric" | "textile" | "cloth" | "linen" => Some(SurfaceType::Fabric),
            "wood" | "timber" | "bamboo" => Some(SurfaceType::Wood),
            "metal" | "bronze" | "steel" | "titanium" => Some(SurfaceType::Metal),
            "clay" | "terracotta" | "mud" | "soil" => Some(SurfaceType::Clay),
            "asphalt" | "road" => Some(SurfaceType::Asphalt),
            "ceramic" | "glaze" | "porcelain" => Some(SurfaceType::Ceramic),
            "organic" | "moss" | "foliage" => Some(SurfaceType::Organic),
            _ => None,
        }
    }
}

/// Holds full-resolution procedural PBR maps generated from a material definition.
/// All buffers have length `size * size` (or `* 3` for RGB).
#[derive(Debug, Clone)]
pub struct MaterialMaps {
    pub name: String,
    pub size: usize,
    pub seed: u64,
    pub tiling_cm: f32,
    pub surface_type: SurfaceType,
    pub normal_convention: NormalConvention,
    pub allow_flat_roughness: bool,
    /// Heightfield in [0, 1]
    pub height: Vec<f32>,
    /// Linear albedo RGB in [0, 1]
    pub albedo_linear: Vec<[f32; 3]>,
    /// Tangent-space normal unit vectors in [-1, 1], with Y already encoded for `normal_convention`.
    pub normal: Vec<[f32; 3]>,
    /// Ambient occlusion in [0, 1]
    pub ao: Vec<f32>,
    /// Roughness in [0, 1]
    pub roughness: Vec<f32>,
    /// Metallic in [0, 1]
    pub metallic: Vec<f32>,
}

impl MaterialMaps {
    pub fn albedo_srgb8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size * self.size * 3);
        for c in &self.albedo_linear {
            out.push(linear_to_srgb_u8(c[0]));
            out.push(linear_to_srgb_u8(c[1]));
            out.push(linear_to_srgb_u8(c[2]));
        }
        out
    }

    pub fn normal_rgb8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size * self.size * 3);
        for n in &self.normal {
            out.push(((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
            out.push(((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
            out.push(((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        out
    }

    /// Packed UE5/ORM RGB8: R=AO, G=Roughness, B=Metallic
    pub fn orm_rgb8(&self) -> Vec<u8> {
        let n = self.size * self.size;
        let mut out = Vec::with_capacity(n * 3);
        for i in 0..n {
            out.push((self.ao[i].clamp(0.0, 1.0) * 255.0).round() as u8);
            out.push((self.roughness[i].clamp(0.0, 1.0) * 255.0).round() as u8);
            out.push((self.metallic[i].clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        out
    }

    pub fn height_u16(&self) -> Vec<u16> {
        self.height
            .iter()
            .map(|h| (h.clamp(0.0, 1.0) * 65535.0).round() as u16)
            .collect()
    }
}

#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
pub fn linear_to_srgb_u8(c: f32) -> u8 {
    (linear_to_srgb(c) * 255.0).round().clamp(0.0, 255.0) as u8
}

#[inline]
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    srgb_to_linear(v as f32 / 255.0)
}

/// Parses `#RRGGBB` hex string into **linear** RGB `[f32; 3]`.
pub fn parse_hex_color(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#').unwrap_or(s);
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([
        srgb_u8_to_linear(r),
        srgb_u8_to_linear(g),
        srgb_u8_to_linear(b),
    ])
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let d = edge1 - edge0;
    if d.abs() < 1e-8 {
        return if x >= edge0 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn sample_ramp(stops: &[[f32; 3]], t: f32) -> [f32; 3] {
    if stops.is_empty() {
        return [0.2, 0.2, 0.2];
    }
    if stops.len() == 1 {
        return stops[0];
    }
    let t = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let idx = (t.floor() as usize).min(stops.len() - 2);
    let frac = t - idx as f32;
    lerp3(stops[idx], stops[idx + 1], frac)
}

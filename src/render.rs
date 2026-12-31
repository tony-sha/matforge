//! Publication-grade pure-Rust CPU Cook-Torrance GGX studio PBR renderer.
//! Features:
//! - Triplanar sphere projection with world-space normal blending (ZERO polar pinching!)
//! - 4x4 rotated-grid supersampling AA (razor-smooth silhouettes & speculars!)
//! - GGX NDF + Smith-GGX Geometry + Schlick Fresnel + Karis EnvBRDFApprox + Lagarde spec occlusion
//! - Photographic 3-point procedural studio HDRI with crisp softbox strips & dark horizon band
//! - Upper-hemisphere Fresnel rim + grounded contact shadow (zero bottom glow halo!)
//! - ACES Filmic tone mapping + sRGB gamma
//! - Modern anti-aliased SDF capsule-stroke geometric sans-serif typography (no pixel BIOS font!)

use std::f32::consts::PI;

use crate::check::CheckReport;
use crate::material::{linear_to_srgb, MaterialMaps, NormalConvention};

type Vec3 = [f32; 3];

#[inline]
fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn mul(a: Vec3, s: f32) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn mul3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

#[inline]
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt();
    if l < 1e-8 {
        [0.0, 0.0, 1.0]
    } else {
        mul(a, 1.0 / l)
    }
}

#[inline]
fn reflect(i: Vec3, n: Vec3) -> Vec3 {
    sub(i, mul(n, 2.0 * dot(i, n)))
}

#[inline]
fn lerp_v(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn smooth(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// ACES Filmic tone mapping (Narkowicz fit).
#[inline]
fn aces_tonemap(c: Vec3) -> Vec3 {
    let map = |x: f32| -> f32 {
        let x = x.max(0.0);
        ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
    };
    [map(c[0]), map(c[1]), map(c[2])]
}

#[inline]
fn to_srgb_u8(linear: Vec3) -> [u8; 3] {
    let t = aces_tonemap(linear);
    [
        (linear_to_srgb(t[0]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(t[1]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(t[2]) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

#[inline]
fn ggx_d(ndh: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    a2 / (PI * d * d).max(1e-7)
}

#[inline]
fn smith_g1(ndv: f32, k: f32) -> f32 {
    ndv / (ndv * (1.0 - k) + k).max(1e-6)
}

#[inline]
fn fresnel_schlick(cos_t: f32, f0: Vec3) -> Vec3 {
    let f = (1.0 - cos_t.clamp(0.0, 1.0)).powi(5);
    [
        f0[0] + (1.0 - f0[0]) * f,
        f0[1] + (1.0 - f0[1]) * f,
        f0[2] + (1.0 - f0[2]) * f,
    ]
}

#[inline]
fn fresnel_schlick_roughness(cos_t: f32, f0: Vec3, roughness: f32) -> Vec3 {
    let f = (1.0 - cos_t.clamp(0.0, 1.0)).powi(5);
    let max_r = 1.0 - roughness;
    [
        f0[0] + (max_r.max(f0[0]) - f0[0]) * f,
        f0[1] + (max_r.max(f0[1]) - f0[1]) * f,
        f0[2] + (max_r.max(f0[2]) - f0[2]) * f,
    ]
}

/// Photographic procedural studio HDRI with crisp softbox strips & dark horizon contrast band.
fn sample_studio_env(dir: Vec3, roughness: f32) -> Vec3 {
    let d = normalize(dir);
    let r = roughness.clamp(0.0, 1.0);
    let blur = 0.025 + r * r * 0.62;

    let floor_col: Vec3 = [0.032, 0.036, 0.044];
    let horizon_col: Vec3 = [0.14, 0.17, 0.21];
    let zenith_col: Vec3 = [0.24, 0.30, 0.39];
    let mut env = if d[1] < 0.0 {
        lerp_v(horizon_col, floor_col, smooth(0.0, 0.48, -d[1]))
    } else {
        lerp_v(horizon_col, zenith_col, smooth(0.0, 0.85, d[1]))
    };

    // Dark studio cyclorama horizon reflection band for unmistakable metallic depth
    let eq_band = (-(d[1] + 0.06).powi(2) / (0.014 + blur * 0.22)).exp();
    env = mul(env, 1.0 - eq_band * (1.0 - r * 0.72) * 0.74);

    // 1. Primary warm overhead-left rectangular softbox
    let key_dir = normalize([-0.54, 0.64, 0.54]);
    let key_ang = dot(d, key_dir);
    let key_soft = smooth(0.70 - blur * 0.85, 0.94 + blur * 0.05, key_ang);
    let key_core = smooth(0.90 - blur * 0.42, 0.990, key_ang);
    let warm: Vec3 = [1.0, 0.93, 0.82];
    let key_gain = 1.0 / (1.0 + r * r * 2.2);
    env = add(env, mul(warm, (key_soft * 1.65 + key_core * 3.4) * key_gain));

    // 2. Crisp cool right vertical strip softbox
    let fill_dir = normalize([0.78, 0.26, 0.56]);
    let fill_lobe = smooth(0.66 - blur * 0.78, 0.95, dot(d, fill_dir));
    env = add(env, mul([0.72, 0.85, 1.0], fill_lobe * 1.15 / (1.0 + r * r * 1.7)));

    // 3. Narrow overhead studio strip (sleek reflection across Damascus/titanium/glaze!)
    let top_dir = normalize([0.14, 0.95, -0.26]);
    let top_lobe = smooth(0.80 - blur * 0.82, 0.975, dot(d, top_dir));
    env = add(env, mul([0.97, 0.98, 1.0], top_lobe * 1.9 / (1.0 + r * r * 1.9)));

    // 4. Crisp upper-back rim softbox
    let rim_dir = normalize([0.46, 0.52, -0.72]);
    let rim_lobe = smooth(0.76 - blur * 0.74, 0.96, dot(d, rim_dir));
    env = add(env, mul([0.90, 0.94, 1.0], rim_lobe * 1.45 / (1.0 + r * r * 1.6)));

    env
}

fn sample_irradiance(n: Vec3) -> Vec3 {
    let up = (n[1] * 0.5 + 0.5).clamp(0.0, 1.0);
    let base = lerp_v([0.055, 0.062, 0.078], [0.27, 0.30, 0.35], up);
    let warm_side = dot(n, normalize([-0.6, 0.5, 0.6])).max(0.0);
    let cool_side = dot(n, normalize([0.75, 0.25, 0.5])).max(0.0);
    add(
        base,
        add(
            mul([0.36, 0.32, 0.26], warm_side),
            mul([0.14, 0.19, 0.27], cool_side),
        ),
    )
}

#[inline]
fn shade_pbr(
    n: Vec3,
    v: Vec3,
    albedo: Vec3,
    roughness: f32,
    metallic: f32,
    ao: f32,
) -> Vec3 {
    let r = roughness.clamp(0.04, 0.99);
    let m = metallic.clamp(0.0, 1.0);
    let alpha = r * r;
    let ndv = dot(n, v).max(0.001);

    let f0 = lerp_v([0.04, 0.04, 0.04], albedo, m);
    let k_direct = ((r + 1.0) * (r + 1.0)) / 8.0;

    let lights: [(Vec3, Vec3); 3] = [
        (normalize([-0.55, 0.60, 0.58]), [2.95, 2.76, 2.48]),
        (normalize([0.74, 0.28, 0.61]), [0.80, 0.95, 1.18]),
        (normalize([0.38, 0.56, -0.73]), [1.55, 1.62, 1.84]),
    ];

    let mut direct = [0.0f32; 3];
    for (l, l_col) in &lights {
        let ndl = dot(n, *l).max(0.0);
        if ndl <= 0.0 {
            continue;
        }
        let h = normalize(add(v, *l));
        let ndh = dot(n, h).max(0.0);
        let vdh = dot(v, h).max(0.0);

        let d = ggx_d(ndh, alpha);
        let g = smith_g1(ndv, k_direct) * smith_g1(ndl, k_direct);
        let f = fresnel_schlick(vdh, f0);

        let ms_boost = 1.0 + (1.0 - (1.0 - r).max(0.0)) * 0.22 * m;
        let spec = mul(f, (d * g * ms_boost) / (4.0 * ndv * ndl).max(1e-5));

        let kd = mul([1.0 - f[0], 1.0 - f[1], 1.0 - f[2]], 1.0 - m);
        let diff = mul(mul3(kd, albedo), 1.0 / PI);

        direct = add(direct, mul(mul3(add(diff, spec), *l_col), ndl));
    }

    let refl = reflect(mul(v, -1.0), n);
    let env_spec = sample_studio_env(refl, r);
    let f_ibl = fresnel_schlick_roughness(ndv, f0, r);
    // True Brian Karis EnvBRDFApprox
    let c0 = [-1.0f32, -0.0275, -0.572, 0.022];
    let c1 = [1.0f32, 0.0425, 1.04, -0.04];
    let r_v = [
        r * c0[0] + c1[0],
        r * c0[1] + c1[1],
        r * c0[2] + c1[2],
        r * c0[3] + c1[3],
    ];
    let a004 = r_v[0].min((-9.28 * ndv).exp2()) * r_v[0] + r_v[1];
    let ab_x = (-1.04 * a004 + r_v[2]).clamp(0.0, 1.0);
    let ab_y = (1.04 * a004 + r_v[3]).clamp(0.0, 1.0);
    let brdf_f = [
        (f_ibl[0] * ab_x + ab_y).clamp(0.0, 1.0),
        (f_ibl[1] * ab_x + ab_y).clamp(0.0, 1.0),
        (f_ibl[2] * ab_x + ab_y).clamp(0.0, 1.0),
    ];

    let spec_occ = ((ndv + ao).powf((-16.0 * r - 1.0).exp2()) - 1.0 + ao).clamp(0.22, 1.0);
    let ibl_spec = mul(mul3(env_spec, brdf_f), spec_occ * 1.12);

    let kd_ibl = mul([1.0 - f_ibl[0], 1.0 - f_ibl[1], 1.0 - f_ibl[2]], 1.0 - m);
    let ibl_diff = mul(mul3(mul3(kd_ibl, albedo), sample_irradiance(n)), ao * 0.96);

    mul(add(direct, add(ibl_diff, ibl_spec)), 0.80)
}

#[derive(Clone, Copy)]
struct Sampler<'a> {
    maps: &'a MaterialMaps,
    size: usize,
    y_flip: f32,
}

impl<'a> Sampler<'a> {
    fn new(maps: &'a MaterialMaps) -> Self {
        Self {
            maps,
            size: maps.size,
            y_flip: match maps.normal_convention {
                NormalConvention::Dx => -1.0,
                NormalConvention::Gl => 1.0,
            },
        }
    }

    #[inline]
    fn idx(&self, u: f32, v: f32) -> (usize, usize, usize, usize, f32, f32) {
        let s = self.size as f32;
        let x = u.rem_euclid(1.0) * s;
        let y = v.rem_euclid(1.0) * s;
        let mask = self.size - 1;
        let pow2 = self.size.is_power_of_two();
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let (x0, y0, x1, y1) = if pow2 {
            (x0 & mask, y0 & mask, (x0 + 1) & mask, (y0 + 1) & mask)
        } else {
            let xx = x0 % self.size;
            let yy = y0 % self.size;
            (xx, yy, (xx + 1) % self.size, (yy + 1) % self.size)
        };
        (x0, y0, x1, y1, x - x.floor(), y - y.floor())
    }

    #[inline]
    fn sample_all(&self, u: f32, v: f32) -> (Vec3, Vec3, f32, f32, f32) {
        let (x0, y0, x1, y1, fx, fy) = self.idx(u, v);
        let sz = self.size;
        let w00 = (1.0 - fx) * (1.0 - fy);
        let w10 = fx * (1.0 - fy);
        let w01 = (1.0 - fx) * fy;
        let w11 = fx * fy;
        let i00 = y0 * sz + x0;
        let i10 = y0 * sz + x1;
        let i01 = y1 * sz + x0;
        let i11 = y1 * sz + x1;

        let b3 = |buf: &[Vec3]| -> Vec3 {
            let a = buf[i00];
            let b = buf[i10];
            let c = buf[i01];
            let d = buf[i11];
            [
                a[0] * w00 + b[0] * w10 + c[0] * w01 + d[0] * w11,
                a[1] * w00 + b[1] * w10 + c[1] * w01 + d[1] * w11,
                a[2] * w00 + b[2] * w10 + c[2] * w01 + d[2] * w11,
            ]
        };
        let b1 = |buf: &[f32]| -> f32 {
            buf[i00] * w00 + buf[i10] * w10 + buf[i01] * w01 + buf[i11] * w11
        };

        let albedo = b3(&self.maps.albedo_linear);
        let mut nt = b3(&self.maps.normal);
        nt[1] *= self.y_flip;
        nt = normalize(nt);
        let ao = b1(&self.maps.ao);
        let rough = b1(&self.maps.roughness);
        let metal = b1(&self.maps.metallic);
        (albedo, nt, ao, rough, metal)
    }

    /// Smooth triplanar projection on the sphere with proper world-space normal blending
    /// (zero polar pinching, uniform texel density everywhere!).
    #[inline]
    fn sample_triplanar(&self, gn: Vec3, scale: f32) -> (Vec3, Vec3, f32, f32, f32) {
        // Gentle rotation gives heroic 3/4 view across all materials
        let yaw = 0.24f32;
        let (sy, cy) = yaw.sin_cos();
        let p = [gn[0] * cy + gn[2] * sy, gn[1], -gn[0] * sy + gn[2] * cy];

        let ax = p[0].abs().powi(12);
        let ay = p[1].abs().powi(12);
        let az = p[2].abs().powi(12);
        let wsum = (ax + ay + az).max(1e-12);
        let wx = ax / wsum;
        let wy = ay / wsum;
        let wz = az / wsum;

        // Flip U on back faces to maintain right-handed orientation
        let sx = if p[0] >= 0.0 { 1.0 } else { -1.0 };
        let sy_s = if p[1] >= 0.0 { 1.0 } else { -1.0 };
        let sz = if p[2] >= 0.0 { 1.0 } else { -1.0 };

        let (a_x, n_x, ao_x, r_x, m_x) = self.sample_all(-p[2] * sx * scale + 0.5, -p[1] * scale + 0.5);
        let (a_y, n_y, ao_y, r_y, m_y) = self.sample_all(p[0] * scale + 0.5, p[2] * sy_s * scale + 0.5);
        let (a_z, n_z, ao_z, r_z, m_z) = self.sample_all(p[0] * sz * scale + 0.5, -p[1] * scale + 0.5);

        // Blend scalar & albedo channels cleanly
        let albedo = [
            a_x[0] * wx + a_y[0] * wy + a_z[0] * wz,
            a_x[1] * wx + a_y[1] * wy + a_z[1] * wz,
            a_x[2] * wx + a_y[2] * wy + a_z[2] * wz,
        ];
        let ao = ao_x * wx + ao_y * wy + ao_z * wz;
        let rough = r_x * wx + r_y * wy + r_z * wz;
        let metal = m_x * wx + m_y * wy + m_z * wz;

        // True Whiteout / UDN triplanar normal perturbation around the smooth sphere normal `p`:
        // A flat normal map (n_x=n_y=0, n_z=1) produces an EXACT round sphere with ZERO cubic faceting!
        let pert_x: Vec3 = [0.0, -n_x[1], -n_x[0] * sx];
        let pert_y: Vec3 = [n_y[0], 0.0, n_y[1] * sy_s];
        let pert_z: Vec3 = [n_z[0] * sz, -n_z[1], 0.0];
        let pert = add(
            add(mul(pert_x, wx), mul(pert_y, wy)),
            mul(pert_z, wz),
        );
        // Project perturbation strictly onto sphere tangent plane and combine with `p`
        let pert_tan = sub(pert, mul(p, dot(pert, p)));
        let wn_rot = normalize(add(p, pert_tan));
        // Inverse yaw back to world frame
        let wn = normalize([
            wn_rot[0] * cy - wn_rot[2] * sy,
            wn_rot[1],
            wn_rot[0] * sy + wn_rot[2] * cy,
        ]);

        (albedo, wn, ao, rough, metal)
    }
}

fn backdrop_color(nx: f32, ny: f32) -> Vec3 {
    let d = ((nx * 0.85).powi(2) + ((ny + 0.08) * 0.95).powi(2)).sqrt();
    let glow = (1.0 - d * 0.85).clamp(0.0, 1.0).powi(2);
    let corner: Vec3 = [0.013, 0.016, 0.022];
    let center: Vec3 = [0.052, 0.062, 0.076];
    lerp_v(corner, center, glow)
}

/// 4x4 rotated-grid subpixel offsets (superior diagonal AA vs regular grid!).
const SSAA_4X4: [(f32, f32); 16] = [
    (0.09, 0.14), (0.34, 0.06), (0.59, 0.18), (0.84, 0.10),
    (0.16, 0.39), (0.41, 0.31), (0.66, 0.43), (0.91, 0.35),
    (0.06, 0.64), (0.31, 0.56), (0.56, 0.68), (0.81, 0.60),
    (0.19, 0.89), (0.44, 0.81), (0.69, 0.93), (0.94, 0.85),
];

/// Renders a studio-lit material sphere at `dim x dim` with **triplanar projection**,
/// **4x4 rotated-grid SSAA**, upper-hemisphere rim, and dark grounded contact shadow.
pub fn render_sphere_rgb8(maps: &MaterialMaps, dim: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; dim * dim * 3];
    let sampler = Sampler::new(maps);
    let radius = 0.88f32;
    let sphere_center_y = 0.06f32;
    let cam_z = 3.2f32;
    let fov_scale = 0.58f32;
    let triplanar_scale = 0.56f32;

    let run_chunk = |y_start: usize, chunk: &mut [u8]| {
        let rows = chunk.len() / (dim * 3);
        for ry in 0..rows {
            let py = y_start + ry;
            for px in 0..dim {
                // Fast path: check bounding circle to skip 16x SSAA on empty background corners
                let cx = (px as f32 + 0.5) / dim as f32 * 2.0 - 1.0;
                let cy = 1.0 - (py as f32 + 0.5) / dim as f32 * 2.0;
                let near_sphere = (cx * cx + (cy - 0.06).powi(2)) < 0.72;
                let samples: &[(f32, f32)] = if near_sphere {
                    &SSAA_4X4
                } else {
                    &[(0.5, 0.5)]
                };

                let mut acc = [0.0f32; 3];
                for &(ox, oy) in samples {
                    let fx = (px as f32 + ox) / dim as f32;
                    let fy = (py as f32 + oy) / dim as f32;
                    let ndc_x = fx * 2.0 - 1.0;
                    let ndc_y = 1.0 - fy * 2.0;

                    let ro: Vec3 = [0.0, 0.0, cam_z];
                    let rd = normalize([ndc_x * fov_scale, ndc_y * fov_scale, -1.0]);
                    let oc: Vec3 = [ro[0], ro[1] - sphere_center_y, ro[2]];
                    let b = dot(oc, rd);
                    let c = dot(oc, oc) - radius * radius;
                    let disc = b * b - c;

                    let bg = backdrop_color(ndc_x, ndc_y);
                    let mut col = bg;

                    // Grounded dark studio cyclorama floor + tight contact occlusion shadow
                    if rd[1] < -0.01 {
                        let floor_y = sphere_center_y - radius - 0.015;
                        let t_floor = (floor_y - ro[1]) / rd[1];
                        if t_floor > 0.0 && t_floor < 14.0 {
                            let fxw = ro[0] + rd[0] * t_floor;
                            let fzw = ro[2] + rd[2] * t_floor;
                            let r2 = fxw * fxw + fzw * fzw;
                            let edge_fade = smooth(0.98, 0.50, ndc_x.abs().max((-ndc_y).max(0.0)));
                            let fade = (-r2 * 0.42).exp() * edge_fade;
                            let floor_base = lerp_v(bg, [0.068, 0.078, 0.094], fade * 0.64);
                            let sxw = fxw - 0.22;
                            let szw = fzw + 0.16;
                            let contact = (-r2 * 5.2).exp() * 0.88 * edge_fade;
                            let cast = (-(sxw * sxw * 0.85 + szw * szw * 1.15) * 1.75).exp()
                                * 0.56
                                * edge_fade;
                            let shadow = (1.0 - contact.max(cast)).clamp(0.08, 1.0);
                            col = mul(floor_base, shadow);
                        }
                    }

                    if disc >= 0.0 {
                        let t = -b - disc.sqrt();
                        if t > 0.0 {
                            let hit = add(ro, mul(rd, t));
                            let gn = normalize(sub(hit, [0.0, sphere_center_y, 0.0]));
                            let v = mul(rd, -1.0);

                            let (albedo, n_world, ao, rough, metal) =
                                sampler.sample_triplanar(gn, triplanar_scale);

                            // Slight bottom hemisphere contact bounce attenuation grounds the sphere!
                            let ground_ao = smooth(-0.98, -0.35, gn[1]) * 0.52 + 0.48;
                            col = shade_pbr(n_world, v, albedo, rough, metal, ao * ground_ao);

                            // Upper-hemisphere masked Fresnel rim (ZERO glowing bottom halo!)
                            let upper_mask = smooth(-0.08, 0.45, gn[1]);
                            let rim_f = (1.0 - dot(gn, v).max(0.0)).powi(4);
                            col = add(col, mul([0.20, 0.25, 0.34], rim_f * upper_mask * 0.28));
                        }
                    }

                    acc = add(acc, col);
                }

                let avg = mul(acc, 1.0 / samples.len() as f32);
                let srgb = to_srgb_u8(avg);
                let o = (ry * dim + px) * 3;
                chunk[o] = srgb[0];
                chunk[o + 1] = srgb[1];
                chunk[o + 2] = srgb[2];
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(dim.max(1));
        let chunk_rows = (dim + threads - 1) / threads;
        let chunks: Vec<&mut [u8]> = rgb.chunks_mut(chunk_rows * dim * 3).collect();

        for (ti, chunk) in chunks.into_iter().enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || run_chunk(y_start, chunk));
        }
    });

    #[cfg(target_arch = "wasm32")]
    run_chunk(0, &mut rgb);

    rgb
}

/// Renders a lit `2x2` tiled wall panel proving zero visible seams.
pub fn render_tiled_2x2_rgb8(maps: &MaterialMaps, dim: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; dim * dim * 3];
    let sampler = Sampler::new(maps);
    let v_dir = normalize([0.0, 0.08, 1.0]);

    let run_chunk = |y_start: usize, chunk: &mut [u8]| {
        let rows = chunk.len() / (dim * 3);
        for ry in 0..rows {
            let py = y_start + ry;
            let v = (py as f32 + 0.5) / dim as f32 * 2.0;
            for px in 0..dim {
                let u = (px as f32 + 0.5) / dim as f32 * 2.0;
                let (albedo, nt, ao, rough, metal) = sampler.sample_all(u, v);
                let lx = (px as f32 / dim as f32 - 0.5) * 0.22;
                let ly = (0.5 - py as f32 / dim as f32) * 0.22;
                let lv = normalize([v_dir[0] - lx, v_dir[1] - ly, v_dir[2]]);
                let col = shade_pbr(nt, lv, albedo, rough, metal, ao);
                let srgb = to_srgb_u8(col);
                let o = (ry * dim + px) * 3;
                chunk[o] = srgb[0];
                chunk[o + 1] = srgb[1];
                chunk[o + 2] = srgb[2];
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(dim.max(1));
        let chunk_rows = (dim + threads - 1) / threads;
        let chunks: Vec<&mut [u8]> = rgb.chunks_mut(chunk_rows * dim * 3).collect();

        for (ti, chunk) in chunks.into_iter().enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || run_chunk(y_start, chunk));
        }
    });

    #[cfg(target_arch = "wasm32")]
    run_chunk(0, &mut rgb);

    rgb
}

/// Renders the signature `1024x768` diagnostic sheet (`preview-quad.png`).
pub fn render_quad_rgb8(
    maps: &MaterialMaps,
    report: &CheckReport,
    sphere_512: &[u8],
    tiled_512: &[u8],
) -> Vec<u8> {
    const W: usize = 1024;
    const H: usize = 768;
    let mut canvas = Canvas::new(W, H, [15, 19, 24]);

    // Header bar
    canvas.fill_rect(0, 0, W, 54, [11, 14, 19]);
    canvas.fill_rect(0, 54, W, 1, [40, 48, 60]);
    let title = format!("MATFORGE  —  {}", maps.name.to_ascii_uppercase());
    let title_h = if maps.name.len() > 18 { 16.0 } else { 19.0 };
    let title_y = if maps.name.len() > 18 { 19.0 } else { 17.0 };
    canvas.draw_vector_text(24.0, title_y, title_h, if maps.name.len() > 18 { 1.9 } else { 2.15 }, &title, [236, 241, 248]);

    let meta = format!(
        "{}  ·  {}px  ·  seed {}  ·  {}cm  ·  {}",
        maps.surface_type.as_str().to_ascii_uppercase(),
        maps.size,
        maps.seed,
        maps.tiling_cm.round() as i32,
        maps.normal_convention.as_str().to_ascii_uppercase()
    );
    let meta_w = measure_vector_text(9.8, &meta);
    canvas.draw_vector_text((912.0 - meta_w).max(520.0), 22.0, 9.8, 1.2, &meta, [148, 160, 178]);

    // Rounded PASS/FAIL badge
    let badge_col = if report.passed { [24, 134, 74] } else { [180, 48, 48] };
    canvas.fill_round_rect(928, 13, 72, 28, 6.0, badge_col);
    canvas.draw_vector_text(
        944.0,
        21.0,
        12.0,
        1.7,
        if report.passed { "PASS" } else { "FAIL" },
        [246, 250, 248],
    );

    // Left hero sphere (472x472)
    canvas.draw_rect_border(23, 68, 474, 474, [38, 46, 58]);
    canvas.blit_resized(sphere_512, 512, 512, 24, 69, 472, 472);
    canvas.fill_round_rect(32, 77, 136, 20, 4.0, [13, 17, 23]);
    canvas.draw_vector_text(40.0, 82.0, 9.5, 1.2, "GGX STUDIO SPHERE", [208, 218, 232]);

    // Right 2x2 tiled panel (472x472)
    canvas.draw_rect_border(527, 68, 474, 474, [38, 46, 58]);
    canvas.blit_resized(tiled_512, 512, 512, 528, 69, 472, 472);
    canvas.fill_round_rect(536, 77, 172, 20, 4.0, [13, 17, 23]);
    canvas.draw_vector_text(544.0, 82.0, 9.5, 1.2, "LIT 2X2 TILED · SEAMLESS", [220, 228, 240]);

    // Bottom 4 map thumbnails (148x148)
    let thumbs: [(&str, Vec<u8>); 4] = [
        ("ALBEDO", maps.albedo_srgb8()),
        ("NORMAL", maps.normal_rgb8()),
        ("ORM  AO/R/M", maps.orm_rgb8()),
        (
            "HEIGHT  16-BIT",
            maps.height
                .iter()
                .flat_map(|&v| {
                    let b = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    [b, b, b]
                })
                .collect(),
        ),
    ];

    let ty = 562;
    let tsz = 148;
    for (i, (label, buf)) in thumbs.iter().enumerate() {
        let tx = 24 + i * (tsz + 18);
        canvas.draw_rect_border(tx - 1, ty - 1, tsz + 2, tsz + 2, [40, 48, 60]);
        canvas.blit_resized(buf, maps.size, maps.size, tx, ty, tsz, tsz);
        canvas.fill_rect(tx, ty + tsz, tsz, 24, [20, 25, 32]);
        canvas.draw_vector_text((tx + 8) as f32, (ty + tsz + 7) as f32, 9.5, 1.2, label, [202, 212, 226]);
    }

    // Quantitative PBR Gates Card
    let gx = 696;
    let gy = 561;
    let gw = 304;
    let gh = 174;
    canvas.fill_round_rect(gx, gy, gw, gh, 6.0, [20, 25, 32]);
    canvas.draw_round_rect_border(gx, gy, gw, gh, 6.0, [46, 56, 70]);
    canvas.draw_vector_text((gx + 14) as f32, (gy + 11) as f32, 10.5, 1.35, "PBR QUANTITATIVE GATES", [226, 234, 244]);
    canvas.fill_rect(gx + 14, gy + 28, gw - 28, 1, [44, 54, 68]);

    let rows = [
        (
            "SEAM ERR",
            format!("{:.4}  (<=0.04)", report.max_seam_err),
            report.gates.first().map(|g| g.passed).unwrap_or(false),
        ),
        (
            "ALBEDO",
            format!("{:.1}%  (>=98%)", report.albedo_in_range_pct),
            report.gates.get(1).map(|g| g.passed).unwrap_or(false),
        ),
        (
            "NORMAL",
            format!("{:.1}%  (Z>0.5)", report.normal_valid_pct),
            report.gates.get(2).map(|g| g.passed).unwrap_or(false),
        ),
        (
            "ROUGH STD",
            format!("{:.4}  (>=0.015)", report.roughness_std),
            report.gates.get(3).map(|g| g.passed).unwrap_or(false),
        ),
    ];

    for (i, (k, val, ok)) in rows.iter().enumerate() {
        let ry = gy + 41 + i * 26;
        let dot_col = if *ok { [52, 206, 118] } else { [228, 72, 72] };
        canvas.fill_circle((gx + 18) as f32, (ry + 5) as f32, 3.8, dot_col);
        canvas.draw_vector_text((gx + 30) as f32, ry as f32, 9.8, 1.2, k, [158, 172, 190]);
        canvas.draw_vector_text((gx + 116) as f32, ry as f32, 9.8, 1.25, val, [234, 240, 248]);
    }

    canvas.fill_rect(gx + 14, gy + 146, gw - 28, 1, [44, 54, 68]);
    let footer = if report.passed {
        "VERDICT: PASS  ·  ALL 4 GATES"
    } else {
        "VERDICT: FAIL  ·  CHECK REPORT"
    };
    canvas.draw_vector_text(
        (gx + 14) as f32,
        (gy + 155) as f32,
        9.8,
        1.3,
        footer,
        if report.passed { [82, 218, 134] } else { [240, 96, 96] },
    );

    canvas.data
}

/// Renders `gallery-12.png` (`1600x1280`, 4x3 grid of all 12 flagship material spheres).
pub fn render_gallery_12_rgb8(items: &[(&MaterialMaps, &CheckReport, &[u8])]) -> Vec<u8> {
    const W: usize = 1600;
    const H: usize = 1280;
    let mut canvas = Canvas::new(W, H, [12, 16, 21]);

    // Header bar
    canvas.fill_rect(0, 0, W, 72, [9, 12, 17]);
    canvas.fill_rect(0, 72, W, 1, [42, 50, 64]);
    canvas.draw_vector_text(34.0, 15.0, 21.0, 2.3, "MATFORGE  —  PROCEDURAL PBR GALLERY", [240, 244, 250]);
    canvas.draw_vector_text(
        34.0,
        47.0,
        10.5,
        1.2,
        "PURE-RUST ZERO-DEPENDENCY  ·  TRIPLANAR GGX  ·  4X4 SSAA  ·  TOROIDAL SEAMLESS",
        [146, 158, 176],
    );

    let all_pass = items.iter().all(|(_, r, _)| r.passed);
    let pill_col = if all_pass { [22, 130, 72] } else { [180, 48, 48] };
    canvas.fill_round_rect(1414, 19, 152, 34, 7.0, pill_col);
    canvas.draw_vector_text(
        1436.0,
        29.0,
        13.5,
        1.85,
        if all_pass { "12 / 12 PASS" } else { "CHECK FAIL" },
        [246, 250, 248],
    );

    let cols = 4usize;
    let cell_w = 374usize;
    let cell_h = 384usize;
    let gap_x = 14usize;
    let gap_y = 12usize;
    let margin_x = (W - (cols * cell_w + (cols - 1) * gap_x)) / 2;
    let margin_y = 84usize;
    let card_bg = [18, 23, 30];
    let card_border = [38, 46, 58];

    for (i, (maps, report, sphere_rgb)) in items.iter().take(12).enumerate() {
        let col = i % cols;
        let row = i / cols;
        let x = margin_x + col * (cell_w + gap_x);
        let y = margin_y + row * (cell_h + gap_y);

        canvas.fill_round_rect(x, y, cell_w, cell_h, 8.0, card_bg);

        let src_dim = ((sphere_rgb.len() / 3) as f64).sqrt().round() as usize;
        let img_sz = 318usize;
        let ix = x + (cell_w - img_sz) / 2;
        let iy = y + 8;
        canvas.blit_resized_feathered(sphere_rgb, src_dim, src_dim, ix, iy, img_sz, img_sz, 30.0);

        canvas.draw_round_rect_border(x, y, cell_w, cell_h, 8.0, card_border);

        let label = maps.name.to_ascii_uppercase();
        canvas.draw_vector_text((x + 18) as f32, (y + cell_h - 44) as f32, 11.5, 1.45, &label, [234, 240, 248]);
        let sub = format!(
            "{}  ·  SEAM {:.4}",
            maps.surface_type.as_str().to_ascii_uppercase(),
            report.max_seam_err
        );
        canvas.draw_vector_text((x + 18) as f32, (y + cell_h - 24) as f32, 9.2, 1.1, &sub, [136, 150, 170]);

        let dot_c = if report.passed { [52, 206, 118] } else { [228, 72, 72] };
        canvas.fill_circle((x + cell_w - 58) as f32, (y + cell_h - 38) as f32, 4.0, dot_c);
        canvas.draw_vector_text(
            (x + cell_w - 49) as f32,
            (y + cell_h - 43) as f32,
            10.0,
            1.35,
            if report.passed { "PASS" } else { "FAIL" },
            if report.passed { [98, 218, 144] } else { [240, 96, 96] },
        );
    }

    canvas.data
}

// --- Clean Anti-Aliased Canvas + Modern Geometric Sans-Serif Vector SDF Font ---
struct Canvas {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 3]) -> Self {
        let mut data = vec![0u8; w * h * 3];
        for px in data.chunks_exact_mut(3) {
            px.copy_from_slice(&bg);
        }
        Self { w, h, data }
    }

    #[inline]
    fn blend_px(&mut self, x: usize, y: usize, c: [u8; 3], a: f32) {
        if x >= self.w || y >= self.h || a <= 0.001 {
            return;
        }
        let a = a.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        let i = (y * self.w + x) * 3;
        self.data[i] = (self.data[i] as f32 * inv + c[0] as f32 * a).round() as u8;
        self.data[i + 1] = (self.data[i + 1] as f32 * inv + c[1] as f32 * a).round() as u8;
        self.data[i + 2] = (self.data[i + 2] as f32 * inv + c[2] as f32 * a).round() as u8;
    }

    fn fill_rect(&mut self, x: usize, y: usize, rw: usize, rh: usize, c: [u8; 3]) {
        let x_end = (x + rw).min(self.w);
        let y_end = (y + rh).min(self.h);
        for py in y..y_end {
            for px in x..x_end {
                let i = (py * self.w + px) * 3;
                self.data[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    fn fill_round_rect(&mut self, x: usize, y: usize, rw: usize, rh: usize, r: f32, c: [u8; 3]) {
        let x0 = x as f32;
        let y0 = y as f32;
        let hw = rw as f32 * 0.5;
        let hh = rh as f32 * 0.5;
        let cx = x0 + hw;
        let cy = y0 + hh;
        let r = r.min(hw).min(hh);
        let y_end = (y + rh + 1).min(self.h);
        let x_end = (x + rw + 1).min(self.w);
        for py in y..y_end {
            for px in x..x_end {
                let dx = ((px as f32 + 0.5) - cx).abs() - (hw - r);
                let dy = ((py as f32 + 0.5) - cy).abs() - (hh - r);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                let a = (0.5 - d).clamp(0.0, 1.0);
                self.blend_px(px, py, c, a);
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: [u8; 3]) {
        let x0 = (cx - r - 1.5).max(0.0) as usize;
        let y0 = (cy - r - 1.5).max(0.0) as usize;
        let x1 = ((cx + r + 1.5).ceil() as usize).min(self.w);
        let y1 = ((cy + r + 1.5).ceil() as usize).min(self.h);
        for py in y0..y1 {
            for px in x0..x1 {
                let d = ((px as f32 + 0.5) - cx).hypot((py as f32 + 0.5) - cy) - r;
                self.blend_px(px, py, c, (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }

    fn draw_round_rect_border(
        &mut self,
        x: usize,
        y: usize,
        rw: usize,
        rh: usize,
        r: f32,
        c: [u8; 3],
    ) {
        if rw == 0 || rh == 0 {
            return;
        }
        let x0 = x as f32;
        let y0 = y as f32;
        let hw = rw as f32 * 0.5;
        let hh = rh as f32 * 0.5;
        let cx = x0 + hw;
        let cy = y0 + hh;
        let r = r.min(hw).min(hh);
        let y_end = (y + rh + 1).min(self.h);
        let x_end = (x + rw + 1).min(self.w);
        for py in y..y_end {
            for px in x..x_end {
                let dx = ((px as f32 + 0.5) - cx).abs() - (hw - r);
                let dy = ((py as f32 + 0.5) - cy).abs() - (hh - r);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                // Crisp 1px anti-aliased stroke aligned cleanly inside the rounded perimeter
                let outer = (0.5 - d).clamp(0.0, 1.0);
                let inner = (d + 1.5).clamp(0.0, 1.0);
                let a = outer * inner;
                if a > 0.004 {
                    self.blend_px(px, py, c, a);
                }
            }
        }
    }

    fn blit_resized_feathered(
        &mut self,
        src: &[u8],
        sw: usize,
        sh: usize,
        dx: usize,
        dy: usize,
        dw: usize,
        dh: usize,
        feather_px: f32,
    ) {
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
            return;
        }
        let sample_ch = |sx: f32, sy: f32, ch: usize| -> f32 {
            let x0 = (sx.floor() as isize).clamp(0, sw as isize - 1) as usize;
            let y0 = (sy.floor() as isize).clamp(0, sh as isize - 1) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let y1 = (y0 + 1).min(sh - 1);
            let fx = sx - sx.floor();
            let fy = sy - sy.floor();
            let i00 = (y0 * sw + x0) * 3 + ch;
            let i10 = (y0 * sw + x1) * 3 + ch;
            let i01 = (y1 * sw + x0) * 3 + ch;
            let i11 = (y1 * sw + x1) * 3 + ch;
            let top = src[i00] as f32 * (1.0 - fx) + src[i10] as f32 * fx;
            let bot = src[i01] as f32 * (1.0 - fx) + src[i11] as f32 * fx;
            top * (1.0 - fy) + bot * fy
        };

        let f_edge = feather_px.max(1.0);
        let f_bot = (feather_px * 1.25).max(1.0);
        for py in 0..dh {
            if dy + py >= self.h {
                break;
            }
            let sy = ((py as f32 + 0.5) * sh as f32 / dh as f32) - 0.5;
            let dt = py as f32 / f_edge;
            let db = (dh as f32 - 1.0 - py as f32) / f_bot;
            let ay = smooth(0.0, 1.0, dt) * smooth(0.0, 1.0, db);
            for px in 0..dw {
                if dx + px >= self.w {
                    break;
                }
                let sx = ((px as f32 + 0.5) * sw as f32 / dw as f32) - 0.5;
                let dl = px as f32 / f_edge;
                let dr = (dw as f32 - 1.0 - px as f32) / f_edge;
                let ax = smooth(0.0, 1.0, dl) * smooth(0.0, 1.0, dr);
                let alpha = ax * ay;
                if alpha <= 0.001 {
                    continue;
                }
                let col = [
                    sample_ch(sx.max(0.0), sy.max(0.0), 0).round().clamp(0.0, 255.0) as u8,
                    sample_ch(sx.max(0.0), sy.max(0.0), 1).round().clamp(0.0, 255.0) as u8,
                    sample_ch(sx.max(0.0), sy.max(0.0), 2).round().clamp(0.0, 255.0) as u8,
                ];
                self.blend_px(dx + px, dy + py, col, alpha);
            }
        }
    }

    fn draw_rect_border(&mut self, x: usize, y: usize, rw: usize, rh: usize, c: [u8; 3]) {
        if rw == 0 || rh == 0 {
            return;
        }
        self.fill_rect(x, y, rw, 1, c);
        self.fill_rect(x, y + rh - 1, rw, 1, c);
        self.fill_rect(x, y, 1, rh, c);
        self.fill_rect(x + rw - 1, y, 1, rh, c);
    }

    fn blit_resized(
        &mut self,
        src: &[u8],
        sw: usize,
        sh: usize,
        dx: usize,
        dy: usize,
        dw: usize,
        dh: usize,
    ) {
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
            return;
        }
        for py in 0..dh {
            if dy + py >= self.h {
                break;
            }
            let sy0 = (py as f32 * sh as f32 / dh as f32) as usize;
            let sy1 = (((py + 1) as f32 * sh as f32 / dh as f32).ceil() as usize)
                .min(sh)
                .max(sy0 + 1);
            for px in 0..dw {
                if dx + px >= self.w {
                    break;
                }
                let sx0 = (px as f32 * sw as f32 / dw as f32) as usize;
                let sx1 = (((px + 1) as f32 * sw as f32 / dw as f32).ceil() as usize)
                    .min(sw)
                    .max(sx0 + 1);
                let mut r = 0u32;
                let mut g = 0u32;
                let mut b = 0u32;
                let mut cnt = 0u32;
                let step_y = ((sy1 - sy0) / 4).max(1);
                let step_x = ((sx1 - sx0) / 4).max(1);
                let mut sy = sy0;
                while sy < sy1 {
                    let mut sx = sx0;
                    while sx < sx1 {
                        let i = (sy * sw + sx) * 3;
                        r += src[i] as u32;
                        g += src[i + 1] as u32;
                        b += src[i + 2] as u32;
                        cnt += 1;
                        sx += step_x;
                    }
                    sy += step_y;
                }
                let di = ((dy + py) * self.w + (dx + px)) * 3;
                self.data[di] = (r / cnt) as u8;
                self.data[di + 1] = (g / cnt) as u8;
                self.data[di + 2] = (b / cnt) as u8;
            }
        }
    }

    /// Anti-aliased geometric sans-serif SDF stroke renderer (smooth at every scale!).
    fn draw_vector_text(&mut self, x: f32, y: f32, cap_h: f32, stroke_w: f32, text: &str, col: [u8; 3]) {
        let half_w = stroke_w * 0.5;
        let mut cursor = x;
        for ch in text.chars() {
            let (segs, advance) = vector_glyph(ch);
            let gw = advance * cap_h;
            if !segs.is_empty() {
                let x0 = (cursor - half_w - 1.5).max(0.0) as usize;
                let y0 = (y - half_w - 1.5).max(0.0) as usize;
                let x1 = ((cursor + gw + half_w + 1.5).ceil() as usize).min(self.w);
                let y1 = ((y + cap_h + half_w + 1.5).ceil() as usize).min(self.h);
                for py in y0..y1 {
                    let fy = py as f32 + 0.5;
                    for px in x0..x1 {
                        let fx = px as f32 + 0.5;
                        let mut min_d = 1e9f32;
                        for &(ax, ay, bx, by) in segs {
                            let d = seg_dist(
                                fx,
                                fy,
                                cursor + ax * cap_h,
                                y + ay * cap_h,
                                cursor + bx * cap_h,
                                y + by * cap_h,
                            );
                            if d < min_d {
                                min_d = d;
                            }
                        }
                        let alpha = (half_w + 0.65 - min_d).clamp(0.0, 1.0);
                        if alpha > 0.01 {
                            self.blend_px(px, py, col, alpha);
                        }
                    }
                }
            }
            cursor += gw + cap_h * 0.22;
        }
    }
}

fn measure_vector_text(cap_h: f32, text: &str) -> f32 {
    let mut w = 0.0f32;
    for ch in text.chars() {
        let (_, advance) = vector_glyph(ch);
        w += advance * cap_h + cap_h * 0.22;
    }
    w
}

#[inline]
fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom < 1e-8 {
        0.0
    } else {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    };
    (pax - bax * h).hypot(pay - bay * h)
}

type Seg = (f32, f32, f32, f32);

/// Clean geometric sans-serif stroke glyph definitions (normalized to cap_h = 1.0).
fn vector_glyph(ch: char) -> (&'static [Seg], f32) {
    match ch.to_ascii_uppercase() {
        ' ' => (&[], 0.36),
        'A' => (&[(0.0, 1.0, 0.33, 0.0), (0.33, 0.0, 0.66, 1.0), (0.14, 0.64, 0.52, 0.64)], 0.66),
        'B' => (&[(0.0, 0.0, 0.0, 1.0), (0.0, 0.0, 0.44, 0.0), (0.44, 0.0, 0.56, 0.14), (0.56, 0.14, 0.56, 0.34), (0.56, 0.34, 0.44, 0.48), (0.0, 0.48, 0.46, 0.48), (0.46, 0.48, 0.60, 0.62), (0.60, 0.62, 0.60, 0.86), (0.60, 0.86, 0.46, 1.0), (0.46, 1.0, 0.0, 1.0)], 0.60),
        'C' => (&[(0.58, 0.16, 0.42, 0.02), (0.42, 0.02, 0.22, 0.02), (0.22, 0.02, 0.04, 0.20), (0.04, 0.20, 0.04, 0.80), (0.04, 0.80, 0.22, 0.98), (0.22, 0.98, 0.42, 0.98), (0.42, 0.98, 0.58, 0.84)], 0.60),
        'D' => (&[(0.0, 0.0, 0.0, 1.0), (0.0, 0.0, 0.36, 0.0), (0.36, 0.0, 0.58, 0.22), (0.58, 0.22, 0.58, 0.78), (0.58, 0.78, 0.36, 1.0), (0.36, 1.0, 0.0, 1.0)], 0.58),
        'E' => (&[(0.54, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (0.0, 1.0, 0.54, 1.0), (0.0, 0.48, 0.44, 0.48)], 0.54),
        'F' => (&[(0.52, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (0.0, 0.48, 0.42, 0.48)], 0.52),
        'G' => (&[(0.58, 0.16, 0.42, 0.02), (0.42, 0.02, 0.22, 0.02), (0.22, 0.02, 0.04, 0.20), (0.04, 0.20, 0.04, 0.80), (0.04, 0.80, 0.22, 0.98), (0.22, 0.98, 0.46, 0.98), (0.46, 0.98, 0.60, 0.82), (0.60, 0.82, 0.60, 0.52), (0.34, 0.52, 0.60, 0.52)], 0.60),
        'H' => (&[(0.0, 0.0, 0.0, 1.0), (0.58, 0.0, 0.58, 1.0), (0.0, 0.48, 0.58, 0.48)], 0.58),
        'I' => (&[(0.08, 0.0, 0.08, 1.0)], 0.16),
        'J' => (&[(0.46, 0.0, 0.46, 0.78), (0.46, 0.78, 0.30, 0.98), (0.30, 0.98, 0.14, 0.98), (0.14, 0.98, 0.02, 0.82)], 0.48),
        'K' => (&[(0.0, 0.0, 0.0, 1.0), (0.56, 0.0, 0.0, 0.54), (0.18, 0.38, 0.58, 1.0)], 0.58),
        'L' => (&[(0.0, 0.0, 0.0, 1.0), (0.0, 1.0, 0.52, 1.0)], 0.52),
        'M' => (&[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.37, 0.58), (0.37, 0.58, 0.74, 0.0), (0.74, 0.0, 0.74, 1.0)], 0.74),
        'N' => (&[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.58, 1.0), (0.58, 1.0, 0.58, 0.0)], 0.58),
        'O' => (&[(0.22, 0.02, 0.42, 0.02), (0.42, 0.02, 0.60, 0.22), (0.60, 0.22, 0.60, 0.78), (0.60, 0.78, 0.42, 0.98), (0.42, 0.98, 0.22, 0.98), (0.22, 0.98, 0.04, 0.78), (0.04, 0.78, 0.04, 0.22), (0.04, 0.22, 0.22, 0.02)], 0.64),
        'P' => (&[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.42, 0.0), (0.42, 0.0, 0.56, 0.14), (0.56, 0.14, 0.56, 0.38), (0.56, 0.38, 0.42, 0.52), (0.42, 0.52, 0.0, 0.52)], 0.56),
        'Q' => (&[(0.22, 0.02, 0.42, 0.02), (0.42, 0.02, 0.60, 0.22), (0.60, 0.22, 0.60, 0.78), (0.60, 0.78, 0.42, 0.98), (0.42, 0.98, 0.22, 0.98), (0.22, 0.98, 0.04, 0.78), (0.04, 0.78, 0.04, 0.22), (0.04, 0.22, 0.22, 0.02), (0.38, 0.72, 0.62, 1.0)], 0.64),
        'R' => (&[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.42, 0.0), (0.42, 0.0, 0.56, 0.14), (0.56, 0.14, 0.56, 0.36), (0.56, 0.36, 0.42, 0.50), (0.42, 0.50, 0.0, 0.50), (0.32, 0.50, 0.58, 1.0)], 0.58),
        'S' => (&[(0.54, 0.14, 0.40, 0.02), (0.40, 0.02, 0.18, 0.02), (0.18, 0.02, 0.04, 0.16), (0.04, 0.16, 0.04, 0.34), (0.04, 0.34, 0.18, 0.46), (0.18, 0.46, 0.42, 0.54), (0.42, 0.54, 0.56, 0.66), (0.56, 0.66, 0.56, 0.84), (0.56, 0.84, 0.42, 0.98), (0.42, 0.98, 0.16, 0.98), (0.16, 0.98, 0.02, 0.84)], 0.58),
        'T' => (&[(0.0, 0.0, 0.60, 0.0), (0.30, 0.0, 0.30, 1.0)], 0.60),
        'U' => (&[(0.02, 0.0, 0.02, 0.78), (0.02, 0.78, 0.20, 0.98), (0.20, 0.98, 0.40, 0.98), (0.40, 0.98, 0.58, 0.78), (0.58, 0.78, 0.58, 0.0)], 0.60),
        'V' => (&[(0.0, 0.0, 0.31, 1.0), (0.31, 1.0, 0.62, 0.0)], 0.62),
        'W' => (&[(0.0, 0.0, 0.18, 1.0), (0.18, 1.0, 0.40, 0.28), (0.40, 0.28, 0.62, 1.0), (0.62, 1.0, 0.80, 0.0)], 0.80),
        'X' => (&[(0.0, 0.0, 0.56, 1.0), (0.56, 0.0, 0.0, 1.0)], 0.56),
        'Y' => (&[(0.0, 0.0, 0.29, 0.50), (0.58, 0.0, 0.29, 0.50), (0.29, 0.50, 0.29, 1.0)], 0.58),
        'Z' => (&[(0.0, 0.0, 0.56, 0.0), (0.56, 0.0, 0.0, 1.0), (0.0, 1.0, 0.56, 1.0)], 0.56),
        '0' => (&[(0.20, 0.02, 0.38, 0.02), (0.38, 0.02, 0.54, 0.20), (0.54, 0.20, 0.54, 0.80), (0.54, 0.80, 0.38, 0.98), (0.38, 0.98, 0.20, 0.98), (0.20, 0.98, 0.04, 0.80), (0.04, 0.80, 0.04, 0.20), (0.04, 0.20, 0.20, 0.02), (0.08, 0.80, 0.50, 0.20)], 0.58),
        '1' => (&[(0.08, 0.20, 0.28, 0.0), (0.28, 0.0, 0.28, 1.0)], 0.42),
        '2' => (&[(0.04, 0.20, 0.18, 0.02), (0.18, 0.02, 0.40, 0.02), (0.40, 0.02, 0.54, 0.18), (0.54, 0.18, 0.54, 0.36), (0.54, 0.36, 0.02, 1.0), (0.02, 1.0, 0.56, 1.0)], 0.56),
        '3' => (&[(0.04, 0.14, 0.18, 0.02), (0.18, 0.02, 0.40, 0.02), (0.40, 0.02, 0.54, 0.16), (0.54, 0.16, 0.54, 0.34), (0.54, 0.34, 0.38, 0.48), (0.22, 0.48, 0.40, 0.48), (0.40, 0.48, 0.56, 0.64), (0.56, 0.64, 0.56, 0.84), (0.56, 0.84, 0.40, 0.98), (0.40, 0.98, 0.16, 0.98), (0.16, 0.98, 0.02, 0.86)], 0.56),
        '4' => (&[(0.44, 1.0, 0.44, 0.0), (0.44, 0.0, 0.0, 0.68), (0.0, 0.68, 0.58, 0.68)], 0.58),
        '5' => (&[(0.52, 0.0, 0.06, 0.0), (0.06, 0.0, 0.04, 0.44), (0.04, 0.44, 0.38, 0.44), (0.38, 0.44, 0.54, 0.58), (0.54, 0.58, 0.54, 0.82), (0.54, 0.82, 0.38, 0.98), (0.38, 0.98, 0.14, 0.98), (0.14, 0.98, 0.02, 0.84)], 0.56),
        '6' => (&[(0.48, 0.06, 0.34, 0.02), (0.34, 0.02, 0.18, 0.04), (0.18, 0.04, 0.04, 0.28), (0.04, 0.28, 0.04, 0.80), (0.04, 0.80, 0.20, 0.98), (0.20, 0.98, 0.40, 0.98), (0.40, 0.98, 0.54, 0.82), (0.54, 0.82, 0.54, 0.60), (0.54, 0.60, 0.38, 0.46), (0.38, 0.46, 0.06, 0.46)], 0.56),
        '7' => (&[(0.02, 0.0, 0.54, 0.0), (0.54, 0.0, 0.18, 1.0)], 0.56),
        '8' => (&[(0.20, 0.02, 0.38, 0.02), (0.38, 0.02, 0.52, 0.16), (0.52, 0.16, 0.52, 0.34), (0.52, 0.34, 0.38, 0.48), (0.38, 0.48, 0.20, 0.48), (0.20, 0.48, 0.06, 0.34), (0.06, 0.34, 0.06, 0.16), (0.06, 0.16, 0.20, 0.02), (0.20, 0.48, 0.02, 0.66), (0.02, 0.66, 0.02, 0.84), (0.02, 0.84, 0.18, 0.98), (0.18, 0.98, 0.40, 0.98), (0.40, 0.98, 0.56, 0.84), (0.56, 0.84, 0.56, 0.66), (0.56, 0.66, 0.38, 0.48)], 0.58),
        '9' => (&[(0.08, 0.94, 0.24, 0.98), (0.24, 0.98, 0.40, 0.96), (0.40, 0.96, 0.54, 0.72), (0.54, 0.72, 0.54, 0.20), (0.54, 0.20, 0.38, 0.02), (0.38, 0.02, 0.18, 0.02), (0.18, 0.02, 0.04, 0.18), (0.04, 0.18, 0.04, 0.40), (0.04, 0.40, 0.20, 0.54), (0.20, 0.54, 0.52, 0.54)], 0.56),
        '_' => (&[(0.0, 1.0, 0.50, 1.0)], 0.50),
        '-' => (&[(0.04, 0.52, 0.42, 0.52)], 0.46),
        '—' => (&[(0.0, 0.52, 0.72, 0.52)], 0.72),
        '·' => (&[(0.10, 0.50, 0.10, 0.54)], 0.20),
        '.' => (&[(0.08, 0.94, 0.08, 0.98)], 0.16),
        ':' => (&[(0.08, 0.30, 0.08, 0.34), (0.08, 0.86, 0.08, 0.90)], 0.16),
        '/' => (&[(0.04, 1.0, 0.42, 0.0)], 0.44),
        '|' => (&[(0.08, 0.0, 0.08, 1.0)], 0.16),
        '(' => (&[(0.24, 0.0, 0.08, 0.24), (0.08, 0.24, 0.08, 0.76), (0.08, 0.76, 0.24, 1.0)], 0.28),
        ')' => (&[(0.04, 0.0, 0.20, 0.24), (0.20, 0.24, 0.20, 0.76), (0.20, 0.76, 0.04, 1.0)], 0.28),
        '<' => (&[(0.40, 0.18, 0.04, 0.52), (0.04, 0.52, 0.40, 0.86)], 0.44),
        '>' => (&[(0.04, 0.18, 0.40, 0.52), (0.40, 0.52, 0.04, 0.86)], 0.44),
        '=' => (&[(0.04, 0.36, 0.44, 0.36), (0.04, 0.66, 0.44, 0.66)], 0.48),
        '%' => (&[(0.06, 0.96, 0.52, 0.04), (0.10, 0.12, 0.18, 0.12), (0.18, 0.12, 0.18, 0.22), (0.18, 0.22, 0.10, 0.22), (0.10, 0.22, 0.10, 0.12), (0.40, 0.78, 0.48, 0.78), (0.48, 0.78, 0.48, 0.88), (0.48, 0.88, 0.40, 0.88), (0.40, 0.88, 0.40, 0.78)], 0.58),
        _ => (&[], 0.32),
    }
}

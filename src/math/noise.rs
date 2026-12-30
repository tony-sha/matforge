use std::f32::consts::TAU;

#[inline]
pub fn hash_u64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
pub fn hash4(x: i32, y: i32, z: i32, w: i32, seed: u64) -> u64 {
    let mut h = seed ^ 0xA076_1D64_78BD_642F;
    h = hash_u64(h ^ (x as u32 as u64).wrapping_mul(0x9E37_79B1));
    h = hash_u64(h ^ (y as u32 as u64).wrapping_mul(0x85EB_CA77));
    h = hash_u64(h ^ (z as u32 as u64).wrapping_mul(0xC2B2_AE3D));
    h = hash_u64(h ^ (w as u32 as u64).wrapping_mul(0x27D4_EB2F));
    h
}

#[inline]
pub fn hash2_wrap(ix: i32, iy: i32, px: i32, py: i32, seed: u64) -> u64 {
    let wx = ix.rem_euclid(px.max(1));
    let wy = iy.rem_euclid(py.max(1));
    let mut h = seed ^ 0xE703_7ED1_A0B4_28DB;
    h = hash_u64(h ^ (wx as u64).wrapping_mul(0x9E37_79B1));
    h = hash_u64(h ^ (wy as u64).wrapping_mul(0x85EB_CA77));
    h
}

#[inline]
pub fn hash_to_f32(h: u64) -> f32 {
    ((h >> 40) as u32 as f32) * (1.0 / 16_777_216.0)
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 32 canonical 4D Perlin gradient vectors (all permutations with one 0 and three +/-1).
const GRADS_4D: [[f32; 4]; 32] = [
    [0.0, 1.0, 1.0, 1.0],
    [0.0, 1.0, 1.0, -1.0],
    [0.0, 1.0, -1.0, 1.0],
    [0.0, 1.0, -1.0, -1.0],
    [0.0, -1.0, 1.0, 1.0],
    [0.0, -1.0, 1.0, -1.0],
    [0.0, -1.0, -1.0, 1.0],
    [0.0, -1.0, -1.0, -1.0],
    [1.0, 0.0, 1.0, 1.0],
    [1.0, 0.0, 1.0, -1.0],
    [1.0, 0.0, -1.0, 1.0],
    [1.0, 0.0, -1.0, -1.0],
    [-1.0, 0.0, 1.0, 1.0],
    [-1.0, 0.0, 1.0, -1.0],
    [-1.0, 0.0, -1.0, 1.0],
    [-1.0, 0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0, -1.0],
    [1.0, -1.0, 0.0, 1.0],
    [1.0, -1.0, 0.0, -1.0],
    [-1.0, 1.0, 0.0, 1.0],
    [-1.0, 1.0, 0.0, -1.0],
    [-1.0, -1.0, 0.0, 1.0],
    [-1.0, -1.0, 0.0, -1.0],
    [1.0, 1.0, 1.0, 0.0],
    [1.0, 1.0, -1.0, 0.0],
    [1.0, -1.0, 1.0, 0.0],
    [1.0, -1.0, -1.0, 0.0],
    [-1.0, 1.0, 1.0, 0.0],
    [-1.0, 1.0, -1.0, 0.0],
    [-1.0, -1.0, 1.0, 0.0],
    [-1.0, -1.0, -1.0, 0.0],
];

#[inline]
fn grad4(hash: u64, x: f32, y: f32, z: f32, w: f32) -> f32 {
    let g = GRADS_4D[(hash & 31) as usize];
    g[0] * x + g[1] * y + g[2] * z + g[3] * w
}

/// 4D Perlin gradient noise returning roughly [-1, 1].
pub fn perlin_4d(x: f32, y: f32, z: f32, w: f32, seed: u64) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = z.floor() as i32;
    let wi = w.floor() as i32;

    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let zf = z - zi as f32;
    let wf = w - wi as f32;

    let u = fade(xf);
    let v = fade(yf);
    let s = fade(zf);
    let t = fade(wf);

    let g = |dx: i32, dy: i32, dz: i32, dw: i32| -> f32 {
        grad4(
            hash4(xi + dx, yi + dy, zi + dz, wi + dw, seed),
            xf - dx as f32,
            yf - dy as f32,
            zf - dz as f32,
            wf - dw as f32,
        )
    };

    let c000 = lerp(g(0, 0, 0, 0), g(1, 0, 0, 0), u);
    let c100 = lerp(g(0, 1, 0, 0), g(1, 1, 0, 0), u);
    let c010 = lerp(g(0, 0, 1, 0), g(1, 0, 1, 0), u);
    let c110 = lerp(g(0, 1, 1, 0), g(1, 1, 1, 0), u);
    let c001 = lerp(g(0, 0, 0, 1), g(1, 0, 0, 1), u);
    let c101 = lerp(g(0, 1, 0, 1), g(1, 1, 0, 1), u);
    let c011 = lerp(g(0, 0, 1, 1), g(1, 0, 1, 1), u);
    let c111 = lerp(g(0, 1, 1, 1), g(1, 1, 1, 1), u);

    let d00 = lerp(c000, c100, v);
    let d10 = lerp(c010, c110, v);
    let d01 = lerp(c001, c101, v);
    let d11 = lerp(c011, c111, v);

    let e0 = lerp(d00, d10, s);
    let e1 = lerp(d01, d11, s);

    lerp(e0, e1, t) * 0.87
}

/// 4D toroidal periodic Perlin noise over `(u, v) in [0, 1)^2` with exact 0 seam.
/// Supports independent anisotropic frequencies `fx`, `fy`.
#[inline]
pub fn torus_perlin(u: f32, v: f32, fx: f32, fy: f32, seed: u64) -> f32 {
    let au = u * TAU;
    let av = v * TAU;
    let rx = fx.max(0.5) / TAU;
    let ry = fy.max(0.5) / TAU;
    perlin_4d(
        au.cos() * rx,
        au.sin() * rx,
        av.cos() * ry,
        av.sin() * ry,
        seed,
    )
}

/// 4D toroidal periodic Value noise returning [0, 1].
#[inline]
pub fn torus_value(u: f32, v: f32, fx: f32, fy: f32, seed: u64) -> f32 {
    let au = u * TAU;
    let av = v * TAU;
    let rx = fx.max(0.5) / TAU;
    let ry = fy.max(0.5) / TAU;
    let x = au.cos() * rx;
    let y = au.sin() * rx;
    let z = av.cos() * ry;
    let w = av.sin() * ry;

    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = z.floor() as i32;
    let wi = w.floor() as i32;

    let uu = fade(x - xi as f32);
    let vv = fade(y - yi as f32);
    let ss = fade(z - zi as f32);
    let tt = fade(w - wi as f32);

    let val = |dx: i32, dy: i32, dz: i32, dw: i32| -> f32 {
        hash_to_f32(hash4(xi + dx, yi + dy, zi + dz, wi + dw, seed))
    };

    let c000 = lerp(val(0, 0, 0, 0), val(1, 0, 0, 0), uu);
    let c100 = lerp(val(0, 1, 0, 0), val(1, 1, 0, 0), uu);
    let c010 = lerp(val(0, 0, 1, 0), val(1, 0, 1, 0), uu);
    let c110 = lerp(val(0, 1, 1, 0), val(1, 1, 1, 0), uu);
    let c001 = lerp(val(0, 0, 0, 1), val(1, 0, 0, 1), uu);
    let c101 = lerp(val(0, 1, 0, 1), val(1, 1, 0, 1), uu);
    let c011 = lerp(val(0, 0, 1, 1), val(1, 0, 1, 1), uu);
    let c111 = lerp(val(0, 1, 1, 1), val(1, 1, 1, 1), uu);

    let d00 = lerp(c000, c100, vv);
    let d10 = lerp(c010, c110, vv);
    let d01 = lerp(c001, c101, vv);
    let d11 = lerp(c011, c111, vv);

    lerp(lerp(d00, d10, ss), lerp(d01, d11, ss), tt)
}

/// Toroidal multi-octave Perlin FBM returning normalized [0, 1].
pub fn torus_fbm(u: f32, v: f32, fx: f32, fy: f32, octaves: u32, seed: u64) -> f32 {
    let octs = octaves.clamp(1, 10);
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut cur_fx = fx;
    let mut cur_fy = fy;
    for i in 0..octs {
        let s = hash_u64(seed ^ (i as u64).wrapping_mul(0x517C_C1B7));
        sum += torus_perlin(u, v, cur_fx, cur_fy, s) * amp;
        norm += amp;
        amp *= 0.5;
        cur_fx *= 2.0;
        cur_fy *= 2.0;
    }
    (sum / norm.max(1e-6) * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// Toroidal ridged FBM returning crisp [0, 1] ridges.
pub fn torus_ridged_fbm(u: f32, v: f32, fx: f32, fy: f32, octaves: u32, seed: u64) -> f32 {
    let octs = octaves.clamp(1, 10);
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut cur_fx = fx;
    let mut cur_fy = fy;
    for i in 0..octs {
        let s = hash_u64(seed ^ (i as u64).wrapping_mul(0x9E37_79B9));
        let n = 1.0 - torus_perlin(u, v, cur_fx, cur_fy, s).abs();
        sum += n * n * amp;
        norm += amp;
        amp *= 0.5;
        cur_fx *= 2.0;
        cur_fy *= 2.0;
    }
    (sum / norm.max(1e-6)).clamp(0.0, 1.0)
}

/// Toroidal domain warp offset `(du, dv)`.
#[inline]
pub fn torus_warp(u: f32, v: f32, freq: f32, amp: f32, octaves: u32, seed: u64) -> (f32, f32) {
    let dx = torus_fbm(u, v, freq, freq, octaves, hash_u64(seed ^ 0x1111_2222)) - 0.5;
    let dy = torus_fbm(u, v, freq, freq, octaves, hash_u64(seed ^ 0x3333_4444)) - 0.5;
    (u + dx * amp, v + dy * amp)
}

#[derive(Debug, Clone, Copy)]
pub struct VoronoiSample {
    /// Distance to nearest feature point (in cell units, ~0..1)
    pub f1: f32,
    /// Distance to second nearest feature point (in cell units)
    pub f2: f32,
    /// Crack / border distance: perpendicular distance to Voronoi bisecting edge (smooth, uniform width!)
    pub edge: f32,
    /// Deterministic cell hash in [0, 1)
    pub cell_hash: f32,
    /// Deterministic secondary cell hash in [0, 1)
    pub cell_hash2: f32,
    /// Offset vector from nearest feature point in cell units
    pub rel: [f32; 2],
}

/// Exact periodic toroidal Voronoi / Worley generator with integer cell counts `px`, `py`.
/// Includes accurate IQ-style perpendicular edge distance for razor-clean mortar/cracks.
pub fn torus_voronoi(u: f32, v: f32, px: i32, py: i32, jitter: f32, seed: u64) -> VoronoiSample {
    let px = px.max(1);
    let py = py.max(1);
    let jitter = jitter.clamp(0.0, 1.0);

    let x = u.rem_euclid(1.0) * px as f32;
    let y = v.rem_euclid(1.0) * py as f32;

    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;

    let mut f1_sq = 1e9f32;
    let mut f2_sq = 1e9f32;
    let mut mr = [0.0f32; 2];
    let mut m_hash = 0u64;

    for oy in -1..=1 {
        for ox in -1..=1 {
            let h = hash2_wrap(ix + ox, iy + oy, px, py, seed);
            let jx = 0.5 + (hash_to_f32(h) - 0.5) * jitter;
            let jy = 0.5 + (hash_to_f32(hash_u64(h ^ 0xD6E8_FEB8_6659_FD93)) - 0.5) * jitter;
            let rx = ox as f32 + jx - fx;
            let ry = oy as f32 + jy - fy;
            let d2 = rx * rx + ry * ry;
            if d2 < f1_sq {
                f2_sq = f1_sq;
                f1_sq = d2;
                mr = [rx, ry];
                m_hash = h;
            } else if d2 < f2_sq {
                f2_sq = d2;
            }
        }
    }

    // Second pass for exact perpendicular distance to closest Voronoi cell border
    let mut min_edge = 1e9f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let h = hash2_wrap(ix + ox, iy + oy, px, py, seed);
            if h == m_hash {
                continue;
            }
            let jx = 0.5 + (hash_to_f32(h) - 0.5) * jitter;
            let jy = 0.5 + (hash_to_f32(hash_u64(h ^ 0xD6E8_FEB8_6659_FD93)) - 0.5) * jitter;
            let rx = ox as f32 + jx - fx;
            let ry = oy as f32 + jy - fy;
            let diff_x = rx - mr[0];
            let diff_y = ry - mr[1];
            let len = (diff_x * diff_x + diff_y * diff_y).sqrt();
            if len > 1e-6 {
                let mid_x = 0.5 * (mr[0] + rx);
                let mid_y = 0.5 * (mr[1] + ry);
                let d = (mid_x * diff_x + mid_y * diff_y) / len;
                if d < min_edge {
                    min_edge = d;
                }
            }
        }
    }

    VoronoiSample {
        f1: f1_sq.sqrt(),
        f2: f2_sq.sqrt(),
        edge: if min_edge > 1e8 {
            (f2_sq.sqrt() - f1_sq.sqrt()).max(0.0)
        } else {
            min_edge.max(0.0)
        },
        cell_hash: hash_to_f32(m_hash),
        cell_hash2: hash_to_f32(hash_u64(m_hash ^ 0x9E37_79B9_7F4A_7C15)),
        rel: [-mr[0], -mr[1]],
    }
}

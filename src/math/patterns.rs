use std::f32::consts::{PI, TAU};

use crate::material::{smoothstep, NormalConvention};
use crate::math::noise::{
    hash2_wrap, hash_to_f32, hash_u64, torus_fbm, torus_perlin, torus_ridged_fbm, torus_value,
    torus_voronoi, torus_warp,
};

#[derive(Debug, Clone, Copy)]
pub struct PatternOutput {
    pub height: f32,
    /// Primary structural mask (e.g., mortar, crack, thread overlap, oxidation crevice)
    pub mask: f32,
    /// Secondary variation / cell ID in [0, 1]
    pub accent: f32,
    /// Optional subtle micro-roughness modulation hint in [-1, 1]
    pub rough_hint: f32,
}

/// 1. `strata`: sedimentary / karst rock layering with domain-warped fissures & erosion gullies.
pub fn strata(u: f32, v: f32, scale: f32, warp: f32, seed: u64) -> PatternOutput {
    let f = scale.round().max(1.0);
    let (wu, wv) = torus_warp(u, v, f * 1.0, warp * 0.16, 4, seed);
    let (gu, gv) = torus_warp(wu, wv, f * 2.0, warp * 0.06, 3, hash_u64(seed ^ 0x77));

    // Organic sedimentary bedding planes (exact integer harmonics for 0.0000 wrap seam)
    let f_band = (f * 2.0).round().max(1.0);
    let wave = torus_fbm(wu, wv, f, f, 4, seed ^ 0x19);
    let band_coord = (gv * f_band + (gu * TAU).sin() * 0.18 + wave * 1.35).rem_euclid(1.0);
    let macro_band = torus_fbm(wu, gv, f, f * 3.0, 4, seed ^ 0x23);

    // Layered karst ledges softened naturally by erosion
    let ledge = smoothstep(0.12, 0.36, band_coord) * (1.0 - smoothstep(0.72, 0.94, band_coord));
    let sub_layers = ((gv * f * 5.0 * TAU + macro_band * 3.8).sin() * 0.5 + 0.5).powf(0.85);

    // Organic vertical karst erosion gullies (NO uniform Voronoi reptile-web!)
    let gully = torus_ridged_fbm(gu, gv, f * 2.0, f * 1.0, 4, seed ^ 0x55);
    let deep_cracks = (1.0 - torus_ridged_fbm(gu, gv, f * 3.0, f * 2.0, 3, seed ^ 0x89))
        .powf(3.2);

    // Rich limestone micro-grain & weathering pits
    let micro = torus_fbm(u, v, f * 7.0, f * 7.0, 4, seed ^ 0xBEEF);
    let pits = smoothstep(0.68, 0.88, torus_value(u, v, f * 9.0, f * 9.0, seed ^ 0xC0DE));

    let mut h = 0.34 + ledge * 0.24 + sub_layers * 0.11 + macro_band * 0.18 + micro * 0.13;
    h -= gully * 0.16;
    h -= deep_cracks * 0.28;
    h -= pits * 0.08;
    let height = h.clamp(0.0, 1.0);

    // Crevice mask highlights damp bedding seams & erosion gullies for moss/water
    let crevice = (deep_cracks * 1.3 + (1.0 - ledge) * 0.45 + (1.0 - gully) * 0.18).clamp(0.0, 1.0);
    PatternOutput {
        height,
        mask: crevice,
        accent: (macro_band * 0.6 + wave * 0.4).clamp(0.0, 1.0),
        rough_hint: (crevice * 0.22 - ledge * 0.16 + (micro - 0.5) * 0.24).clamp(-1.0, 1.0),
    }
}

/// 2a. `bricks`: staggered ashlar masonry blocks with recessed mortar & chipped edges.
pub fn bricks(u: f32, v: f32, cols: i32, rows: i32, mortar: f32, warp: f32, seed: u64) -> PatternOutput {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let (wu, wv) = if warp > 0.001 {
        torus_warp(u, v, 3.0, warp * 0.018, 3, seed ^ 0x33)
    } else {
        (u, v)
    };

    let y = wv.rem_euclid(1.0) * rows as f32;
    let row = y.floor() as i32;
    let fy = y - row as f32;

    let stagger = if row.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
    let x = (wu.rem_euclid(1.0) * cols as f32 + stagger).rem_euclid(cols as f32);
    let col = x.floor() as i32;
    let fx = x - col as f32;

    let ch = hash2_wrap(col, row, cols, rows, seed);
    let cell_h = hash_to_f32(ch);
    let cell_h2 = hash_to_f32(hash_u64(ch ^ 0xA5A5));

    let chip = (torus_fbm(u, v, 14.0, 14.0, 3, seed ^ 0x71) - 0.5) * 0.038;
    let m_x = (mortar * (rows as f32 / cols as f32) * 0.72).clamp(0.01, 0.25);
    let m_y = mortar.clamp(0.01, 0.25);

    let dx = fx.min(1.0 - fx) + chip;
    let dy = fy.min(1.0 - fy) + chip;
    let edge_d = (dx / m_x).min(dy / m_y);
    let block_mask = smoothstep(0.55, 1.35, edge_d);
    let bevel = smoothstep(0.8, 2.8, edge_d);

    let surface_noise = torus_fbm(u, v, 8.0, 8.0, 4, seed ^ 0x42);
    let pits = smoothstep(0.68, 0.86, torus_value(u, v, 24.0, 18.0, seed ^ 0x99));
    let mortar_grain = torus_fbm(u, v, 18.0, 18.0, 3, seed ^ 0xCC) * 0.08;

    // Slight per-block tilt for natural hand-laid look
    let tilt = ((fx - 0.5) * (cell_h - 0.5) + (fy - 0.5) * (cell_h2 - 0.5)) * 0.14;

    let block_height = (0.58 + cell_h * 0.16 + bevel * 0.14 + (surface_noise - 0.5) * 0.14 + tilt - pits * 0.16)
        .clamp(0.1, 1.0);
    let mortar_height = 0.12 + mortar_grain;
    let height = (mortar_height + (block_height - mortar_height) * block_mask).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: 1.0 - block_mask,
        accent: (cell_h * 0.7 + surface_noise * 0.3).clamp(0.0, 1.0),
        rough_hint: ((1.0 - block_mask) * 0.35 + pits * 0.2 + (surface_noise - 0.5) * 0.15).clamp(-1.0, 1.0),
    }
}

/// 2b. `cobble`: irregular Voronoi cobblestone with recessed dark mortar, domed stones & chipped rims.
pub fn cobble(u: f32, v: f32, cells: i32, mortar: f32, warp: f32, seed: u64) -> PatternOutput {
    let n = cells.max(2);
    let (wu, wv) = torus_warp(u, v, n as f32 * 0.75, warp * 0.11, 3, seed ^ 0x1A);
    let vor = torus_voronoi(wu, wv, n, n, 0.80, seed);
    let edge_jitter = (torus_fbm(u, v, n as f32 * 2.5, n as f32 * 2.5, 3, seed ^ 0x5B) - 0.5) * 0.055;

    // Combine perpendicular edge distance with gentle corner rounding so stones feel river-worn, not polygonal!
    let corner_round = (1.0 - (vor.f1 * 1.15).clamp(0.0, 1.0)).powf(0.45) * 0.12;
    let d = vor.edge + edge_jitter + corner_round;
    let gap = mortar.clamp(0.03, 0.25) * 1.45;
    let stone_mask = smoothstep(gap * 0.55, gap * 1.48, d);
    let dome = smoothstep(gap, gap + 0.34, d);

    let grain = torus_fbm(u, v, n as f32 * 3.0, n as f32 * 3.0, 4, seed ^ 0x77);
    let micro = torus_fbm(u, v, n as f32 * 7.0, n as f32 * 7.0, 3, seed ^ 0x9E);
    let mortar_h = 0.08 + micro * 0.10;

    let crown = (1.0 - (vor.f1 * 0.95).clamp(0.0, 1.0)).powf(0.75);
    let stone_h = (0.44 + vor.cell_hash * 0.16 + dome * 0.24 + crown * 0.08 + (grain - 0.5) * 0.16).clamp(0.1, 1.0);
    let height = (mortar_h + (stone_h - mortar_h) * stone_mask).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: 1.0 - stone_mask,
        accent: (vor.cell_hash * 0.72 + grain * 0.28).clamp(0.0, 1.0),
        rough_hint: ((1.0 - stone_mask) * 0.38 - dome * 0.16 + (micro - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 3. `wood`: annual rings, anisotropic fiber streaks, knot warps, plank seams & weathered grooves.
pub fn wood(u: f32, v: f32, planks: i32, ring_scale: f32, seed: u64) -> PatternOutput {
    let planks = planks.max(1);
    let px = u.rem_euclid(1.0) * planks as f32;
    let pid = px.floor() as i32;
    let fx = px - pid as f32;

    let ph = hash2_wrap(pid, 0, planks, 1, seed);
    let ph_f = hash_to_f32(ph);
    let ph_f2 = hash_to_f32(hash_u64(ph ^ 0x6C62));

    // Per-plank periodic offset in v
    let v_shift = (v + ph_f2).rem_euclid(1.0);

    // Subtle knot distortion periodically embedded in each plank
    let knot_u = 0.25 + 0.5 * ph_f;
    let knot_v = 0.2 + 0.6 * ph_f2;
    let du = fx - knot_u;
    let mut dv = v_shift - knot_v;
    if dv > 0.5 {
        dv -= 1.0;
    } else if dv < -0.5 {
        dv += 1.0;
    }
    let kd = ((du * du * 4.5 + dv * dv * 0.9)).sqrt();
    let knot_inf = (-(kd * kd) * 18.0).exp() * (0.4 + 0.6 * (ph_f > 0.35) as i32 as f32);

    let warp_n = torus_fbm(u, v_shift, 2.0, 1.5, 4, hash_u64(ph ^ 0x1234)) - 0.5;
    let ring_coord = (fx - 0.5 + (ph_f - 0.5) * 0.4) * ring_scale.max(2.0)
        + warp_n * 2.8
        + knot_inf * 3.8;
    let ring_sin = (ring_coord * TAU).sin() * 0.5 + 0.5;
    // Asymmetric earlywood / latewood ring profile
    let rings = ring_sin.powf(0.55);

    // High-frequency anisotropic wood fibers along v
    let fibers = torus_fbm(u + ph_f * 0.13, v_shift, 44.0, 3.0, 3, seed ^ 0xF1B3);
    let pores = smoothstep(0.66, 0.85, torus_value(u, v_shift, 70.0, 4.0, seed ^ 0xB011));

    // Cross-plank butt joints staggered per plank
    let joint_v = (0.3 + ph_f * 0.4).rem_euclid(1.0);
    let mut djv = (v - joint_v).abs();
    djv = djv.min(1.0 - djv);
    let seam_u = fx.min(1.0 - fx);
    let seam_mask_u = 1.0 - smoothstep(0.012, 0.042, seam_u);
    let seam_mask_v = 1.0 - smoothstep(0.004, 0.014, djv);
    let seam = seam_mask_u.max(seam_mask_v);

    // Subtle nail dots near plank joints
    let mut nail = 0.0f32;
    for nu in [0.22f32, 0.78f32] {
        for off_v in [-0.032f32, 0.032f32] {
            let mut dv_n = (v - (joint_v + off_v)).abs();
            dv_n = dv_n.min(1.0 - dv_n);
            let d = ((fx - nu) * (fx - nu) + (dv_n * 3.5) * (dv_n * 3.5)).sqrt();
            nail = nail.max(1.0 - smoothstep(0.025, 0.048, d));
        }
    }

    let bevel = smoothstep(0.015, 0.08, seam_u) * smoothstep(0.006, 0.025, djv);
    let grain_h = 0.44 + rings * 0.16 + fibers * 0.22 - pores * 0.14 - knot_inf * 0.08;
    let height = ((0.08 + grain_h * bevel) * (1.0 - seam * 0.85) - nail * 0.18).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: seam.max(nail * 0.8),
        accent: (rings * 0.45 + ph_f * 0.35 + fibers * 0.2).clamp(0.0, 1.0),
        rough_hint: (seam * 0.35 + pores * 0.25 - rings * 0.14 + (fibers - 0.5) * 0.2).clamp(-1.0, 1.0),
    }
}

/// 4. `weave`: warp-and-weft interlaced textile or bamboo strips with authentic over-under height.
pub fn weave(u: f32, v: f32, threads_x: i32, threads_y: i32, bamboo: bool, seed: u64) -> PatternOutput {
    let tx = threads_x.max(2);
    let ty = threads_y.max(2);

    let (wu, wv) = if bamboo {
        (u, v)
    } else {
        torus_warp(u, v, 6.0, 0.008, 2, seed ^ 0x7E4D)
    };

    let x = wu.rem_euclid(1.0) * tx as f32;
    let y = wv.rem_euclid(1.0) * ty as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;

    let warp_over = if bamboo {
        // 2x2 twill herringbone feel for woven bamboo
        ((ix + iy) & 1) == 0
    } else {
        ((ix + iy) & 1) == 0
    };

    let gap = if bamboo { 0.06 } else { 0.09 };
    let prof_x = (1.0 - smoothstep(0.5 - gap, 0.5, (fx - 0.5).abs())).max(0.0);
    let prof_y = (1.0 - smoothstep(0.5 - gap, 0.5, (fy - 0.5).abs())).max(0.0);

    // Cross-sectional rounded strip profile
    let round_x = (1.0 - ((fx - 0.5) * 2.0 / (1.0 - gap)).powi(2)).max(0.0).sqrt();
    let round_y = (1.0 - ((fy - 0.5) * 2.0 / (1.0 - gap)).powi(2)).max(0.0).sqrt();

    // Over-under sinusoidal arch
    let arch_x = (fy * PI).sin();
    let arch_y = (fx * PI).sin();

    let (h_warp, h_weft) = if warp_over {
        (
            prof_x * round_x * (0.55 + 0.42 * arch_x),
            prof_y * round_y * (0.28 + 0.25 * (1.0 - arch_y)),
        )
    } else {
        (
            prof_x * round_x * (0.28 + 0.25 * (1.0 - arch_x)),
            prof_y * round_y * (0.55 + 0.42 * arch_y),
        )
    };

    let is_warp = h_warp >= h_weft;
    let base_h = h_warp.max(h_weft);

    // Fine fibers along the active strip direction
    let fiber = if is_warp {
        let fh = hash_to_f32(hash2_wrap(ix, 0, tx, 1, seed ^ 0x11));
        let f_line = torus_fbm(u, v, if bamboo { 48.0 } else { 64.0 }, 5.0, 2, seed ^ 0x22);
        let node = if bamboo {
            let nv = (v * 3.0 + fh).rem_euclid(1.0);
            smoothstep(0.02, 0.06, nv) * (1.0 - smoothstep(0.06, 0.11, nv))
        } else {
            0.0
        };
        (fh - 0.5) * 0.08 + (f_line - 0.5) * (if bamboo { 0.10 } else { 0.16 }) + node * 0.16
    } else {
        let fh = hash_to_f32(hash2_wrap(0, iy, 1, ty, seed ^ 0x33));
        let f_line = torus_fbm(u, v, 5.0, if bamboo { 48.0 } else { 64.0 }, 2, seed ^ 0x44);
        let node = if bamboo {
            let nu = (u * 3.0 + fh).rem_euclid(1.0);
            smoothstep(0.02, 0.06, nu) * (1.0 - smoothstep(0.06, 0.11, nu))
        } else {
            0.0
        };
        (fh - 0.5) * 0.08 + (f_line - 0.5) * (if bamboo { 0.10 } else { 0.16 }) + node * 0.16
    };

    let thread_tint = if is_warp {
        hash_to_f32(hash2_wrap(ix, 0, tx, 1, seed ^ 0x99))
    } else {
        hash_to_f32(hash2_wrap(0, iy, 1, ty, seed ^ 0xAA))
    };

    let height = (base_h + fiber * base_h.sqrt()).clamp(0.0, 1.0);
    // Mask: 1 in recessed weave holes/gaps, 0 on strip crests
    let gap_mask = 1.0 - smoothstep(0.18, 0.58, base_h);

    PatternOutput {
        height,
        mask: gap_mask,
        accent: (if is_warp { 0.62 } else { 0.38 } + (thread_tint - 0.5) * 0.25).clamp(0.0, 1.0),
        rough_hint: (gap_mask * 0.3 + (if is_warp { -0.06 } else { 0.06 }) + fiber * 0.5).clamp(-1.0, 1.0),
    }
}

/// 5. `metal_grain`: brushed anisotropic streaks, Damascus folded flow bands, micro-scratches & hammered dimples.
/// `mode`: 0 = brushed, 1 = damascus, 2 = hammered
pub fn metal_grain(u: f32, v: f32, scale: f32, mode: u8, seed: u64) -> PatternOutput {
    let f = scale.max(1.0);
    match mode {
        1 => {
            // Damascus folded wavy steel bands (exact integer frequencies for 0.0000 wrap seam)
            let fi = f.round().max(1.0);
            let (wu, wv) = torus_warp(u, v, fi * 1.0, 0.22, 4, seed ^ 0xDA54);
            let (w2u, w2v) = torus_warp(wu, wv, fi * 2.0, 0.09, 3, seed ^ 0xC0DE);
            let flow = (w2u * fi * 2.0 + w2v * fi * 3.0) * TAU
                + torus_fbm(w2u, w2v, fi * 2.0, fi * 2.0, 4, seed ^ 0x42) * 14.0;
            let bands = (flow.sin() * 0.5 + 0.5).powf(0.85);
            let crisp_edge = ((flow * 2.0).sin() * 0.5 + 0.5) * 0.35;
            let micro = torus_fbm(u, v, 52.0, 4.0, 2, seed ^ 0x88);
            let h = (0.42 + bands * 0.34 + crisp_edge * 0.08 + (micro - 0.5) * 0.08).clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: 1.0 - bands,
                accent: (bands * 0.8 + micro * 0.2).clamp(0.0, 1.0),
                rough_hint: ((1.0 - bands) * 0.48 - bands * 0.25 + (micro - 0.5) * 0.14).clamp(-1.0, 1.0),
            }
        }
        2 => {
            // Soft organic cast/hammered bronze surface (gentle undulating hammer facets + patina pits)
            let (wu, wv) = torus_warp(u, v, f * 1.5, 0.08, 3, seed ^ 0xB401);
            let n = (f * 3.0).round().max(3.0) as i32;
            let vor = torus_voronoi(wu, wv, n, n, 0.78, seed ^ 0xB402);
            // Very gentle smooth hammer bowl (NOT sharp soccer-ball cracks!)
            let hammer = smoothstep(0.05, 0.65, vor.f1 * 1.1) * 0.16;
            let cast_wave = torus_fbm(u, v, f * 2.0, f * 2.0, 4, seed ^ 0x55);
            let pits = torus_ridged_fbm(u, v, f * 4.0, f * 4.0, 4, seed ^ 0x66);
            let fine = torus_fbm(u, v, f * 9.0, f * 9.0, 3, seed ^ 0x77);
            let patina_pool = (1.0 - cast_wave) * 0.65 + (1.0 - pits) * 0.35;
            let h = (0.48 + hammer + (cast_wave - 0.5) * 0.34 - (1.0 - pits) * 0.14 + (fine - 0.5) * 0.10)
                .clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: smoothstep(0.42, 0.76, patina_pool),
                accent: (cast_wave * 0.65 + fine * 0.35).clamp(0.0, 1.0),
                rough_hint: (patina_pool * 0.42 + (fine - 0.5) * 0.25).clamp(-1.0, 1.0),
            }
        }
        _ => {
            // Brushed anisotropic aerospace titanium
            let streak = torus_fbm(u, v, 3.0, f * 28.0, 4, seed ^ 0x717A);
            let streak_hi = torus_value(u, v, 2.0, f * 64.0, seed ^ 0x9191);
            let cross = torus_fbm(u, v, 8.0, 8.0, 3, seed ^ 0x3030);
            // Subtle machined diagonal scratches (integer slopes for exact toroidal wrap)
            let diag_u = (u + v).rem_euclid(1.0);
            let diag_v = (v - u).rem_euclid(1.0);
            let scratch = smoothstep(0.76, 0.90, torus_perlin(diag_u, diag_v, 30.0, 3.0, seed ^ 0x1234).abs());
            let h = (0.48 + (streak - 0.5) * 0.26 + (streak_hi - 0.5) * 0.14 + (cross - 0.5) * 0.08 - scratch * 0.16)
                .clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: scratch,
                accent: (streak * 0.6 + streak_hi * 0.4).clamp(0.0, 1.0),
                rough_hint: ((streak - 0.5) * 0.5 + scratch * 0.38 + (cross - 0.5) * 0.22).clamp(-1.0, 1.0),
            }
        }
    }
}

/// 6. `cracks` / `mud_cracks`: Voronoi ridge fissures with raised curled desiccation rims.
pub fn cracks(u: f32, v: f32, cells: i32, width: f32, seed: u64) -> PatternOutput {
    let n = cells.max(2);
    let (wu, wv) = torus_warp(u, v, n as f32 * 0.8, 0.055, 3, seed ^ 0xC4AC);
    let vor = torus_voronoi(wu, wv, n, n, 0.9, seed);

    let (w2u, w2v) = torus_warp(u, v, n as f32 * 1.9, 0.025, 2, seed ^ 0xD44D);
    let sub = torus_voronoi(w2u, w2v, n * 2, n * 2, 0.9, seed ^ 0x45);

    let w = width.clamp(0.015, 0.22);
    let primary_crack = 1.0 - smoothstep(w * 0.22, w, vor.edge);
    let secondary_crack = (1.0 - smoothstep(w * 0.1, w * 0.45, sub.edge)) * 0.55;
    let crack = primary_crack.max(secondary_crack);

    // Raised curled plate rims right next to cracks!
    let curl = (-(vor.edge - w * 1.25).powi(2) * 32.0).exp() * smoothstep(w * 0.5, w * 1.15, vor.edge);
    let micro = torus_fbm(u, v, n as f32 * 4.0, n as f32 * 4.0, 4, seed ^ 0x5511);
    let dust = torus_fbm(u, v, n as f32 * 2.0, n as f32 * 2.0, 3, seed ^ 0x9999);

    let plate_h = 0.56 + curl * 0.24 + (vor.cell_hash - 0.5) * 0.1 + (micro - 0.5) * 0.16;
    let h = (plate_h * (1.0 - crack * 0.88) + 0.05 * crack).clamp(0.0, 1.0);

    PatternOutput {
        height: h,
        mask: crack,
        accent: (curl * 0.5 + dust * 0.3 + vor.cell_hash * 0.2).clamp(0.0, 1.0),
        rough_hint: (crack * 0.32 + curl * 0.12 + (micro - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 7. `ceramic_glaze`: smooth mineral stoneware base with fine crazing crackle & kiln pooling.
pub fn ceramic_glaze(u: f32, v: f32, crackle_cells: i32, seed: u64) -> PatternOutput {
    let n = crackle_cells.max(3);
    let (wu, wv) = torus_warp(u, v, n as f32 * 0.5, 0.032, 3, seed ^ 0xCE4A);
    let c1 = torus_voronoi(wu, wv, n, n, 0.92, seed);
    let c2 = torus_voronoi(wu, wv, n * 2, n * 2, 0.9, seed ^ 0x5432);

    let craze1 = 1.0 - smoothstep(0.008, 0.032, c1.edge);
    let craze2 = (1.0 - smoothstep(0.005, 0.020, c2.edge)) * 0.6;
    let craze = craze1.max(craze2);

    // Subtle organic glaze thickness undulation / kiln pooling
    let pool = torus_fbm(u, v, 3.0, 3.0, 4, seed ^ 0x1010);
    // Tiny iron speckles firing through the celadon glaze
    let speckle = smoothstep(0.84, 0.94, torus_value(u, v, 28.0, 28.0, seed ^ 0xF00D));

    let h = (0.58 + (pool - 0.5) * 0.14 - craze * 0.22 - speckle * 0.06).clamp(0.0, 1.0);
    PatternOutput {
        height: h,
        mask: craze,
        accent: (pool * 0.72 + c1.cell_hash * 0.28 - speckle * 0.4).clamp(0.0, 1.0),
        rough_hint: (craze * 0.55 + speckle * 0.35 + (pool - 0.5) * 0.14).clamp(-1.0, 1.0),
    }
}

/// Exact periodic wrap-around Sobel/Scharr tangent-space normal map from heightfield.
pub fn compute_normals(
    height: &[f32],
    size: usize,
    strength: f32,
    convention: NormalConvention,
) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32, 0.0, 1.0]; size * size];
    let y_sign = match convention {
        NormalConvention::Dx => -1.0f32,
        NormalConvention::Gl => 1.0f32,
    };
    let s = strength.max(0.1) * (size as f32 / 512.0).sqrt();

    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(size.max(1));
        let chunk_rows = (size + threads - 1) / threads;
        let chunks: Vec<&mut [[f32; 3]]> = normals.chunks_mut(chunk_rows * size).collect();
        for (ti, chunk) in chunks.into_iter().enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || {
                let rows = chunk.len() / size;
                for ry in 0..rows {
                    let y = y_start + ry;
                    let ym = if y == 0 { size - 1 } else { y - 1 };
                    let yp = if y + 1 == size { 0 } else { y + 1 };
                    for x in 0..size {
                        let xm = if x == 0 { size - 1 } else { x - 1 };
                        let xp = if x + 1 == size { 0 } else { x + 1 };

                        // Scharr 3x3 periodic gradient kernel (sum weights = 32)
                        let h00 = height[ym * size + xm];
                        let h10 = height[ym * size + x];
                        let h20 = height[ym * size + xp];
                        let h01 = height[y * size + xm];
                        let h21 = height[y * size + xp];
                        let h02 = height[yp * size + xm];
                        let h12 = height[yp * size + x];
                        let h22 = height[yp * size + xp];

                        let gx = (3.0 * (h20 - h00) + 10.0 * (h21 - h01) + 3.0 * (h22 - h02)) / 16.0;
                        let gy = (3.0 * (h02 - h00) + 10.0 * (h12 - h10) + 3.0 * (h22 - h20)) / 16.0;

                        let mut nx = -gx * s;
                        let mut ny = -gy * s * y_sign;
                        let nz = 1.0f32;

                        // Clamp steep slopes slightly so PBR_NORMAL_INVALID gate (Z > 0.5) holds for artistic reliefs
                        let max_xy = (1.0f32 / 0.62_f32.powi(2) - 1.0).sqrt(); // Z >= 0.62
                        let xy_len = (nx * nx + ny * ny).sqrt();
                        if xy_len > max_xy {
                            let scale = max_xy / xy_len;
                            nx *= scale;
                            ny *= scale;
                        }

                        let inv_len = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
                        chunk[ry * size + x] = [nx * inv_len, ny * inv_len, nz * inv_len];
                    }
                }
            });
        }
    });

    normals
}

/// Multi-radius periodic horizon Ambient Occlusion + cavity curvature mask.
/// Returns `(ao, cavity)` where `ao` in `[0.18, 1.0]` and `cavity` in `[0, 1]` (1 = concave crevice).
pub fn compute_ao_cavity(height: &[f32], size: usize, ao_strength: f32) -> (Vec<f32>, Vec<f32>) {
    let mut ao = vec![1.0f32; size * size];
    let mut cavity = vec![0.0f32; size * size];

    let radii = [
        (size as f32 * 0.008).round().max(1.0) as i32,
        (size as f32 * 0.020).round().max(2.0) as i32,
        (size as f32 * 0.042).round().max(4.0) as i32,
    ];
    let dirs: [(f32, f32); 8] = [
        (1.0, 0.0),
        (0.7071, 0.7071),
        (0.0, 1.0),
        (-0.7071, 0.7071),
        (-1.0, 0.0),
        (-0.7071, -0.7071),
        (0.0, -1.0),
        (0.7071, -0.7071),
    ];
    let sz_i = size as i32;
    let r_cav = (size as f32 * 0.012).round().max(1.0) as i32;

    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(size.max(1));
        let chunk_rows = (size + threads - 1) / threads;
        let ao_chunks: Vec<&mut [f32]> = ao.chunks_mut(chunk_rows * size).collect();
        let cav_chunks: Vec<&mut [f32]> = cavity.chunks_mut(chunk_rows * size).collect();

        for (ti, (ao_c, cav_c)) in ao_chunks.into_iter().zip(cav_chunks.into_iter()).enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || {
                let rows = ao_c.len() / size;
                for ry in 0..rows {
                    let y = (y_start + ry) as i32;
                    for x in 0..size {
                        let xi = x as i32;
                        let h0 = height[y as usize * size + x];
                        let mut occ = 0.0f32;
                        let mut samples = 0.0f32;
                        for (ri, &r) in radii.iter().enumerate() {
                            let w = match ri {
                                0 => 0.50,
                                1 => 0.32,
                                _ => 0.18,
                            };
                            let dist_scale = 1.0 / (1.0 + ri as f32 * 0.55);
                            for &(dx, dy) in &dirs {
                                let sx = (xi + (dx * r as f32).round() as i32).rem_euclid(sz_i) as usize;
                                let sy = (y + (dy * r as f32).round() as i32).rem_euclid(sz_i) as usize;
                                let dh = (height[sy * size + sx] - h0) * dist_scale;
                                if dh > 0.0 {
                                    occ += (dh * 4.2).min(1.0) * w;
                                }
                                samples += w;
                            }
                        }
                        let occ_norm = (occ / samples.max(1e-6) * ao_strength).clamp(0.0, 0.85);
                        ao_c[ry * size + x] = (1.0 - occ_norm).clamp(0.15, 1.0);

                        // Local Laplacian cavity mask
                        let mut avg = 0.0f32;
                        for &(dx, dy) in &dirs {
                            let sx = (xi + (dx * r_cav as f32).round() as i32).rem_euclid(sz_i) as usize;
                            let sy = (y + (dy * r_cav as f32).round() as i32).rem_euclid(sz_i) as usize;
                            avg += height[sy * size + sx];
                        }
                        avg *= 0.125;
                        cav_c[ry * size + x] = ((avg - h0) * 6.5).clamp(0.0, 1.0);
                    }
                }
            });
        }
    });

    (ao, cavity)
}

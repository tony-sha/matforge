use std::f32::consts::{PI, TAU};

use crate::material::{smoothstep, NormalConvention};
use crate::math::noise::{
    hash2_wrap, hash_to_f32, hash_u64, torus_fbm, torus_perlin, torus_ridged_fbm, torus_voronoi,
    torus_warp,
};

#[derive(Debug, Clone, Copy)]
pub struct PatternOutput {
    pub height: f32,
    pub mask: f32,
    pub accent: f32,
    pub rough_hint: f32,
}

/// 1. `strata`: rugged stratified karst cliff rock with angular ledges, fractures & runoff streaks.
/// Zero circular bubble pits, zero uniform Voronoi webs, exact 0.0000 toroidal wrap seam.
pub fn strata(u: f32, v: f32, scale: f32, warp: f32, seed: u64) -> PatternOutput {
    let f = scale.round().max(1.0);
    let (wu, wv) = torus_warp(u, v, f * 1.0, warp * 0.14, 3, seed);
    let (gu, gv) = torus_warp(wu, wv, f * 2.0, warp * 0.055, 2, hash_u64(seed ^ 0x77));

    // Irregular sedimentary strata shelves (multiple varied harmonics break repetition!)
    let wave_lo = torus_fbm(wu, wv, f * 1.0, f * 2.0, 3, seed ^ 0x19);
    let band_a = (gv * (f * 2.0) + wave_lo * 1.65).rem_euclid(1.0);
    let band_b = (gv * (f * 5.0) + torus_perlin(wu, wv, f * 2.0, f * 2.0, seed ^ 0x2B) * 0.85)
        .rem_euclid(1.0);
    let shelf_a = smoothstep(0.10, 0.24, band_a) * (1.0 - smoothstep(0.76, 0.94, band_a));
    let shelf_b = smoothstep(0.14, 0.30, band_b) * (1.0 - smoothstep(0.72, 0.92, band_b));

    // Sharp angular rock fracture facets via anisotropic ridged FBM
    let ridge_h = torus_ridged_fbm(gu, gv, f * 2.0, f * 5.0, 3, seed ^ 0x55);
    let ridge_v = torus_ridged_fbm(gu, gv, f * 5.0, f * 2.0, 3, seed ^ 0x89);
    let fracture = (1.0 - ridge_v).powf(2.6);

    // Fine mineral grit & chiseled rock micro-facets (no round pits!)
    let grit = torus_fbm(u, v, f * 10.0, f * 10.0, 3, seed ^ 0xBEEF);
    let micro_chisel = torus_ridged_fbm(u, v, f * 14.0, f * 8.0, 2, seed ^ 0xC0DE);

    // Vertical rainwater runoff streaks
    let runoff = smoothstep(
        0.52,
        0.84,
        torus_fbm(u, v, f * 5.0, f * 1.0, 3, seed ^ 0x7711),
    );

    let mut h = 0.28 + shelf_a * 0.22 + shelf_b * 0.10 + ridge_h * 0.22 + micro_chisel * 0.11 + grit * 0.08;
    h -= fracture * 0.30;
    let height = h.clamp(0.0, 1.0);

    // Mask captures crevices & damp horizontal bedding seams for micro-moss/moisture
    let crevice = (fracture * 1.1 + (1.0 - shelf_a) * 0.42 + (1.0 - shelf_b) * 0.22).clamp(0.0, 1.0);
    PatternOutput {
        height,
        mask: crevice,
        accent: (runoff * 0.65 + wave_lo * 0.35).clamp(0.0, 1.0),
        rough_hint: (crevice * 0.18 - runoff * 0.65 + (grit - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 2a. `bricks`: weathered ashlar masonry with warped edges, chipped micro-bevels & travertine pores.
pub fn bricks(u: f32, v: f32, cols: i32, rows: i32, mortar: f32, warp: f32, seed: u64) -> PatternOutput {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let (wu, wv) = if warp > 0.001 {
        torus_warp(u, v, 4.0, warp * 0.022, 3, seed ^ 0x33)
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

    // Multi-octave hand-chiseled edge wobble
    let chip = (torus_fbm(u, v, 16.0, 16.0, 3, seed ^ 0x71) - 0.5) * 0.052;
    let m_x = (mortar * (rows as f32 / cols as f32) * 0.72).clamp(0.01, 0.25);
    let m_y = mortar.clamp(0.01, 0.25);

    let dx = fx.min(1.0 - fx) + chip;
    let dy = fy.min(1.0 - fy) + chip;
    let edge_d = (dx / m_x).min(dy / m_y);
    let block_mask = smoothstep(0.55, 1.38, edge_d);
    let bevel = smoothstep(0.85, 2.9, edge_d);

    let stone_grain = torus_fbm(u, v, 10.0, 14.0, 3, seed ^ 0x42);
    // Elongated horizontal travertine sedimentary pores (smooth gradient noise — zero pixel-Tetris!)
    let (pu, pv) = torus_warp(u, v, 8.0, 0.025, 2, seed ^ 0x99A1);
    let pores = smoothstep(0.62, 0.80, torus_fbm(pu, pv, 12.0, 32.0, 2, seed ^ 0x99));
    let mortar_grain = torus_fbm(u, v, 24.0, 24.0, 2, seed ^ 0xCC) * 0.09;

    let tilt = ((fx - 0.5) * (cell_h - 0.5) + (fy - 0.5) * (cell_h2 - 0.5)) * 0.14;
    let block_height = (0.52 + cell_h * 0.20 + bevel * 0.14 + (stone_grain - 0.5) * 0.14 + tilt - pores * 0.22)
        .clamp(0.1, 1.0);
    let mortar_height = 0.12 + mortar_grain;
    let height = (mortar_height + (block_height - mortar_height) * block_mask).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: 1.0 - block_mask,
        accent: (cell_h * 0.62 + stone_grain * 0.38).clamp(0.0, 1.0),
        rough_hint: ((1.0 - block_mask) * 0.36 + pores * 0.26 + (stone_grain - 0.5) * 0.16).clamp(-1.0, 1.0),
    }
}

/// 2b. `cobble`: organic warped river-worn flagstones (breaks raw straight Voronoi polygons!).
pub fn cobble(u: f32, v: f32, cells: i32, mortar: f32, warp: f32, seed: u64) -> PatternOutput {
    let n = cells.max(2);
    // Multi-octave organic domain warp breaks straight polygon edges
    let (w1u, w1v) = torus_warp(u, v, n as f32 * 1.0, warp * 0.14, 3, seed ^ 0x1A);
    let (wu, wv) = torus_warp(w1u, w1v, n as f32 * 2.0, warp * 0.055, 2, seed ^ 0x3D);
    let vor = torus_voronoi(wu, wv, n, n, 0.84, seed);
    let edge_chip = (torus_fbm(u, v, n as f32 * 3.0, n as f32 * 3.0, 3, seed ^ 0x5B) - 0.5) * 0.08;

    let corner_round = (1.0 - (vor.f1 * 1.12).clamp(0.0, 1.0)).powf(0.45) * 0.16;
    let d = vor.edge + edge_chip + corner_round;
    let gap = mortar.clamp(0.03, 0.25) * 1.48;
    let stone_mask = smoothstep(gap * 0.52, gap * 1.45, d);
    let dome = smoothstep(gap, gap + 0.38, d);

    let grain = torus_fbm(u, v, n as f32 * 4.0, n as f32 * 4.0, 3, seed ^ 0x77);
    let micro = torus_ridged_fbm(u, v, n as f32 * 7.0, n as f32 * 7.0, 2, seed ^ 0x9E);
    let mortar_h = 0.08 + micro * 0.09;

    let crown = (1.0 - (vor.f1 * 0.92).clamp(0.0, 1.0)).powf(0.75);
    let stone_h = (0.42 + vor.cell_hash * 0.20 + dome * 0.24 + crown * 0.08 + (grain - 0.5) * 0.16).clamp(0.1, 1.0);
    let height = (mortar_h + (stone_h - mortar_h) * stone_mask).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: 1.0 - stone_mask,
        accent: (vor.cell_hash * 0.68 + grain * 0.32).clamp(0.0, 1.0),
        rough_hint: ((1.0 - stone_mask) * 0.40 - dome * 0.18 + (grain - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 3. `wood`: authentic weathered maritime planks with high-frequency fibers, splinters & caulked seams.
pub fn wood(u: f32, v: f32, planks: i32, ring_scale: f32, seed: u64) -> PatternOutput {
    let planks = planks.max(1);
    let px = u.rem_euclid(1.0) * planks as f32;
    let pid = px.floor() as i32;
    let fx = px - pid as f32;

    let ph = hash2_wrap(pid, 0, planks, 1, seed);
    let ph_f = hash_to_f32(ph);
    let ph_f2 = hash_to_f32(hash_u64(ph ^ 0x6C62));
    let v_shift = (v + ph_f2).rem_euclid(1.0);

    // Subtle localized knot warp
    let knot_u = 0.28 + 0.44 * ph_f;
    let knot_v = 0.22 + 0.56 * ph_f2;
    let du = fx - knot_u;
    let mut dv = v_shift - knot_v;
    if dv > 0.5 {
        dv -= 1.0;
    } else if dv < -0.5 {
        dv += 1.0;
    }
    let kd = (du * du * 5.0 + dv * dv * 0.85).sqrt();
    let knot_inf = (-(kd * kd) * 24.0).exp() * (0.3 + 0.7 * (ph_f > 0.45) as i32 as f32);

    // High-frequency organic longitudinal grain (no cartoon sine waves!)
    let fiber_warp = torus_fbm(u, v_shift, 4.0, 2.0, 3, hash_u64(ph ^ 0x1234)) - 0.5;
    let ring_raw = ((fx - 0.5 + (ph_f - 0.5) * 0.5) * ring_scale.max(2.0) + fiber_warp * 3.2 + knot_inf * 2.8)
        .rem_euclid(1.0);
    // Sharp earlywood/latewood transition
    let rings = smoothstep(0.08, 0.35, ring_raw) * (1.0 - smoothstep(0.75, 0.98, ring_raw));

    // Crisp fine wood fibers + weathered checks/splinters along v
    let fibers = torus_fbm(u + ph_f * 0.13, v_shift, 68.0, 4.0, 3, seed ^ 0xF1B3);
    let checks = (1.0 - torus_ridged_fbm(u + ph_f * 0.29, v_shift, 38.0, 3.0, 2, seed ^ 0xB011))
        .powf(3.0);

    // Clean caulked plank seams (phase offset by 0.5 plank keeps seam off tile borders!)
    let joint_v = (0.28 + ph_f * 0.44).rem_euclid(1.0);
    let mut djv = (v - joint_v).abs();
    djv = djv.min(1.0 - djv);
    let seam_u = fx.min(1.0 - fx);
    let seam_mask_u = 1.0 - smoothstep(0.014, 0.036, seam_u);
    let seam_mask_v = 1.0 - smoothstep(0.004, 0.011, djv);
    let seam = seam_mask_u.max(seam_mask_v);

    let bevel = smoothstep(0.014, 0.068, seam_u) * smoothstep(0.004, 0.020, djv);
    let plank_offset = (ph_f - 0.5) * 0.14;
    let grain_h = 0.48 + plank_offset + rings * 0.10 + (fibers - 0.5) * 0.26 - checks * 0.22 - knot_inf * 0.06;
    let height = (0.10 + grain_h * bevel * (1.0 - seam * 0.88)).clamp(0.0, 1.0);

    PatternOutput {
        height,
        mask: seam.max(checks * 0.7),
        accent: (ph_f * 0.42 + rings * 0.26 + fibers * 0.32).clamp(0.0, 1.0),
        rough_hint: (seam * 0.28 + checks * 0.34 - rings * 0.12 + (fibers - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 4. `weave`:
/// - `bamboo=true`: authentic **2x2 twill herringbone bamboo weave** (`((ix + iy) % 4) < 2`)
///   with fine longitudinal cane fibers, warm amber tonal jitter, and bamboo node ridges.
/// - `bamboo=false`: fine high-density hand-loomed textile weave with twisted fiber micro-noise
///   and organic slub variation (shifted by 0.5 thread so u=0/v=0 stays on smooth crest -> 0.00 seam!).
pub fn weave(u: f32, v: f32, threads_x: i32, threads_y: i32, bamboo: bool, seed: u64) -> PatternOutput {
    let tx = threads_x.max(2);
    let ty = threads_y.max(2);

    let (wu, wv) = if bamboo {
        (u, v)
    } else {
        torus_warp(u, v, 8.0, 0.005, 2, seed ^ 0x7E4D)
    };

    // Half-thread offset puts tile wrap boundaries cleanly on smooth strip crests!
    let x = (wu.rem_euclid(1.0) * tx as f32 + 0.5).rem_euclid(tx as f32);
    let y = (wv.rem_euclid(1.0) * ty as f32 + 0.5).rem_euclid(ty as f32);
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;

    // 2x2 twill herringbone for bamboo, classic plain weave with subtle organic slub for linen
    let warp_over = if bamboo {
        (ix + iy).rem_euclid(4) < 2
    } else {
        ((ix + iy) & 1) == 0
    };

    let gap = if bamboo { 0.055 } else { 0.08 };
    let prof_x = (1.0 - smoothstep(0.5 - gap, 0.5, (fx - 0.5).abs())).max(0.0);
    let prof_y = (1.0 - smoothstep(0.5 - gap, 0.5, (fy - 0.5).abs())).max(0.0);

    // Rounded bamboo cane / spun yarn cross-section
    let round_x = (1.0 - ((fx - 0.5) * 2.0 / (1.0 - gap)).powi(2)).max(0.0).sqrt();
    let round_y = (1.0 - ((fy - 0.5) * 2.0 / (1.0 - gap)).powi(2)).max(0.0).sqrt();

    // Smooth continuous twill/plain arch
    let phase_x = if bamboo {
        ((ix + iy).rem_euclid(4) as f32 * 0.5 + fy * 0.5) * PI
    } else {
        fy * PI
    };
    let phase_y = if bamboo {
        ((ix + iy).rem_euclid(4) as f32 * 0.5 + fx * 0.5) * PI
    } else {
        fx * PI
    };

    let (h_warp, h_weft) = if warp_over {
        (
            prof_x * round_x * (0.58 + 0.34 * phase_x.sin().abs()),
            prof_y * round_y * (0.30 + 0.22 * (1.0 - phase_y.sin().abs())),
        )
    } else {
        (
            prof_x * round_x * (0.30 + 0.22 * (1.0 - phase_x.sin().abs())),
            prof_y * round_y * (0.58 + 0.34 * phase_y.sin().abs()),
        )
    };

    let is_warp = h_warp >= h_weft;
    let base_h = h_warp.max(h_weft);

    // Fine directional fibers along the visible strip + authentic bamboo nodes
    let fiber = if is_warp {
        let fh = hash_to_f32(hash2_wrap(ix, 0, tx, 1, seed ^ 0x11));
        let f_line = torus_fbm(u, v, if bamboo { 96.0 } else { 128.0 }, 8.0, 2, seed ^ 0x22);
        let node = if bamboo {
            let nv = (v * 3.0 + fh).rem_euclid(1.0);
            smoothstep(0.02, 0.045, nv) * (1.0 - smoothstep(0.045, 0.08, nv))
        } else {
            0.0
        };
        (fh - 0.5) * 0.14 + (f_line - 0.5) * (if bamboo { 0.14 } else { 0.22 }) + node * 0.16
    } else {
        let fh = hash_to_f32(hash2_wrap(0, iy, 1, ty, seed ^ 0x33));
        let f_line = torus_fbm(u, v, 8.0, if bamboo { 96.0 } else { 128.0 }, 2, seed ^ 0x44);
        let node = if bamboo {
            let nu = (u * 3.0 + fh).rem_euclid(1.0);
            smoothstep(0.02, 0.045, nu) * (1.0 - smoothstep(0.045, 0.08, nu))
        } else {
            0.0
        };
        (fh - 0.5) * 0.14 + (f_line - 0.5) * (if bamboo { 0.14 } else { 0.22 }) + node * 0.16
    };

    let thread_tint = if is_warp {
        hash_to_f32(hash2_wrap(ix, 0, tx, 1, seed ^ 0x99))
    } else {
        hash_to_f32(hash2_wrap(0, iy, 1, ty, seed ^ 0xAA))
    };

    let height = (base_h + fiber * base_h.sqrt()).clamp(0.0, 1.0);
    let gap_mask = 1.0 - smoothstep(0.18, 0.58, base_h);

    PatternOutput {
        height,
        mask: gap_mask,
        accent: (if is_warp { 0.62 } else { 0.38 } + (thread_tint - 0.5) * 0.32).clamp(0.0, 1.0),
        rough_hint: (gap_mask * 0.28 + (if is_warp { -0.05 } else { 0.05 }) + fiber * 0.55).clamp(-1.0, 1.0),
    }
}

/// 5. `metal_grain`:
/// - `mode 0` (`brushed`): razor-fine unidirectional aerospace micro-brush streaks (`>= 96` in brush axis).
/// - `mode 1` (`damascus`): forged-flat swirling acid-etched high-contrast carbon & nickel bands.
/// - `mode 2` (`hammered`): multi-scale pitted antique bronze casting (zero Voronoi webs or 2x2 blobs).
pub fn metal_grain(u: f32, v: f32, scale: f32, mode: u8, seed: u64) -> PatternOutput {
    let f = scale.round().max(1.0);
    match mode {
        1 => {
            // Damascus forged-flat swirling acid-etched steel bands
            let (wu, wv) = torus_warp(u, v, f * 2.0, 0.18, 3, seed ^ 0xDA54);
            let (w2u, w2v) = torus_warp(wu, wv, f * 3.0, 0.08, 2, seed ^ 0xC0DE);
            let flow = (w2u * f * 2.0 + w2v * f * 3.0) * TAU
                + torus_fbm(w2u, w2v, f * 3.0, f * 3.0, 3, seed ^ 0x42) * 16.0;
            let bands = (flow.sin() * 0.5 + 0.5).powf(0.9);
            let micro = torus_fbm(u, v, 96.0, 6.0, 2, seed ^ 0x88);
            // Very subtle etched relief so blade stays forged-flat!
            let h = (0.48 + bands * 0.12 + (micro - 0.5) * 0.04).clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: 1.0 - bands,
                accent: (bands * 0.85 + micro * 0.15).clamp(0.0, 1.0),
                rough_hint: ((1.0 - bands) * 0.65 - bands * 0.35 + (micro - 0.5) * 0.12).clamp(-1.0, 1.0),
            }
        }
        2 => {
            // Cast antique bronze with multi-scale crevices & organic patina pools (zero 2x2 blobs!)
            let (wu, wv) = torus_warp(u, v, f * 2.0, 0.09, 3, seed ^ 0xB401);
            let macro_pat = torus_fbm(wu, wv, f * 3.0, f * 3.0, 4, seed ^ 0x55);
            let crevices = 1.0 - torus_ridged_fbm(wu, wv, f * 5.0, f * 5.0, 3, seed ^ 0x66);
            let fine_cast = torus_fbm(u, v, f * 12.0, f * 12.0, 3, seed ^ 0x77);
            // Smooth domain-warped gradient pitting (zero blocky pixel-Tetris or sharp 8px seam bursts!)
            let (pu, pv) = torus_warp(u, v, f * 4.0, 0.032, 2, seed ^ 0x88A1);
            let micro_pits = smoothstep(0.62, 0.84, torus_fbm(pu, pv, f * 10.0, f * 10.0, 2, seed ^ 0x88));

            let patina_pool = ((1.0 - macro_pat) * 0.55 + crevices * 0.45 + micro_pits * 0.25).clamp(0.0, 1.0);
            let h = (0.50 + (macro_pat - 0.5) * 0.22 - crevices * 0.20 + (fine_cast - 0.5) * 0.12 - micro_pits * 0.10)
                .clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: smoothstep(0.46, 0.78, patina_pool),
                accent: (macro_pat * 0.65 + fine_cast * 0.35).clamp(0.0, 1.0),
                rough_hint: (patina_pool * 0.48 + (fine_cast - 0.5) * 0.22).clamp(-1.0, 1.0),
            }
        }
        _ => {
            // High-frequency unidirectional aerospace brushed titanium (scale >= 96 in brush axis!)
            let streak_hi = torus_fbm(u, v, 3.0, (f * 36.0).max(96.0), 3, seed ^ 0x717A);
            let streak_ultra = torus_fbm(u, v, 2.0, (f * 48.0).max(96.0), 2, seed ^ 0x9191);
            let macro_sheen = torus_fbm(u, v, 6.0, 6.0, 2, seed ^ 0x3030);
            let diag_u = (u + v).rem_euclid(1.0);
            let diag_v = (v - u).rem_euclid(1.0);
            let scratch = smoothstep(0.80, 0.92, torus_perlin(diag_u, diag_v, 36.0, 3.0, seed ^ 0x1234).abs());
            let h = (0.50 + (streak_hi - 0.5) * 0.14 + (streak_ultra - 0.5) * 0.10 + (macro_sheen - 0.5) * 0.04 - scratch * 0.12)
                .clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: scratch,
                accent: (streak_hi * 0.55 + streak_ultra * 0.45).clamp(0.0, 1.0),
                rough_hint: ((streak_hi - 0.5) * 0.58 + scratch * 0.34 + (macro_sheen - 0.5) * 0.20).clamp(-1.0, 1.0),
            }
        }
    }
}

/// 6. `cracks` / `mud_cracks`: multi-octave warped desiccation fissures with chipped bevels & curled rims.
pub fn cracks(u: f32, v: f32, cells: i32, width: f32, seed: u64) -> PatternOutput {
    let n = cells.max(2);
    // Double domain warp removes straight polygonal Voronoi look!
    let (w1u, w1v) = torus_warp(u, v, n as f32 * 1.0, 0.095, 3, seed ^ 0xC4AC);
    let (wu, wv) = torus_warp(w1u, w1v, n as f32 * 2.0, 0.042, 2, seed ^ 0xA11E);
    let vor = torus_voronoi(wu, wv, n, n, 0.92, seed);

    let (w2u, w2v) = torus_warp(u, v, n as f32 * 2.0, 0.036, 2, seed ^ 0xD44D);
    let sub = torus_voronoi(w2u, w2v, n * 2, n * 2, 0.9, seed ^ 0x45);

    let chip = (torus_fbm(u, v, n as f32 * 5.0, n as f32 * 5.0, 2, seed ^ 0x7171) - 0.5) * 0.022;
    let w = width.clamp(0.015, 0.22);
    // Flat-bottomed, eroded multi-pixel bevel on terracotta crack walls eliminates 1px V-pinch spikes
    let primary_crack = 1.0 - smoothstep(w * 0.35, w * 1.45, vor.edge + chip);
    let secondary_crack = (1.0 - smoothstep(w * 0.20, w * 0.72, sub.edge + chip * 0.5)) * 0.36;
    let crack = primary_crack.max(secondary_crack);

    let curl = (-(vor.edge - w * 1.45).powi(2) * 24.0).exp() * smoothstep(w * 0.5, w * 1.25, vor.edge);
    let micro = torus_fbm(u, v, n as f32 * 6.0, n as f32 * 6.0, 3, seed ^ 0x5511);

    let plate_h = 0.54 + curl * 0.18 + (vor.cell_hash - 0.5) * 0.10 + (micro - 0.5) * 0.16;
    let h = (plate_h * (1.0 - crack * 0.72) + 0.12 * crack).clamp(0.0, 1.0);

    PatternOutput {
        height: h,
        mask: crack,
        accent: (curl * 0.45 + micro * 0.35 + vor.cell_hash * 0.20).clamp(0.0, 1.0),
        rough_hint: (crack * 0.32 + curl * 0.12 + (micro - 0.5) * 0.22).clamp(-1.0, 1.0),
    }
}

/// 7. `ceramic_glaze`: rich celadon/cobalt kiln glaze with delicate **hairline** crazing crackle.
pub fn ceramic_glaze(u: f32, v: f32, crackle_cells: i32, seed: u64) -> PatternOutput {
    let n = crackle_cells.max(3);
    let (wu, wv) = torus_warp(u, v, n as f32 * 1.0, 0.065, 3, seed ^ 0xCE4A);
    let c1 = torus_voronoi(wu, wv, n, n, 0.94, seed);
    let c2 = torus_voronoi(wu, wv, n * 2, n * 2, 0.92, seed ^ 0x5432);

    // Delicate hairline kiln crazing (smooth multi-pixel anti-aliased edge avoids 0.1225 roughness burst)
    let craze1 = 1.0 - smoothstep(0.005, 0.022, c1.edge);
    let craze2 = (1.0 - smoothstep(0.004, 0.015, c2.edge)) * 0.52;
    let craze = craze1.max(craze2);

    let pool = torus_fbm(u, v, 4.0, 4.0, 3, seed ^ 0x1010);
    // Smooth organic kiln iron speckles (zero blocky pixel-Tetris at 400% zoom!)
    let (su, sv) = torus_warp(u, v, 6.0, 0.03, 2, seed ^ 0xF011);
    let speckle = smoothstep(0.76, 0.88, torus_fbm(su, sv, 22.0, 22.0, 2, seed ^ 0xF00D));

    let h = (0.58 + (pool - 0.5) * 0.09 - craze * 0.10 - speckle * 0.04).clamp(0.0, 1.0);
    PatternOutput {
        height: h,
        mask: craze,
        accent: (pool * 0.72 + c1.cell_hash * 0.28 - speckle * 0.35).clamp(0.0, 1.0),
        rough_hint: (craze * 0.48 + speckle * 0.32 + (pool - 0.5) * 0.16).clamp(-1.0, 1.0),
    }
}

/// Fast periodic wrap-around Scharr tangent-space normal map from heightfield.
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
    let s = strength.max(0.05) * (size as f32 / 512.0).sqrt();
    let mask = size - 1;
    let pow2 = size.is_power_of_two();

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
                let max_xy = (1.0f32 / 0.62_f32.powi(2) - 1.0).sqrt();
                for ry in 0..rows {
                    let y = y_start + ry;
                    let ym = if pow2 { y.wrapping_sub(1) & mask } else if y == 0 { size - 1 } else { y - 1 };
                    let yp = if pow2 { (y + 1) & mask } else if y + 1 == size { 0 } else { y + 1 };
                    let row_m = ym * size;
                    let row_0 = y * size;
                    let row_p = yp * size;
                    for x in 0..size {
                        let xm = if pow2 { x.wrapping_sub(1) & mask } else if x == 0 { size - 1 } else { x - 1 };
                        let xp = if pow2 { (x + 1) & mask } else if x + 1 == size { 0 } else { x + 1 };

                        let h00 = height[row_m + xm];
                        let h10 = height[row_m + x];
                        let h20 = height[row_m + xp];
                        let h01 = height[row_0 + xm];
                        let h21 = height[row_0 + xp];
                        let h02 = height[row_p + xm];
                        let h12 = height[row_p + x];
                        let h22 = height[row_p + xp];

                        let gx = (3.0 * (h20 - h00) + 10.0 * (h21 - h01) + 3.0 * (h22 - h02)) * 0.0625;
                        let gy = (3.0 * (h02 - h00) + 10.0 * (h12 - h10) + 3.0 * (h22 - h20)) * 0.0625;

                        let mut nx = -gx * s;
                        let mut ny = -gy * s * y_sign;
                        let nz = 1.0f32;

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

/// Fast local Laplacian cavity mask for intermediate layer evaluation (zero redundant AO cost!).
pub fn compute_cavity_fast(height: &[f32], size: usize) -> Vec<f32> {
    let mut cavity = vec![0.0f32; size * size];
    let r = (size as f32 * 0.010).round().max(1.0) as usize;
    let mask = size - 1;
    let pow2 = size.is_power_of_two();

    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(size.max(1));
        let chunk_rows = (size + threads - 1) / threads;
        let chunks: Vec<&mut [f32]> = cavity.chunks_mut(chunk_rows * size).collect();
        for (ti, chunk) in chunks.into_iter().enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || {
                let rows = chunk.len() / size;
                for ry in 0..rows {
                    let y = y_start + ry;
                    let ym = if pow2 { y.wrapping_sub(r) & mask } else { (y + size - (r % size)) % size };
                    let yp = if pow2 { (y + r) & mask } else { (y + r) % size };
                    for x in 0..size {
                        let xm = if pow2 { x.wrapping_sub(r) & mask } else { (x + size - (r % size)) % size };
                        let xp = if pow2 { (x + r) & mask } else { (x + r) % size };
                        let h0 = height[y * size + x];
                        let avg = (height[y * size + xm]
                            + height[y * size + xp]
                            + height[ym * size + x]
                            + height[yp * size + x])
                            * 0.25;
                        chunk[ry * size + x] = ((avg - h0) * 7.5).clamp(0.0, 1.0);
                    }
                }
            });
        }
    });
    cavity
}

/// Fast multi-radius periodic horizon Ambient Occlusion + cavity curvature mask (final pass).
pub fn compute_ao_cavity(height: &[f32], size: usize, ao_strength: f32) -> (Vec<f32>, Vec<f32>) {
    let mut ao = vec![1.0f32; size * size];
    let mut cavity = vec![0.0f32; size * size];

    let r1 = (size as f32 * 0.008).round().max(1.0) as usize;
    let r2 = (size as f32 * 0.024).round().max(3.0) as usize;
    let mask = size - 1;
    let pow2 = size.is_power_of_two();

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
                let wrap = |a: isize| -> usize {
                    if pow2 {
                        (a as usize) & mask
                    } else {
                        a.rem_euclid(size as isize) as usize
                    }
                };
                for ry in 0..rows {
                    let y = (y_start + ry) as isize;
                    let ym1 = wrap(y - r1 as isize) * size;
                    let yp1 = wrap(y + r1 as isize) * size;
                    let ym2 = wrap(y - r2 as isize) * size;
                    let yp2 = wrap(y + r2 as isize) * size;
                    let y0 = y as usize * size;

                    for x in 0..size {
                        let xi = x as isize;
                        let h0 = height[y0 + x];

                        let xm1 = wrap(xi - r1 as isize);
                        let xp1 = wrap(xi + r1 as isize);
                        let xm2 = wrap(xi - r2 as isize);
                        let xp2 = wrap(xi + r2 as isize);

                        // Inner ring (8 taps)
                        let s0 = height[y0 + xm1];
                        let s1 = height[y0 + xp1];
                        let s2 = height[ym1 + x];
                        let s3 = height[yp1 + x];
                        let s4 = height[ym1 + xm1];
                        let s5 = height[ym1 + xp1];
                        let s6 = height[yp1 + xm1];
                        let s7 = height[yp1 + xp1];

                        let occ1 = (s0 - h0).max(0.0).min(0.24)
                            + (s1 - h0).max(0.0).min(0.24)
                            + (s2 - h0).max(0.0).min(0.24)
                            + (s3 - h0).max(0.0).min(0.24)
                            + (s4 - h0).max(0.0).min(0.24)
                            + (s5 - h0).max(0.0).min(0.24)
                            + (s6 - h0).max(0.0).min(0.24)
                            + (s7 - h0).max(0.0).min(0.24);

                        // Outer ring (4 cardinal taps for soft broad grounding occlusion)
                        let occ2 = (height[y0 + xm2] - h0).max(0.0).min(0.28)
                            + (height[y0 + xp2] - h0).max(0.0).min(0.28)
                            + (height[ym2 + x] - h0).max(0.0).min(0.28)
                            + (height[yp2 + x] - h0).max(0.0).min(0.28);

                        let occ_norm = ((occ1 * 0.40 + occ2 * 0.36) * ao_strength).clamp(0.0, 0.84);
                        ao_c[ry * size + x] = (1.0 - occ_norm).clamp(0.16, 1.0);

                        let avg = (s0 + s1 + s2 + s3) * 0.25;
                        cav_c[ry * size + x] = ((avg - h0) * 7.5).clamp(0.0, 1.0);
                    }
                }
            });
        }
    });

    (ao, cavity)
}

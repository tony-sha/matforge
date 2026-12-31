//! Multi-threaded deterministic evaluator turning a `MaterialDef` into full `MaterialMaps`.

use crate::dsl::{DriveChannel, Generator, MaskExpr, MaterialDef, MAX_MASK_DEPTH};
use crate::material::{lerp, lerp3, sample_ramp, smoothstep, MaterialMaps};
use crate::math::noise::{hash_u64, torus_fbm, torus_ridged_fbm, torus_voronoi, torus_warp};
use crate::math::patterns::{
    bricks, ceramic_glaze, cobble, compute_ao_cavity, compute_cavity_fast, compute_normals,
    cracks, metal_grain, strata, weave, wood, PatternOutput,
};

fn eval_generator(g: &Generator, u: f32, v: f32, seed: u64) -> PatternOutput {
    match g {
        Generator::Fbm { scale, octaves, warp } => {
            let (wu, wv) = if *warp > 0.001 {
                torus_warp(u, v, scale * 0.8, warp * 0.14, 3, seed ^ 0x4444)
            } else {
                (u, v)
            };
            let h = torus_fbm(wu, wv, *scale, *scale, *octaves, seed);
            let micro = torus_fbm(u, v, scale * 3.0, scale * 3.0, 2, seed ^ 0x9999);
            PatternOutput {
                height: (h * 0.82 + micro * 0.18).clamp(0.0, 1.0),
                mask: smoothstep(0.45, 0.82, h),
                accent: h,
                rough_hint: ((micro - 0.5) * 0.4 + (h - 0.5) * 0.3).clamp(-1.0, 1.0),
            }
        }
        Generator::Ridged { scale, octaves, warp } => {
            let (wu, wv) = if *warp > 0.001 {
                torus_warp(u, v, scale * 0.8, warp * 0.14, 3, seed ^ 0x5555)
            } else {
                (u, v)
            };
            let r = torus_ridged_fbm(wu, wv, *scale, *scale, *octaves, seed);
            PatternOutput {
                height: r,
                mask: smoothstep(0.5, 0.88, r),
                accent: r,
                rough_hint: ((0.5 - r) * 0.45).clamp(-1.0, 1.0),
            }
        }
        Generator::Voronoi { cells, jitter, warp } => {
            let (wu, wv) = if *warp > 0.001 {
                torus_warp(u, v, *cells as f32 * 0.7, warp * 0.08, 3, seed ^ 0x6666)
            } else {
                (u, v)
            };
            let v_s = torus_voronoi(wu, wv, *cells, *cells, *jitter, seed);
            let h = (1.0 - (v_s.f1 * 0.9).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            PatternOutput {
                height: h,
                mask: 1.0 - smoothstep(0.02, 0.12, v_s.edge),
                accent: v_s.cell_hash,
                rough_hint: ((v_s.cell_hash - 0.5) * 0.3).clamp(-1.0, 1.0),
            }
        }
        Generator::Strata { scale, warp } => strata(u, v, *scale, *warp, seed),
        Generator::Bricks { cols, rows, mortar, warp } => {
            bricks(u, v, *cols, *rows, *mortar, *warp, seed)
        }
        Generator::Cobble { cells, mortar, warp } => cobble(u, v, *cells, *mortar, *warp, seed),
        Generator::Wood { planks, ring_scale } => wood(u, v, *planks, *ring_scale, seed),
        Generator::Weave { threads_x, threads_y, bamboo } => {
            weave(u, v, *threads_x, *threads_y, *bamboo, seed)
        }
        Generator::MetalGrain { scale, mode } => metal_grain(u, v, *scale, *mode, seed),
        Generator::Cracks { cells, width } => cracks(u, v, *cells, *width, seed),
        Generator::CeramicGlaze { cells } => ceramic_glaze(u, v, *cells, seed),
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_mask(
    expr: &MaskExpr,
    depth: usize,
    u: f32,
    v: f32,
    h: f32,
    cav: f32,
    slope: f32,
    ao: f32,
    base_mask: f32,
    self_mask: f32,
    accent: f32,
    seed: u64,
) -> f32 {
    if depth > MAX_MASK_DEPTH {
        return 0.0;
    }
    match expr {
        MaskExpr::All => 1.0,
        MaskExpr::SelfMask => self_mask,
        MaskExpr::BaseMask => base_mask,
        MaskExpr::Accent => accent,
        MaskExpr::Height(lo, hi) => smoothstep(*lo, *hi, h),
        MaskExpr::Cavity(lo, hi) => smoothstep(*lo, *hi, cav),
        MaskExpr::Slope(lo, hi) => smoothstep(*lo, *hi, slope),
        MaskExpr::Ao(lo, hi) => smoothstep(*lo, *hi, ao),
        MaskExpr::Noise { scale, lo, hi } => {
            let n = torus_fbm(u, v, *scale, *scale, 3, hash_u64(seed ^ 0xA1A1));
            smoothstep(*lo, *hi, n)
        }
        MaskExpr::Invert(inner) => {
            1.0 - eval_mask(inner, depth + 1, u, v, h, cav, slope, ao, base_mask, self_mask, accent, seed)
        }
        MaskExpr::Mul(a, b) => {
            let ma = eval_mask(a, depth + 1, u, v, h, cav, slope, ao, base_mask, self_mask, accent, seed);
            if ma <= 0.0001 {
                return 0.0;
            }
            let mb = eval_mask(b, depth + 1, u, v, h, cav, slope, ao, base_mask, self_mask, accent, seed);
            (ma * mb).clamp(0.0, 1.0)
        }
    }
}

fn mask_uses_slope(expr: &MaskExpr) -> bool {
    match expr {
        MaskExpr::Slope(_, _) => true,
        MaskExpr::Invert(inner) => mask_uses_slope(inner),
        MaskExpr::Mul(a, b) => mask_uses_slope(a) || mask_uses_slope(b),
        _ => false,
    }
}

fn mask_uses_ao(expr: &MaskExpr) -> bool {
    match expr {
        MaskExpr::Ao(_, _) => true,
        MaskExpr::Invert(inner) => mask_uses_ao(inner),
        MaskExpr::Mul(a, b) => mask_uses_ao(a) || mask_uses_ao(b),
        _ => false,
    }
}

pub fn evaluate(def: &MaterialDef) -> MaterialMaps {
    let size = def.size;
    let total = size * size;
    let inv_size = 1.0 / size as f32;

    // Layer 0 seeds the base height, mask, accent, albedo, rough, metal.
    let base_layer = &def.layers[0];
    let base_seed = hash_u64(def.seed ^ base_layer.seed_offset.wrapping_mul(0x9E37_79B9));

    let mut height = vec![0.0f32; total];
    let mut base_mask = vec![0.0f32; total];
    let mut base_accent = vec![0.0f32; total];
    let mut albedo_linear = vec![[0.0f32; 3]; total];
    let mut roughness = vec![0.5f32; total];
    let mut metallic = vec![0.0f32; total];

    #[cfg(not(target_arch = "wasm32"))]
    let chunk_rows = {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(size.max(1));
        (size + threads - 1) / threads
    };

    // Pass 1: base layer
    let run_base_chunk = |y_start: usize,
                          hc: &mut [f32],
                          mc: &mut [f32],
                          ac: &mut [f32],
                          cc: &mut [[f32; 3]],
                          rc: &mut [f32],
                          mtc: &mut [f32]| {
        let rows = hc.len() / size;
        for ry in 0..rows {
            let v = (y_start + ry) as f32 * inv_size;
            for x in 0..size {
                let u = x as f32 * inv_size;
                let p = eval_generator(&base_layer.generator, u, v, base_seed);
                let h = (p.height * base_layer.height_scale + base_layer.height_offset)
                    .clamp(0.0, 1.0);
                let idx = ry * size + x;
                hc[idx] = h;
                mc[idx] = p.mask;
                ac[idx] = p.accent;

                let drive_t = match base_layer.drive {
                    DriveChannel::Height => h,
                    DriveChannel::Mask => p.mask,
                    DriveChannel::Accent => p.accent,
                };
                let mut col = sample_ramp(&base_layer.ramp, drive_t);
                let mut rough = lerp(
                    base_layer.rough_min,
                    base_layer.rough_max,
                    (1.0 - drive_t + p.rough_hint * 0.45).clamp(0.0, 1.0),
                );
                let metal = lerp(base_layer.metal_min, base_layer.metal_max, drive_t);

                if base_layer.wet > 0.001 {
                    let wet_m = base_layer.wet
                        * (p.mask * 0.65 + (1.0 - h) * 0.45 + 0.15).clamp(0.0, 1.0);
                    // Wetness darkens dielectrics physically via internal reflection
                    let dark = 1.0 - wet_m * (1.0 - metal) * 0.42;
                    col = [col[0] * dark, col[1] * dark, col[2] * dark];
                    rough = lerp(rough, 0.11, wet_m * 0.85);
                }

                cc[idx] = col;
                rc[idx] = rough.clamp(0.03, 0.99);
                mtc[idx] = metal.clamp(0.0, 1.0);
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    std::thread::scope(|scope| {
        let h_chunks: Vec<&mut [f32]> = height.chunks_mut(chunk_rows * size).collect();
        let m_chunks: Vec<&mut [f32]> = base_mask.chunks_mut(chunk_rows * size).collect();
        let a_chunks: Vec<&mut [f32]> = base_accent.chunks_mut(chunk_rows * size).collect();
        let c_chunks: Vec<&mut [[f32; 3]]> = albedo_linear.chunks_mut(chunk_rows * size).collect();
        let r_chunks: Vec<&mut [f32]> = roughness.chunks_mut(chunk_rows * size).collect();
        let mt_chunks: Vec<&mut [f32]> = metallic.chunks_mut(chunk_rows * size).collect();

        for (ti, (((((hc, mc), ac), cc), rc), mtc)) in h_chunks
            .into_iter()
            .zip(m_chunks)
            .zip(a_chunks)
            .zip(c_chunks)
            .zip(r_chunks)
            .zip(mt_chunks)
            .enumerate()
        {
            let y_start = ti * chunk_rows;
            scope.spawn(move || {
                run_base_chunk(y_start, hc, mc, ac, cc, rc, mtc);
            });
        }
    });

    #[cfg(target_arch = "wasm32")]
    run_base_chunk(
        0,
        &mut height,
        &mut base_mask,
        &mut base_accent,
        &mut albedo_linear,
        &mut roughness,
        &mut metallic,
    );

    // Use fast cavity map for intermediate masks; compute full multi-radius AO & normals ONCE at the end!
    let mut cavity = compute_cavity_fast(&height, size);
    let ao_dummy = vec![1.0f32; total];
    let n_dummy: Vec<[f32; 3]> = Vec::new();
    let needs_normals = def.layers.iter().skip(1).any(|l| mask_uses_slope(&l.mask));
    let mut opt_normals = if needs_normals {
        compute_normals(&height, size, def.normal_strength, def.normal_convention)
    } else {
        n_dummy
    };
    let needs_ao = def.layers.iter().skip(1).any(|l| mask_uses_ao(&l.mask));
    let mut opt_ao = if needs_ao {
        compute_ao_cavity(&height, size, def.ao_strength).0
    } else {
        ao_dummy
    };

    // Subsequent layers
    let num_layers = def.layers.len();
    for (li, layer) in def.layers.iter().enumerate().skip(1) {
        let lseed = hash_u64(
            def.seed
                ^ (li as u64).wrapping_mul(0xBF58_476D)
                ^ layer.seed_offset.wrapping_mul(0x94D0_49BB),
        );
        let h_ref = &height;
        let cav_ref = &cavity;
        let ao_ref = &opt_ao;
        let bm_ref = &base_mask;
        let n_ref = &opt_normals;
        let has_n = !n_ref.is_empty();

        let mut next_height = height.clone();

        let run_layer_chunk = |y_start: usize,
                               nhc: &mut [f32],
                               cc: &mut [[f32; 3]],
                               rc: &mut [f32],
                               mtc: &mut [f32]| {
            let rows = nhc.len() / size;
            for ry in 0..rows {
                let y = y_start + ry;
                let v = y as f32 * inv_size;
                for x in 0..size {
                    let u = x as f32 * inv_size;
                    let gidx = y * size + x;
                    let lidx = ry * size + x;

                    let h0 = h_ref[gidx];
                    let slope = if has_n {
                        (1.0 - n_ref[gidx][2].clamp(0.0, 1.0)) * 2.5
                    } else {
                        0.0
                    };

                    let p = eval_generator(&layer.generator, u, v, lseed);
                    let m_raw = eval_mask(
                        &layer.mask,
                        0,
                        u,
                        v,
                        h0,
                        cav_ref[gidx],
                        slope,
                        ao_ref[gidx],
                        bm_ref[gidx],
                        p.mask,
                        p.accent,
                        lseed,
                    );
                    let w = (m_raw * layer.blend).clamp(0.0, 1.0);
                    if w <= 0.0005 {
                        continue;
                    }

                    let drive_t = match layer.drive {
                        DriveChannel::Height => p.height,
                        DriveChannel::Mask => p.mask,
                        DriveChannel::Accent => p.accent,
                    };

                    let mut l_col = sample_ramp(&layer.ramp, drive_t);
                    let mut l_rough = lerp(
                        layer.rough_min,
                        layer.rough_max,
                        (drive_t * 0.65 + p.rough_hint * 0.35 + 0.15).clamp(0.0, 1.0),
                    );
                    let l_metal = lerp(layer.metal_min, layer.metal_max, drive_t);

                    if layer.wet > 0.001 {
                        let wm = layer.wet * (1.0 - h0 * 0.5).clamp(0.0, 1.0);
                        let dark = 1.0 - wm * (1.0 - l_metal) * 0.38;
                        l_col = [l_col[0] * dark, l_col[1] * dark, l_col[2] * dark];
                        l_rough = lerp(l_rough, 0.09, wm * 0.88);
                    }

                    cc[lidx] = lerp3(cc[lidx], l_col, w);
                    rc[lidx] = lerp(rc[lidx], l_rough, w).clamp(0.03, 0.99);
                    mtc[lidx] = lerp(mtc[lidx], l_metal, w).clamp(0.0, 1.0);

                    let target_h = (lerp(
                        h0,
                        p.height * layer.height_scale,
                        layer.height_blend,
                    ) + layer.height_offset)
                        .clamp(0.0, 1.0);
                    nhc[lidx] = lerp(h0, target_h, w).clamp(0.0, 1.0);
                }
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::scope(|scope| {
            let nh_chunks: Vec<&mut [f32]> = next_height.chunks_mut(chunk_rows * size).collect();
            let c_chunks: Vec<&mut [[f32; 3]]> = albedo_linear.chunks_mut(chunk_rows * size).collect();
            let r_chunks: Vec<&mut [f32]> = roughness.chunks_mut(chunk_rows * size).collect();
            let mt_chunks: Vec<&mut [f32]> = metallic.chunks_mut(chunk_rows * size).collect();

            for (ti, (((nhc, cc), rc), mtc)) in nh_chunks
                .into_iter()
                .zip(c_chunks)
                .zip(r_chunks)
                .zip(mt_chunks)
                .enumerate()
            {
                let y_start = ti * chunk_rows;
                scope.spawn(move || {
                    run_layer_chunk(y_start, nhc, cc, rc, mtc);
                });
            }
        });

        #[cfg(target_arch = "wasm32")]
        run_layer_chunk(0, &mut next_height, &mut albedo_linear, &mut roughness, &mut metallic);

        height = next_height;
        if li + 1 < num_layers && (layer.height_blend > 0.01 || layer.height_offset.abs() > 0.001) {
            cavity = compute_cavity_fast(&height, size);
            if needs_normals {
                opt_normals = compute_normals(&height, size, def.normal_strength, def.normal_convention);
            }
            if needs_ao {
                opt_ao = compute_ao_cavity(&height, size, def.ao_strength).0;
            }
        }
    }

    // Final crisp AO & normal bake (single pass!)
    let (ao, _) = compute_ao_cavity(&height, size, def.ao_strength);
    let normals = compute_normals(&height, size, def.normal_strength, def.normal_convention);

    // Subtle physical cavity darkening so recessed cracks & mortar feel genuinely deep
    for i in 0..total {
        let ao_t = (1.0 - ao[i]).clamp(0.0, 1.0);
        let dark = 1.0 - ao_t * 0.24 * (1.0 - metallic[i] * 0.55);
        albedo_linear[i] = [
            (albedo_linear[i][0] * dark).clamp(0.005, 0.95),
            (albedo_linear[i][1] * dark).clamp(0.005, 0.95),
            (albedo_linear[i][2] * dark).clamp(0.005, 0.95),
        ];
    }

    MaterialMaps {
        name: def.name.clone(),
        size,
        seed: def.seed,
        tiling_cm: def.tiling_cm,
        surface_type: def.surface_type,
        normal_convention: def.normal_convention,
        allow_flat_roughness: def.allow_flat_roughness,
        height,
        albedo_linear,
        normal: normals,
        ao,
        roughness,
        metallic,
    }
}

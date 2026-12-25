use super::analyzer::{extract_kmeans_palette, PaletteSwatch};
use super::lut::Lut3D;
use super::{lab_to_srgb, skin_tone_weight, srgb_to_lab, RgbF32Image};
use serde::{Deserialize, Serialize};

/// Precomputable CIELAB statistical signature of a Reference Still (or Target Proxy).
/// Lightweight (~2 KB JSON) so Saved Looks and Batch Reference Grading share `Arc<ReferenceStats>` cleanly.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceStats {
    pub mean_l: f64,
    pub std_l: f64,
    /// 256 monotonically non-decreasing `L*` quantiles (`[0.0..100.0]`)
    pub quantiles_l: Vec<f32>,
    /// Mean `[a*, b*]`
    pub mean_ab: [f64; 2],
    /// 2x2 covariance matrix of `(a*, b*)`
    pub cov_ab: [[f64; 2]; 2],
    /// 5 extracted dominant color swatches
    pub palette: Vec<PaletteSwatch>,
    /// 32-point preview luminance curve (`0..100`) for compact SVG UI plotting
    pub luma_curve_preview: Vec<f32>,
}

pub fn compute_reference_stats(img: &RgbF32Image) -> ReferenceStats {
    let sub = img.downsample_max_edge(160);
    let n_px = ((sub.width as usize) * (sub.height as usize)).max(1);

    let mut labs = Vec::with_capacity(n_px);
    let mut l_values = Vec::with_capacity(n_px);
    let mut sum_l = 0.0f64;
    let mut sum_a = 0.0f64;
    let mut sum_b = 0.0f64;

    for px in sub.data.chunks_exact(3) {
        let lab = srgb_to_lab(px[0], px[1], px[2]);
        labs.push(lab);
        l_values.push(lab[0]);
        sum_l += lab[0] as f64;
        sum_a += lab[1] as f64;
        sum_b += lab[2] as f64;
    }

    let nf = n_px as f64;
    let mean_l = sum_l / nf;
    let mean_a = sum_a / nf;
    let mean_b = sum_b / nf;

    let mut var_l = 0.0f64;
    let mut c_aa = 0.0f64;
    let mut c_ab = 0.0f64;
    let mut c_bb = 0.0f64;

    for lab in &labs {
        let dl = (lab[0] as f64) - mean_l;
        let da = (lab[1] as f64) - mean_a;
        let db = (lab[2] as f64) - mean_b;
        var_l += dl * dl;
        c_aa += da * da;
        c_ab += da * db;
        c_bb += db * db;
    }

    let std_l = (var_l / nf).sqrt();
    let cov_ab = [[c_aa / nf, c_ab / nf], [c_ab / nf, c_bb / nf]];

    l_values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut quantiles_l = Vec::with_capacity(256);
    for i in 0..256 {
        let pos = ((i as f64) / 255.0) * ((l_values.len() - 1) as f64);
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(l_values.len() - 1);
        let frac = (pos - (i0 as f64)) as f32;
        quantiles_l.push(l_values[i0] * (1.0 - frac) + l_values[i1] * frac);
    }

    let mut luma_curve_preview = Vec::with_capacity(32);
    for i in 0..32 {
        let idx = (i * 255) / 31;
        luma_curve_preview.push(quantiles_l[idx]);
    }

    let palette = extract_kmeans_palette(&labs, 5);

    ReferenceStats {
        mean_l,
        std_l,
        quantiles_l,
        mean_ab: [mean_a, mean_b],
        cov_ab,
        palette,
        luma_curve_preview,
    }
}

/// Closed-form principal square root of a 2x2 symmetric positive-definite matrix:
/// `S = sqrt(det(M))`, `T = sqrt(trace(M) + 2*S)`, `M^(1/2) = (M + S*I) / T`.
#[inline]
fn mat2_sqrt_spd(m: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    let a = m[0][0];
    let b = m[0][1];
    let d = m[1][1];
    let det = (a * d - b * b).max(1e-12);
    let s = det.sqrt();
    let tau = (a + d + 2.0 * s).max(1e-12).sqrt();
    [[(a + s) / tau, b / tau], [b / tau, (d + s) / tau]]
}

#[inline]
fn mat2_inv_spd(m: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    let a = m[0][0];
    let b = m[0][1];
    let d = m[1][1];
    let det = (a * d - b * b).max(1e-12);
    [[d / det, -b / det], [-b / det, a / det]]
}

#[inline]
fn mat2_mul(x: [[f64; 2]; 2], y: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [
        [
            x[0][0] * y[0][0] + x[0][1] * y[1][0],
            x[0][0] * y[0][1] + x[0][1] * y[1][1],
        ],
        [
            x[1][0] * y[0][0] + x[1][1] * y[1][0],
            x[1][0] * y[0][1] + x[1][1] * y[1][1],
        ],
    ]
}

/// Computes the regularized 2x2 Monge-Kantorovich linear optimal transport matrix:
/// `T_mk = Sigma_t^(-1/2) * (Sigma_t^(1/2) * Sigma_r * Sigma_t^(1/2))^(1/2) * Sigma_t^(-1/2)`
/// with singular-value clamping (`[0.35, 2.35]`) to prevent posterization or chroma explosion.
pub fn compute_monge_kantorovich_2x2(
    cov_target: [[f64; 2]; 2],
    cov_ref: [[f64; 2]; 2],
) -> [[f64; 2]; 2] {
    // Add Tikhonov regularization epsilon * I so monochrome/low-chroma images stay well-conditioned
    let eps = 4.0f64;
    let st = [
        [cov_target[0][0].max(0.0) + eps, cov_target[0][1]],
        [cov_target[1][0], cov_target[1][1].max(0.0) + eps],
    ];
    let sr = [
        [cov_ref[0][0].max(0.0) + eps, cov_ref[0][1]],
        [cov_ref[1][0], cov_ref[1][1].max(0.0) + eps],
    ];

    let st_half = mat2_sqrt_spd(st);
    let st_inv_half = mat2_inv_spd(st_half);

    let inner = mat2_mul(mat2_mul(st_half, sr), st_half);
    let inner_sym = [
        [inner[0][0], 0.5 * (inner[0][1] + inner[1][0])],
        [0.5 * (inner[0][1] + inner[1][0]), inner[1][1]],
    ];
    let inner_half = mat2_sqrt_spd(inner_sym);
    let t_raw = mat2_mul(mat2_mul(st_inv_half, inner_half), st_inv_half);

    // Symmetrize & clamp eigenvalues of symmetric SPD 2x2 transport matrix T_mk to [0.35, 2.35]
    let a = t_raw[0][0];
    let b = 0.5 * (t_raw[0][1] + t_raw[1][0]);
    let d = t_raw[1][1];

    let tr = a + d;
    let diff = a - d;
    let disc = (diff * diff + 4.0 * b * b).sqrt();
    let l1 = (0.5 * (tr + disc)).clamp(0.35, 2.35);
    let l2 = (0.5 * (tr - disc)).clamp(0.35, 2.35);

    if disc < 1e-9 {
        return [[l1, 0.0], [0.0, l2]];
    }

    // Reconstruct clamped symmetric matrix from eigenvectors
    let vx = b;
    let vy = 0.5 * (disc - diff);
    let norm = (vx * vx + vy * vy).sqrt();
    if norm < 1e-12 {
        return [
            [a.clamp(0.35, 2.35), 0.0],
            [0.0, d.clamp(0.35, 2.35)],
        ];
    }
    let ux = vx / norm;
    let uy = vy / norm;
    // Second orthogonal eigenvector: (-uy, ux)
    [
        [l1 * ux * ux + l2 * uy * uy, (l1 - l2) * ux * uy],
        [(l1 - l2) * ux * uy, l1 * uy * uy + l2 * ux * ux],
    ]
}

/// Builds a smooth, slope-clamped 256-entry `L*` transfer curve mapping target `L*` (`0..100`) -> matched `L*`.
pub fn build_smooth_luma_transfer_lut(target_q: &[f32], ref_q: &[f32]) -> [f32; 256] {
    let mut raw_lut = [0.0f32; 256];
    if target_q.len() < 2 || ref_q.len() < 2 {
        for (i, slot) in raw_lut.iter_mut().enumerate() {
            *slot = (i as f32 / 255.0) * 100.0;
        }
        return raw_lut;
    }

    for (i, slot) in raw_lut.iter_mut().enumerate() {
        let l_val = (i as f32 / 255.0) * 100.0;
        // Find empirical CDF rank of l_val in target_q
        let cdf = lookup_empirical_cdf(target_q, l_val);
        // Sample reference quantile at same CDF rank
        let q_pos = cdf * ((ref_q.len() - 1) as f32);
        let q0 = (q_pos.floor() as usize).min(ref_q.len() - 1);
        let q1 = (q0 + 1).min(ref_q.len() - 1);
        let frac = q_pos - (q0 as f32);
        *slot = (ref_q[q0] * (1.0 - frac) + ref_q[q1] * frac).clamp(0.0, 100.0);
    }

    // 9-tap Gaussian smoothing to prevent histogram staircase banding
    const KERNEL: [f32; 9] = [
        0.028, 0.066, 0.124, 0.180, 0.204, 0.180, 0.124, 0.066, 0.028,
    ];
    let mut smoothed = [0.0f32; 256];
    for i in 0..256 {
        let mut acc = 0.0f32;
        for (ki, &kw) in KERNEL.iter().enumerate() {
            let sample_idx = (i as isize + ki as isize - 4).clamp(0, 255) as usize;
            acc += raw_lut[sample_idx] * kw;
        }
        smoothed[i] = acc;
    }

    // Slope regularization: clamp local derivative dl_out/dl_in to [0.35, 2.25] around midtone pivot
    let step = 100.0 / 255.0;
    let min_dl = 0.35 * step;
    let max_dl = 2.25 * step;
    for i in 129..256 {
        let delta = (smoothed[i] - smoothed[i - 1]).clamp(min_dl, max_dl);
        smoothed[i] = (smoothed[i - 1] + delta).min(100.0);
    }
    for i in (0..128).rev() {
        let delta = (smoothed[i + 1] - smoothed[i]).clamp(min_dl, max_dl);
        smoothed[i] = (smoothed[i + 1] - delta).max(0.0);
    }

    smoothed
}

fn lookup_empirical_cdf(sorted_q: &[f32], val: f32) -> f32 {
    let n = sorted_q.len();
    if val <= sorted_q[0] {
        return 0.0;
    }
    if val >= sorted_q[n - 1] {
        return 1.0;
    }
    // Binary search lower/upper bound so duplicate flat quantiles map smoothly to midpoint
    let lo = sorted_q.partition_point(|&x| x < val);
    let hi = sorted_q.partition_point(|&x| x <= val);
    if lo < hi {
        let mid = 0.5 * ((lo + hi - 1) as f32);
        return (mid / ((n - 1) as f32)).clamp(0.0, 1.0);
    }
    let i1 = lo.min(n - 1);
    let i0 = i1.saturating_sub(1);
    let denom = (sorted_q[i1] - sorted_q[i0]).max(1e-5);
    let frac = ((val - sorted_q[i0]) / denom).clamp(0.0, 1.0);
    (((i0 as f32) + frac) / ((n - 1) as f32)).clamp(0.0, 1.0)
}

/// Generates a base `Lut3D` transferring CIELAB color (`a*`/`b*`) and tone (`L*`) from `ref_stats` to `target_stats`.
pub fn generate_reference_match_base_lut(
    size: usize,
    target_stats: &ReferenceStats,
    ref_stats: &ReferenceStats,
    color_match_pct: f32,
    tone_match_pct: f32,
    skin_protection_pct: f32,
) -> Lut3D {
    let w_color = (color_match_pct / 100.0).clamp(0.0, 1.0);
    let w_tone = (tone_match_pct / 100.0).clamp(0.0, 1.0);
    let w_skin_ctrl = (skin_protection_pct / 100.0).clamp(0.0, 1.0);

    let t_mk = compute_monge_kantorovich_2x2(target_stats.cov_ab, ref_stats.cov_ab);
    let luma_lut = build_smooth_luma_transfer_lut(&target_stats.quantiles_l, &ref_stats.quantiles_l);

    let t_mean_a = target_stats.mean_ab[0] as f32;
    let t_mean_b = target_stats.mean_ab[1] as f32;
    let r_mean_a = ref_stats.mean_ab[0] as f32;
    let r_mean_b = ref_stats.mean_ab[1] as f32;

    let m00 = t_mk[0][0] as f32;
    let m01 = t_mk[0][1] as f32;
    let m10 = t_mk[1][0] as f32;
    let m11 = t_mk[1][1] as f32;

    Lut3D::from_operator(size, move |rgb| {
        let lab = srgb_to_lab(rgb[0], rgb[1], rgb[2]);
        let l_orig = lab[0];
        let a_orig = lab[1];
        let b_orig = lab[2];

        // 1. Luminance CDF transfer
        let l_pos = ((l_orig / 100.0) * 255.0).clamp(0.0, 255.0);
        let li0 = (l_pos.floor() as usize).min(255);
        let li1 = (li0 + 1).min(255);
        let lf = l_pos - (li0 as f32);
        let l_matched = luma_lut[li0] * (1.0 - lf) + luma_lut[li1] * lf;
        let mut l_out = l_orig + (l_matched - l_orig) * w_tone;

        // 2. Monge-Kantorovich chrominance transfer with shadow/highlight neutral roll-off
        let da = a_orig - t_mean_a;
        let db = b_orig - t_mean_b;
        let ln = (l_out / 100.0).clamp(0.0, 1.0);
        // Roll off additive mean shift at pure black (ln=0) and pure specular white (ln=1)
        let mean_envelope = (4.0 * ln * (1.0 - ln)).max(0.0).powf(0.32);

        let a_mk = m00 * da + m01 * db + (t_mean_a + (r_mean_a - t_mean_a) * mean_envelope);
        let b_mk = m10 * da + m11 * db + (t_mean_b + (r_mean_b - t_mean_b) * mean_envelope);

        let mut a_out = a_orig + (a_mk - a_orig) * w_color;
        let mut b_out = b_orig + (b_mk - b_orig) * w_color;

        // 3. Soft elliptical skin-tone hue & natural exposure protection
        let skin_mask = skin_tone_weight(l_orig, a_orig, b_orig) * w_skin_ctrl;
        if skin_mask > 0.005 {
            // Preserve skin hue angle strongly; allow subtle 20% ambient warmth cohesion
            let chroma_blend = 0.85 * skin_mask;
            a_out = a_out * (1.0 - chroma_blend) + a_orig * chroma_blend;
            b_out = b_out * (1.0 - chroma_blend) + b_orig * chroma_blend;
            // Prevent extreme L* crushing on faces while still matching overall scene exposure slightly
            let l_blend = 0.45 * skin_mask;
            l_out = l_out * (1.0 - l_blend) + l_orig * l_blend;
        }

        lab_to_srgb(l_out.clamp(0.0, 100.0), a_out, b_out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monge_kantorovich_aligns_mean_and_handles_monochrome() {
        // Target: cool blue-ish image; Reference: warm teal-orange still
        let mut target_data = Vec::with_capacity(24 * 24 * 3);
        let mut ref_data = Vec::with_capacity(24 * 24 * 3);
        for i in 0..(24 * 24) {
            let t = (i as f32) / (24.0 * 24.0);
            target_data.extend_from_slice(&[0.25 + 0.3 * t, 0.35 + 0.3 * t, 0.55 + 0.3 * t]);
            ref_data.extend_from_slice(&[0.65 * t + 0.2, 0.45 * t + 0.15, 0.20 * t + 0.08]);
        }
        let target_img = RgbF32Image::new(24, 24, target_data);
        let ref_img = RgbF32Image::new(24, 24, ref_data);

        let t_stats = compute_reference_stats(&target_img);
        let r_stats = compute_reference_stats(&ref_img);

        let lut = generate_reference_match_base_lut(17, &t_stats, &r_stats, 100.0, 100.0, 0.0);
        let mut graded = target_img.clone();
        lut.apply_in_place_f32(&mut graded);

        let g_stats = compute_reference_stats(&graded);
        // Graded b* mean should move significantly from negative (blue) toward positive (warm reference)
        assert!(
            (g_stats.mean_ab[1] - r_stats.mean_ab[1]).abs() < (t_stats.mean_ab[1] - r_stats.mean_ab[1]).abs() * 0.45,
            "expected b* mean to shift toward reference: target={}, ref={}, graded={}",
            t_stats.mean_ab[1],
            r_stats.mean_ab[1],
            g_stats.mean_ab[1]
        );

        // Degenerate monochrome test (zero covariance, zero NaNs)
        let mono_img = RgbF32Image::new(16, 16, vec![0.5; 16 * 16 * 3]);
        let mono_stats = compute_reference_stats(&mono_img);
        let mono_lut = generate_reference_match_base_lut(17, &t_stats, &mono_stats, 100.0, 100.0, 80.0);
        for rgb in &mono_lut.data {
            assert!(!rgb[0].is_nan() && !rgb[1].is_nan() && !rgb[2].is_nan());
        }
    }
}

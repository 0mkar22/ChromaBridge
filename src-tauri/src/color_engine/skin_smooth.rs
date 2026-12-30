use super::{skin_tone_weight, srgb_to_lab, RgbF32Image};
use rayon::prelude::*;

/// 12 neighbor offsets (inner ring radius 1 + outer ring radius 2) and spatial Gaussian weights
/// matching the GLSL 13-tap bilateral portrait filter in `src/lib/webglLutRenderer.ts`.
const BILATERAL_TAPS: [(isize, isize, f32); 12] = [
    (-1, 0, 0.82),
    (1, 0, 0.82),
    (0, -1, 0.82),
    (0, 1, 0.82),
    (-1, -1, 0.67),
    (1, -1, 0.67),
    (-1, 1, 0.67),
    (1, 1, 0.67),
    (-2, 0, 0.38),
    (2, 0, 0.38),
    (0, -2, 0.38),
    (0, 2, 0.38),
];

/// Applies a fast, edge-preserving bilateral surface blur strictly masked to detected skin tones.
///
/// - Reuses `srgb_to_lab` + `skin_tone_weight` so non-skin areas (sky, clothing, foliage, background)
///   early-exit immediately with zero blur.
/// - Uses photometric luminance range weighting (`sigma_r = 0.045`) so high-contrast facial features
///   (eyes, eyelashes, eyebrows, nostrils, hair strands, lips) stay razor-sharp while subtle pores
///   and uneven skin blotches soften naturally.
pub fn apply_skin_smoothing_f32(img: &mut RgbF32Image, skin_smoothing: f32, intensity: f32) {
    if skin_smoothing <= 0.5 || intensity <= 0.001 || img.width < 4 || img.height < 4 {
        return;
    }

    let w = img.width as usize;
    let h = img.height as usize;
    let total = w * h;
    if img.data.len() < total * 3 {
        return;
    }

    let strength =
        (skin_smoothing / 100.0).clamp(0.0, 1.0) * 0.82 * intensity.clamp(0.0, 1.0);
    if strength <= 0.002 {
        return;
    }

    let src = img.data.clone();
    let mut luma = Vec::with_capacity(total);
    for px in src.chunks_exact(3) {
        luma.push((0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]).clamp(0.0, 1.0));
    }

    let longest = img.width.max(img.height) as f32;
    let step = (longest / 1050.0).round().clamp(1.0, 4.0) as isize;
    // Range sigma widens gently from 0.042 to 0.064 as slider moves 0..100, still well below eye/lash contrast (>0.15)
    let sigma_r = 0.042 + 0.022 * (skin_smoothing / 100.0).clamp(0.0, 1.0);
    let inv_two_sigma_r2 = 1.0 / (2.0 * sigma_r * sigma_r);

    let w_isize = w as isize;
    let h_isize = h as isize;
    let row_floats = w * 3;

    img.data
        .par_chunks_mut(row_floats)
        .enumerate()
        .for_each(|(y, row_out)| {
            let yi = y as isize;
            for x in 0..w {
                let idx = (y * w + x) * 3;
                let cr = src[idx];
                let cg = src[idx + 1];
                let cb = src[idx + 2];

                let lab = srgb_to_lab(cr, cg, cb);
                let skin_w = skin_tone_weight(lab[0], lab[1], lab[2]);
                if skin_w < 0.02 {
                    continue;
                }

                let center_y = luma[y * w + x];
                let mut sum_w = 1.0f32;
                let mut acc_r = cr;
                let mut acc_g = cg;
                let mut acc_b = cb;

                let xi = x as isize;
                for &(dx, dy, spatial_w) in &BILATERAL_TAPS {
                    let nx = (xi + dx * step).clamp(0, w_isize - 1) as usize;
                    let ny = (yi + dy * step).clamp(0, h_isize - 1) as usize;
                    let n_px = ny * w + nx;
                    let dy_luma = luma[n_px] - center_y;
                    let range_w = (-(dy_luma * dy_luma) * inv_two_sigma_r2).exp();
                    let w_tap = spatial_w * range_w;

                    let n_idx = n_px * 3;
                    acc_r += src[n_idx] * w_tap;
                    acc_g += src[n_idx + 1] * w_tap;
                    acc_b += src[n_idx + 2] * w_tap;
                    sum_w += w_tap;
                }

                let smooth_r = acc_r / sum_w;
                let smooth_g = acc_g / sum_w;
                let smooth_b = acc_b / sum_w;

                let skin_mask = (skin_w * 1.35).clamp(0.0, 1.0);
                let blend = (strength * skin_mask).clamp(0.0, 0.85);
                let out_i = x * 3;
                row_out[out_i] = (cr + (smooth_r - cr) * blend).clamp(0.0, 1.0);
                row_out[out_i + 1] = (cg + (smooth_g - cg) * blend).clamp(0.0, 1.0);
                row_out[out_i + 2] = (cb + (smooth_b - cb) * blend).clamp(0.0, 1.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skin_smoothing_softens_skin_blemishes_while_preserving_eyes_and_non_skin() {
        let w = 24u32;
        let h = 24u32;
        let mut data = Vec::with_capacity((w * h * 3) as usize);

        for y in 0..h {
            for x in 0..w {
                if y < 12 {
                    // Top half: warm natural skin tone with a realistic localized pore/blemish at (5, 5)
                    // plus a sharp dark eyelash line at x == 12
                    if x == 12 {
                        data.extend_from_slice(&[0.06, 0.05, 0.05]);
                    } else if x == 5 && y == 5 {
                        data.extend_from_slice(&[0.77, 0.57, 0.45]);
                    } else {
                        data.extend_from_slice(&[0.82, 0.62, 0.50]);
                    }
                } else {
                    // Bottom half: sky blue with subtle texture (non-skin — must remain untouched)
                    let ripple: f32 = if (x + y) % 2 == 0 { 0.025 } else { -0.025 };
                    data.extend_from_slice(&[
                        (0.20 + ripple).clamp(0.0, 1.0),
                        (0.52 + ripple).clamp(0.0, 1.0),
                        (0.88 + ripple).clamp(0.0, 1.0),
                    ]);
                }
            }
        }

        let orig = RgbF32Image::new(w, h, data);
        let mut smoothed = orig.clone();
        apply_skin_smoothing_f32(&mut smoothed, 85.0, 1.0);

        // 1. Skin patch pore difference between adjacent skin pixels (x=4,y=5) vs (x=5,y=5) must drop noticeably
        let s_a = (5 * (w as usize) + 4) * 3;
        let s_b = (5 * (w as usize) + 5) * 3;
        let orig_diff = (orig.data[s_a] - orig.data[s_b]).abs();
        let new_diff = (smoothed.data[s_a] - smoothed.data[s_b]).abs();
        assert!(
            new_diff < orig_diff * 0.55,
            "skin blemish contrast should soften significantly ({orig_diff} -> {new_diff})"
        );

        // 2. Dark eyelash pixel (x=12, y=5) must stay dark and sharp (not blurred into orange skin)
        let lash_idx = (5 * (w as usize) + 12) * 3;
        assert!(
            (smoothed.data[lash_idx] - orig.data[lash_idx]).abs() < 0.01,
            "dark eyelash pixel must not blur"
        );
        // Skin pixel right next to eyelash (x=11, y=5) must not bleed dark eyelash color into skin!
        let adj_skin_idx = (5 * (w as usize) + 11) * 3;
        assert!(
            smoothed.data[adj_skin_idx] > 0.75,
            "skin adjacent to dark eyelash must not darken ({})",
            smoothed.data[adj_skin_idx]
        );

        // 3. Non-skin sky blue pixel (x=6, y=18) must be 100% untouched
        let sky_idx = (18 * (w as usize) + 6) * 3;
        for c in 0..3 {
            assert!(
                (smoothed.data[sky_idx + c] - orig.data[sky_idx + c]).abs() < 1e-6,
                "non-skin pixel channel {c} should remain untouched"
            );
        }
    }
}

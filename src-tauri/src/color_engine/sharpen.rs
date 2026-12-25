use super::RgbF32Image;

/// Applies a pure-Rust spatial Luminance Unsharp Mask (USM) in-place on `img`.
///
/// Runs strictly *after* 3D LUT + point-wise fine-tuning and *before* PNG Frame/Logo/QR compositing:
/// - Sharpens perceptual luminance (`Y = 0.2126 R + 0.7152 G + 0.0722 B`) only so chroma noise is never amplified.
/// - Uses a separable 5-tap Gaussian kernel (`[1, 4, 6, 4, 1] / 16`) with resolution-scaled step radius so
///   high-megapixel RAW exports match the real-time WebGL2 preview acutance.
/// - Applies soft coring (`smoothstep(0.004, 0.014, |detail|)`) so flat-area sensor/ISO grain is untouched.
pub fn apply_luminance_unsharp_mask_f32(img: &mut RgbF32Image, sharpness: f32, intensity: f32) {
    if sharpness <= 0.5 || intensity <= 0.001 || img.width < 3 || img.height < 3 {
        return;
    }

    let w = img.width as usize;
    let h = img.height as usize;
    let total = w * h;
    if img.data.len() < total * 3 {
        return;
    }

    let mut luma = Vec::with_capacity(total);
    for px in img.data.chunks_exact(3) {
        luma.push((0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]).clamp(0.0, 1.0));
    }

    let longest = img.width.max(img.height) as f32;
    let step = (longest / 1400.0).round().clamp(1.0, 3.0) as isize;
    let w_isize = w as isize;
    let h_isize = h as isize;

    // Horizontal 5-tap Gaussian pass: [1, 4, 6, 4, 1] / 16
    let mut temp_h = vec![0.0f32; total];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let xi = x as isize;
            let x0 = (xi - 2 * step).clamp(0, w_isize - 1) as usize;
            let x1 = (xi - step).clamp(0, w_isize - 1) as usize;
            let x2 = x;
            let x3 = (xi + step).clamp(0, w_isize - 1) as usize;
            let x4 = (xi + 2 * step).clamp(0, w_isize - 1) as usize;

            temp_h[row + x] = (luma[row + x0]
                + 4.0 * luma[row + x1]
                + 6.0 * luma[row + x2]
                + 4.0 * luma[row + x3]
                + luma[row + x4])
                * (1.0 / 16.0);
        }
    }

    let amount = (sharpness / 100.0).clamp(0.0, 1.0) * 1.35 * intensity.clamp(0.0, 1.0);

    // Vertical 5-tap Gaussian pass + soft-cored luminance detail injection
    for y in 0..h {
        let yi = y as isize;
        let r0 = ((yi - 2 * step).clamp(0, h_isize - 1) as usize) * w;
        let r1 = ((yi - step).clamp(0, h_isize - 1) as usize) * w;
        let r2 = y * w;
        let r3 = ((yi + step).clamp(0, h_isize - 1) as usize) * w;
        let r4 = ((yi + 2 * step).clamp(0, h_isize - 1) as usize) * w;

        for x in 0..w {
            let blur_y = (temp_h[r0 + x]
                + 4.0 * temp_h[r1 + x]
                + 6.0 * temp_h[r2 + x]
                + 4.0 * temp_h[r3 + x]
                + temp_h[r4 + x])
                * (1.0 / 16.0);

            let orig_y = luma[r2 + x];
            let detail = orig_y - blur_y;
            let abs_d = detail.abs();
            if abs_d <= 0.004 {
                continue;
            }

            let t = ((abs_d - 0.004) / 0.010).clamp(0.0, 1.0);
            let core = t * t * (3.0 - 2.0 * t);
            let delta_y = detail * core * amount;

            let idx = (r2 + x) * 3;
            img.data[idx] = (img.data[idx] + delta_y).clamp(0.0, 1.0);
            img.data[idx + 1] = (img.data[idx + 1] + delta_y).clamp(0.0, 1.0);
            img.data[idx + 2] = (img.data[idx + 2] + delta_y).clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color_engine::srgb_to_lab;

    #[test]
    fn test_luminance_usm_boosts_edges_without_chroma_shift_or_flat_noise() {
        let w = 24u32;
        let h = 16u32;
        let mut data = Vec::with_capacity((w * h * 3) as usize);
        for _y in 0..h {
            for x in 0..w {
                // Sharp vertical step edge at x == 12 on neutral gray, with tiny sub-coring ripple on left
                let v = if x < 12 {
                    0.30 + ((x % 2) as f32) * 0.001
                } else {
                    0.70
                };
                data.extend_from_slice(&[v, v, v]);
            }
        }

        let orig = RgbF32Image::new(w, h, data);
        let mut sharpened = orig.clone();
        apply_luminance_unsharp_mask_f32(&mut sharpened, 80.0, 1.0);

        // 1. Edge contrast right across x=11 (dark side) and x=12 (bright side) must increase
        let row_mid = 8usize;
        let dark_idx = (row_mid * (w as usize) + 11) * 3;
        let bright_idx = (row_mid * (w as usize) + 12) * 3;
        assert!(
            sharpened.data[dark_idx] < orig.data[dark_idx],
            "dark side of step edge should deepen"
        );
        assert!(
            sharpened.data[bright_idx] > orig.data[bright_idx],
            "bright side of step edge should brighten"
        );

        // 2. Neutral gray edge must stay strictly neutral (zero CIELAB a*/b* chroma shift)
        let lab_edge = srgb_to_lab(
            sharpened.data[bright_idx],
            sharpened.data[bright_idx + 1],
            sharpened.data[bright_idx + 2],
        );
        assert!(lab_edge[1].abs() < 1e-3 && lab_edge[2].abs() < 1e-3);

        // 3. Flat interior with tiny 0.001 ripple (x=3, y=8) must be untouched due to soft coring
        let flat_idx = (row_mid * (w as usize) + 3) * 3;
        assert!(
            (sharpened.data[flat_idx] - orig.data[flat_idx]).abs() < 1e-6,
            "sub-threshold flat noise must not be amplified"
        );
    }
}

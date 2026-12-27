use super::{apply_fine_tune_rgb, FineTuneParams, RgbF32Image};
use rayon::prelude::*;
use std::fmt::Write as _;

#[inline]
fn sanitize_unit(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else if fallback.is_finite() {
        fallback.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 3D Look-Up Table stored in Adobe `.cube` / WebGL2 `TEXTURE_3D` order:
/// `R` varies fastest (`0..size`), `G` middle (`0..size`), `B` slowest (`0..size`).
/// Index formula: `(b * size + g) * size + r`.
#[derive(Clone, Debug)]
pub struct Lut3D {
    pub size: usize,
    pub data: Vec<[f32; 3]>,
}

impl Lut3D {
    pub fn identity(size: usize) -> Self {
        assert!(size >= 2, "LUT size must be >= 2");
        let denom = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            let bf = (b as f32) / denom;
            for g in 0..size {
                let gf = (g as f32) / denom;
                for r in 0..size {
                    let rf = (r as f32) / denom;
                    data.push([rf, gf, bf]);
                }
            }
        }
        Self { size, data }
    }

    pub fn from_operator<F>(size: usize, op: F) -> Self
    where
        F: Fn([f32; 3]) -> [f32; 3] + Sync,
    {
        assert!(size >= 2, "LUT size must be >= 2");
        let denom = (size - 1) as f32;
        let total = size * size * size;
        let data: Vec<[f32; 3]> = (0..total)
            .into_par_iter()
            .map(|idx| {
                let r = idx % size;
                let g = (idx / size) % size;
                let b = idx / (size * size);
                let rgb = [(r as f32) / denom, (g as f32) / denom, (b as f32) / denom];
                let out = op(rgb);
                [
                    sanitize_unit(out[0], rgb[0]),
                    sanitize_unit(out[1], rgb[1]),
                    sanitize_unit(out[2], rgb[2]),
                ]
            })
            .collect();
        Self { size, data }
    }

    /// Bakes `FineTuneParams` onto this base LUT.
    /// Set `bake_intensity = false` when Photoshop's LayerSet opacity will carry the `intensity` slider!
    pub fn bake_with_fine_tune(&self, ft: &FineTuneParams, bake_intensity: bool) -> Self {
        let size = self.size;
        let denom = (size - 1) as f32;
        let mut effective_ft = ft.clone();
        if !bake_intensity {
            effective_ft.intensity = 1.0;
        }

        let mut data = Vec::with_capacity(self.data.len());
        for b in 0..size {
            let bf = (b as f32) / denom;
            for g in 0..size {
                let gf = (g as f32) / denom;
                for r in 0..size {
                    let rf = (r as f32) / denom;
                    let idx = (b * size + g) * size + r;
                    let base = self.data[idx];
                    let orig = [rf, gf, bf];
                    let baked = apply_fine_tune_rgb(base, orig, &effective_ft);
                    data.push([
                        sanitize_unit(baked[0], orig[0]),
                        sanitize_unit(baked[1], orig[1]),
                        sanitize_unit(baked[2], orig[2]),
                    ]);
                }
            }
        }
        Self { size, data }
    }

    /// High-precision trilinear interpolation of an `f32` RGB triplet in `[0.0, 1.0]`.
    #[inline]
    pub fn sample_trilinear(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let scale = (n - 1) as f32;

        let rx = rgb[0].clamp(0.0, 1.0) * scale;
        let gx = rgb[1].clamp(0.0, 1.0) * scale;
        let bx = rgb[2].clamp(0.0, 1.0) * scale;

        let r0 = (rx.floor() as usize).min(n - 1);
        let g0 = (gx.floor() as usize).min(n - 1);
        let b0 = (bx.floor() as usize).min(n - 1);

        let r1 = (r0 + 1).min(n - 1);
        let g1 = (g0 + 1).min(n - 1);
        let b1 = (b0 + 1).min(n - 1);

        let fr = rx - (r0 as f32);
        let fg = gx - (g0 as f32);
        let fb = bx - (b0 as f32);

        let stride_b = n * n;
        let stride_g = n;

        let c000 = self.data[b0 * stride_b + g0 * stride_g + r0];
        let c100 = self.data[b0 * stride_b + g0 * stride_g + r1];
        let c010 = self.data[b0 * stride_b + g1 * stride_g + r0];
        let c110 = self.data[b0 * stride_b + g1 * stride_g + r1];
        let c001 = self.data[b1 * stride_b + g0 * stride_g + r0];
        let c101 = self.data[b1 * stride_b + g0 * stride_g + r1];
        let c011 = self.data[b1 * stride_b + g1 * stride_g + r0];
        let c111 = self.data[b1 * stride_b + g1 * stride_g + r1];

        let mut out = [0.0f32; 3];
        for ch in 0..3 {
            let c00 = c000[ch] + (c100[ch] - c000[ch]) * fr;
            let c10 = c010[ch] + (c110[ch] - c010[ch]) * fr;
            let c01 = c001[ch] + (c101[ch] - c001[ch]) * fr;
            let c11 = c011[ch] + (c111[ch] - c011[ch]) * fr;

            let c0 = c00 + (c10 - c00) * fg;
            let c1 = c01 + (c11 - c01) * fg;

            out[ch] = sanitize_unit(c0 + (c1 - c0) * fb, rgb[ch]);
        }
        out
    }

    /// Applies trilinear 3D LUT interpolation in-place across an `RgbF32Image`.
    /// Uses sequential chunk iteration so calling inside a bounded `rayon` batch worker never oversubscribes threads.
    pub fn apply_in_place_f32(&self, image: &mut RgbF32Image) {
        for px in image.data.chunks_exact_mut(3) {
            let graded = self.sample_trilinear([px[0], px[1], px[2]]);
            px[0] = graded[0];
            px[1] = graded[1];
            px[2] = graded[2];
        }
    }

    /// Evaluates base 3D LUT trilinear lookup followed by per-pixel `apply_fine_tune_rgb` in `f32`,
    /// matching `evalGradedRgb` in `src/lib/webglLutRenderer.ts` 1:1 pixel-for-pixel.
    pub fn apply_with_fine_tune_in_place_f32(&self, image: &mut RgbF32Image, ft: &FineTuneParams) {
        for px in image.data.chunks_exact_mut(3) {
            let orig = [px[0], px[1], px[2]];
            let base = self.sample_trilinear(orig);
            let graded = apply_fine_tune_rgb(base, orig, ft);
            px[0] = sanitize_unit(graded[0], orig[0]);
            px[1] = sanitize_unit(graded[1], orig[1]);
            px[2] = sanitize_unit(graded[2], orig[2]);
        }
    }

    pub fn to_flat_f32(&self) -> Vec<f32> {
        let mut flat = Vec::with_capacity(self.data.len() * 3);
        for rgb in &self.data {
            flat.push(rgb[0]);
            flat.push(rgb[1]);
            flat.push(rgb[2]);
        }
        flat
    }

    /// Serializes to an Adobe / Resolve standard `.cube` 3D LUT file.
    pub fn to_cube_string(&self, title: &str) -> String {
        let clean_title: String = title
            .chars()
            .filter(|c| *c != '"' && *c != '\n' && *c != '\r')
            .take(80)
            .collect();

        // Pre-allocate ~30 bytes per line
        let mut out = String::with_capacity(self.data.len() * 30 + 160);
        let _ = writeln!(out, "# Generated by ChromaBridge");
        let _ = writeln!(out, "TITLE \"{}\"", clean_title);
        let _ = writeln!(out, "LUT_3D_SIZE {}", self.size);
        let _ = writeln!(out, "DOMAIN_MIN 0.0 0.0 0.0");
        let _ = writeln!(out, "DOMAIN_MAX 1.0 1.0 1.0");
        out.push('\n');

        for rgb in &self.data {
            let _ = writeln!(
                out,
                "{:.6} {:.6} {:.6}",
                rgb[0].clamp(0.0, 1.0),
                rgb[1].clamp(0.0, 1.0),
                rgb[2].clamp(0.0, 1.0)
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_lut_trilinear_precision() {
        let lut = Lut3D::identity(33);
        for i in 0..=100 {
            let v = (i as f32) / 100.0;
            let sample = [v, (1.0 - v) * 0.7, (v * 0.35 + 0.1).min(1.0)];
            let out = lut.sample_trilinear(sample);
            for c in 0..3 {
                assert!(
                    (sample[c] - out[c]).abs() < 1e-5,
                    "identity LUT drift at {:?}: got {:?}",
                    sample,
                    out
                );
            }
        }
    }

    #[test]
    fn test_cube_format_output() {
        let lut = Lut3D::identity(17);
        let cube = lut.to_cube_string("ChromaBridge Test");
        assert!(cube.contains("TITLE \"ChromaBridge Test\""));
        assert!(cube.contains("LUT_3D_SIZE 17"));
        let data_lines = cube
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("TITLE") && !l.starts_with("LUT_") && !l.starts_with("DOMAIN_"))
            .count();
        assert_eq!(data_lines, 17 * 17 * 17);
    }
}

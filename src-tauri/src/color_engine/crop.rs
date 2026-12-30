use super::RgbF32Image;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Non-destructive Crop, Quarter-Turn Rotation, and Horizon Straighten parameters.
///
/// Coordinates `(x, y, width, height)` live in normalized `[0.0, 1.0]` space *after*
/// `quarter_turns_cw` (`0 | 90 | 180 | 270`) and inside the auto-scaled `straighten_deg`
/// (`-15.0..=15.0`) safe frame so blank corners are mathematically impossible.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CropStraightenParams {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub straighten_deg: f32,
    pub quarter_turns_cw: u16,
    pub aspect_preset: String,
    pub aspect_landscape: bool,
}

impl Default for CropStraightenParams {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            straighten_deg: 0.0,
            quarter_turns_cw: 0,
            aspect_preset: "original".to_string(),
            aspect_landscape: true,
        }
    }
}

impl CropStraightenParams {
    pub fn sanitized(&self) -> Self {
        let deg = if self.straighten_deg.is_finite() {
            self.straighten_deg.clamp(-15.0, 15.0)
        } else {
            0.0
        };
        let qt = match self.quarter_turns_cw % 360 {
            90 => 90,
            180 => 180,
            270 => 270,
            _ => 0,
        };
        let w = if self.width.is_finite() {
            self.width.clamp(0.05, 1.0)
        } else {
            1.0
        };
        let h = if self.height.is_finite() {
            self.height.clamp(0.05, 1.0)
        } else {
            1.0
        };
        let x = if self.x.is_finite() {
            self.x.clamp(0.0, (1.0 - w).max(0.0))
        } else {
            0.0
        };
        let y = if self.y.is_finite() {
            self.y.clamp(0.0, (1.0 - h).max(0.0))
        } else {
            0.0
        };
        Self {
            x,
            y,
            width: w,
            height: h,
            straighten_deg: deg,
            quarter_turns_cw: qt,
            aspect_preset: if self.aspect_preset.trim().is_empty() {
                "original".to_string()
            } else {
                self.aspect_preset.clone()
            },
            aspect_landscape: self.aspect_landscape,
        }
    }

    pub fn is_identity(&self) -> bool {
        let s = self.sanitized();
        s.quarter_turns_cw == 0
            && s.straighten_deg.abs() < 1e-3
            && s.x.abs() < 1e-4
            && s.y.abs() < 1e-4
            && (s.width - 1.0).abs() < 1e-4
            && (s.height - 1.0).abs() < 1e-4
    }
}

/// Minimum uniform center zoom factor `S(theta, aspect) >= 1.0` ensuring every point in
/// straightened `[0, 1]^2` maps strictly inside the source `[0, 1]^2` image without blank corners.
#[inline]
pub fn straighten_auto_scale(theta_rad: f32, aspect_w_over_h: f32) -> f32 {
    let a = aspect_w_over_h.max(0.01);
    let max_aspect = a.max(1.0 / a);
    let c = theta_rad.cos().abs();
    let s = theta_rad.sin().abs();
    (c + s * max_aspect).max(1.0)
}

/// Maps a point `(u, v) in [0, 1]^2` in straightened space back to source `(su, sv) in [0, 1]^2`
/// of the post-quarter-turn image (`aspect = width / height`).
/// Mirrors the exact GLSL math in `src/lib/webglLutRenderer.ts`.
#[inline]
pub fn map_straightened_uv_to_source(
    u: f32,
    v: f32,
    theta_rad: f32,
    aspect_w_over_h: f32,
) -> (f32, f32) {
    if theta_rad.abs() < 1e-6 {
        return (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    }
    let a = aspect_w_over_h.max(0.01);
    let scale = straighten_auto_scale(theta_rad, a);
    let cos_t = theta_rad.cos();
    let sin_t = theta_rad.sin();

    let du = u - 0.5;
    let dv = v - 0.5;

    let su = 0.5 + (du * cos_t + dv * (1.0 / a) * sin_t) / scale;
    let sv = 0.5 + (-du * a * sin_t + dv * cos_t) / scale;
    (su, sv)
}

/// Applies quarter-turn rotation, auto-scaled horizon straightening, and normalized crop
/// to `img` in `f32` precision using parallel bilinear resampling.
pub fn apply_crop_and_straighten_f32(
    img: &RgbF32Image,
    params: &CropStraightenParams,
) -> RgbF32Image {
    let p = params.sanitized();
    if p.is_identity() || img.width == 0 || img.height == 0 {
        return img.clone();
    }

    let rotated = if p.quarter_turns_cw != 0 {
        img.rotate_cw(p.quarter_turns_cw)
    } else {
        img.clone()
    };

    let src_w = rotated.width;
    let src_h = rotated.height;

    // Fast exact axis-aligned sub-crop path when straighten_deg == 0
    if p.straighten_deg.abs() < 1e-3 {
        let cx = ((p.x * (src_w as f32)).round().max(0.0) as u32).min(src_w.saturating_sub(1));
        let cy = ((p.y * (src_h as f32)).round().max(0.0) as u32).min(src_h.saturating_sub(1));
        let cw = ((p.width * (src_w as f32)).round().max(1.0) as u32).min(src_w.saturating_sub(cx));
        let ch =
            ((p.height * (src_h as f32)).round().max(1.0) as u32).min(src_h.saturating_sub(cy));
        return rotated.crop_rect(cx, cy, cw, ch);
    }

    let theta = p.straighten_deg.to_radians();
    let aspect = (src_w as f32) / (src_h.max(1) as f32);
    let scale = straighten_auto_scale(theta, aspect);

    // Output pixel dimensions scaled proportionally to crop fraction and auto-zoom factor
    let out_w = (((src_w as f32) * p.width / scale).round().max(1.0)) as u32;
    let out_h = (((src_h as f32) * p.height / scale).round().max(1.0)) as u32;

    let mut out_data = vec![0.0f32; (out_w as usize) * (out_h as usize) * 3];
    let row_stride = (out_w as usize) * 3;
    let src_w_f = src_w as f32;
    let src_h_f = src_h as f32;
    let max_sx = (src_w.saturating_sub(1)) as f32;
    let max_sy = (src_h.saturating_sub(1)) as f32;

    out_data
        .par_chunks_mut(row_stride)
        .enumerate()
        .for_each(|(dy, row_out)| {
            let v_crop = ((dy as f32) + 0.5) / (out_h as f32);
            let v = p.y + v_crop * p.height;

            for dx in 0..(out_w as usize) {
                let u_crop = ((dx as f32) + 0.5) / (out_w as f32);
                let u = p.x + u_crop * p.width;

                let (su, sv) = map_straightened_uv_to_source(u, v, theta, aspect);
                let sx = (su * src_w_f - 0.5).clamp(0.0, max_sx);
                let sy = (sv * src_h_f - 0.5).clamp(0.0, max_sy);

                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min((src_w - 1) as usize);
                let y1 = (y0 + 1).min((src_h - 1) as usize);
                let fx = sx - (x0 as f32);
                let fy = sy - (y0 as f32);

                let sw = src_w as usize;
                let i00 = (y0 * sw + x0) * 3;
                let i10 = (y0 * sw + x1) * 3;
                let i01 = (y1 * sw + x0) * 3;
                let i11 = (y1 * sw + x1) * 3;

                let dst_i = dx * 3;
                for c in 0..3 {
                    let top = rotated.data[i00 + c] * (1.0 - fx) + rotated.data[i10 + c] * fx;
                    let bot = rotated.data[i01 + c] * (1.0 - fx) + rotated.data[i11 + c] * fx;
                    row_out[dst_i + c] = (top * (1.0 - fy) + bot * fy).clamp(0.0, 1.0);
                }
            }
        });

    RgbF32Image::new(out_w, out_h, out_data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_straighten_auto_scale_prevents_blank_corners_all_aspects() {
        for &aspect in &[0.5_f32, 0.6667, 1.0, 1.5, 1.7778, 2.35] {
            for deg_i in -15..=15 {
                let theta = (deg_i as f32).to_radians();
                for &(u, v) in &[(0.0_f32, 0.0_f32), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)]
                {
                    let (su, sv) = map_straightened_uv_to_source(u, v, theta, aspect);
                    assert!(
                        su >= -1e-5 && su <= 1.0 + 1e-5 && sv >= -1e-5 && sv <= 1.0 + 1e-5,
                        "Out-of-bounds corner ({su}, {sv}) for aspect={aspect}, deg={deg_i}, uv=({u},{v})"
                    );
                }
            }
        }
    }

    #[test]
    fn test_crop_and_quarter_turn_dimensions_and_pixels() {
        // 40x20 image where left half is 0.2 and right half is 0.8
        let w = 40u32;
        let h = 20u32;
        let mut data = Vec::with_capacity((w * h * 3) as usize);
        for _y in 0..h {
            for x in 0..w {
                let val = if x < 20 { 0.2 } else { 0.8 };
                data.extend_from_slice(&[val, val, val]);
            }
        }
        let img = RgbF32Image::new(w, h, data);

        // Crop right half only
        let crop_right = CropStraightenParams {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 1.0,
            ..Default::default()
        };
        let out = apply_crop_and_straighten_f32(&img, &crop_right);
        assert_eq!(out.width, 20);
        assert_eq!(out.height, 20);
        assert!(out.data.iter().all(|&v| (v - 0.8).abs() < 1e-5));

        // 90 deg clockwise rotation + 10 deg straighten produces clean finite pixels with no black borders
        let uniform = RgbF32Image::new(60, 40, vec![0.65; 60 * 40 * 3]);
        let tilted = CropStraightenParams {
            x: 0.1,
            y: 0.1,
            width: 0.8,
            height: 0.8,
            straighten_deg: -11.5,
            quarter_turns_cw: 90,
            ..Default::default()
        };
        let tilted_out = apply_crop_and_straighten_f32(&uniform, &tilted);
        assert!(tilted_out.width > 10 && tilted_out.height > 15);
        // Because source was 60x40 rotated 90° -> 40x60 portrait, output should remain portrait
        assert!(tilted_out.height > tilted_out.width);
        for &v in &tilted_out.data {
            assert!((v - 0.65).abs() < 1e-4, "unexpected border bleed {v}");
        }
    }
}

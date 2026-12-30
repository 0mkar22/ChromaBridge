pub mod adaptive;
pub mod analyzer;
pub mod crop;
pub mod live_smoother;
pub mod lut;
pub mod lut_parser;
pub mod raw_decoder;
pub mod reference_match;
pub mod sharpen;
pub mod skin_smooth;

use image::{DynamicImage, ImageBuffer, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

/// Normalized sRGB floating-point image buffer (`[0.0, 1.0]`, 3 channels RGB interleaved).
#[derive(Clone, Debug)]
pub struct RgbF32Image {
    pub width: u32,
    pub height: u32,
    pub data: Vec<f32>,
}

impl RgbF32Image {
    pub fn new(width: u32, height: u32, data: Vec<f32>) -> Self {
        debug_assert_eq!(data.len(), (width as usize) * (height as usize) * 3);
        Self {
            width,
            height,
            data,
        }
    }

    pub fn from_dynamic_image(img: &DynamicImage) -> Self {
        match img {
            DynamicImage::ImageRgb16(buf16) => {
                let (w, h) = buf16.dimensions();
                let raw = buf16.as_raw();
                let mut data = Vec::with_capacity(raw.len());
                for &v in raw {
                    data.push((v as f32) / 65535.0);
                }
                Self {
                    width: w,
                    height: h,
                    data,
                }
            }
            DynamicImage::ImageRgba16(buf16) => {
                let (w, h) = buf16.dimensions();
                let mut data = Vec::with_capacity((w as usize) * (h as usize) * 3);
                for px in buf16.pixels() {
                    data.push((px[0] as f32) / 65535.0);
                    data.push((px[1] as f32) / 65535.0);
                    data.push((px[2] as f32) / 65535.0);
                }
                Self {
                    width: w,
                    height: h,
                    data,
                }
            }
            _ => {
                let rgb8 = img.to_rgb8();
                let (w, h) = rgb8.dimensions();
                let raw = rgb8.as_raw();
                let mut data = Vec::with_capacity(raw.len());
                for &v in raw {
                    data.push((v as f32) / 255.0);
                }
                Self {
                    width: w,
                    height: h,
                    data,
                }
            }
        }
    }

    pub fn to_rgb8_image(&self) -> RgbImage {
        let mut out = Vec::with_capacity(self.data.len());
        for &v in &self.data {
            out.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
        RgbImage::from_raw(self.width, self.height, out)
            .expect("valid RgbImage dimensions from RgbF32Image")
    }

    pub fn to_rgb16_image(&self) -> ImageBuffer<Rgb<u16>, Vec<u16>> {
        let mut out = Vec::with_capacity(self.data.len());
        for &v in &self.data {
            out.push((v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16);
        }
        ImageBuffer::from_raw(self.width, self.height, out)
            .expect("valid 16-bit ImageBuffer dimensions from RgbF32Image")
    }

    /// Fast area/bilinear downsampling to `max_edge` for analysis and proxy generation.
    pub fn downsample_max_edge(&self, max_edge: u32) -> Self {
        let longest = self.width.max(self.height);
        if longest <= max_edge || max_edge == 0 {
            return self.clone();
        }
        let scale = (max_edge as f32) / (longest as f32);
        let dst_w = ((self.width as f32) * scale).round().max(1.0) as u32;
        let dst_h = ((self.height as f32) * scale).round().max(1.0) as u32;

        let mut dst = vec![0.0f32; (dst_w as usize) * (dst_h as usize) * 3];
        let x_ratio = (self.width as f32) / (dst_w as f32);
        let y_ratio = (self.height as f32) / (dst_h as f32);

        for dy in 0..dst_h {
            let sy = ((dy as f32 + 0.5) * y_ratio - 0.5).clamp(0.0, (self.height - 1) as f32);
            let y0 = sy.floor() as u32;
            let y1 = (y0 + 1).min(self.height - 1);
            let fy = sy - (y0 as f32);

            for dx in 0..dst_w {
                let sx = ((dx as f32 + 0.5) * x_ratio - 0.5).clamp(0.0, (self.width - 1) as f32);
                let x0 = sx.floor() as u32;
                let x1 = (x0 + 1).min(self.width - 1);
                let fx = sx - (x0 as f32);

                let i00 = ((y0 * self.width + x0) as usize) * 3;
                let i10 = ((y0 * self.width + x1) as usize) * 3;
                let i01 = ((y1 * self.width + x0) as usize) * 3;
                let i11 = ((y1 * self.width + x1) as usize) * 3;
                let out_idx = ((dy * dst_w + dx) as usize) * 3;

                for c in 0..3 {
                    let top = self.data[i00 + c] * (1.0 - fx) + self.data[i10 + c] * fx;
                    let bot = self.data[i01 + c] * (1.0 - fx) + self.data[i11 + c] * fx;
                    dst[out_idx + c] = top * (1.0 - fy) + bot * fy;
                }
            }
        }

        Self {
            width: dst_w,
            height: dst_h,
            data: dst,
        }
    }

    /// Rotates the image clockwise by `0`, `90`, `180`, or `270` degrees.
    pub fn rotate_cw(&self, deg: u16) -> Self {
        match deg % 360 {
            90 => {
                let dst_w = self.height;
                let dst_h = self.width;
                let mut dst = vec![0.0f32; self.data.len()];
                for sy in 0..self.height {
                    for sx in 0..self.width {
                        let dx = self.height - 1 - sy;
                        let dy = sx;
                        let s_idx = ((sy * self.width + sx) as usize) * 3;
                        let d_idx = ((dy * dst_w + dx) as usize) * 3;
                        dst[d_idx..d_idx + 3].copy_from_slice(&self.data[s_idx..s_idx + 3]);
                    }
                }
                Self::new(dst_w, dst_h, dst)
            }
            180 => {
                let mut dst = vec![0.0f32; self.data.len()];
                let total = (self.width as usize) * (self.height as usize);
                for i in 0..total {
                    let s_idx = i * 3;
                    let d_idx = (total - 1 - i) * 3;
                    dst[d_idx..d_idx + 3].copy_from_slice(&self.data[s_idx..s_idx + 3]);
                }
                Self::new(self.width, self.height, dst)
            }
            270 => {
                let dst_w = self.height;
                let dst_h = self.width;
                let mut dst = vec![0.0f32; self.data.len()];
                for sy in 0..self.height {
                    for sx in 0..self.width {
                        let dx = sy;
                        let dy = self.width - 1 - sx;
                        let s_idx = ((sy * self.width + sx) as usize) * 3;
                        let d_idx = ((dy * dst_w + dx) as usize) * 3;
                        dst[d_idx..d_idx + 3].copy_from_slice(&self.data[s_idx..s_idx + 3]);
                    }
                }
                Self::new(dst_w, dst_h, dst)
            }
            _ => self.clone(),
        }
    }

    /// Crops a sub-rectangle `(crop_x, crop_y, crop_w, crop_h)` without resampling.
    pub fn crop_rect(&self, crop_x: u32, crop_y: u32, crop_w: u32, crop_h: u32) -> Self {
        let x0 = crop_x.min(self.width.saturating_sub(1));
        let y0 = crop_y.min(self.height.saturating_sub(1));
        let w = crop_w.clamp(1, self.width.saturating_sub(x0).max(1));
        let h = crop_h.clamp(1, self.height.saturating_sub(y0).max(1));
        if x0 == 0 && y0 == 0 && w == self.width && h == self.height {
            return self.clone();
        }
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 3);
        let row_floats = (w as usize) * 3;
        for row in 0..h {
            let sy = (y0 + row) as usize;
            let start = (sy * (self.width as usize) + (x0 as usize)) * 3;
            out.extend_from_slice(&self.data[start..start + row_floats]);
        }
        Self::new(w, h, out)
    }
}

/// Real-time fine-tuning sliders shared identically between WebGL2 fragment shader and Rust 3D LUT baker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FineTuneParams {
    /// Global blend strength 0.0..=1.0 (maps to 0..100% in UI)
    pub intensity: f32,
    /// Cool (-100) to Warm (+100)
    pub temperature: f32,
    /// Green (-100) to Magenta (+100)
    pub tint: f32,
    /// Perceptual brightness lift / recovery (-100 to +100)
    #[serde(default)]
    pub brightness: f32,
    /// Contrast (-100 to +100)
    pub contrast: f32,
    /// Vibrance (-100 to +100)
    pub vibrance: f32,
    /// Spatial skin-tone bilateral smoothing strength (0 to 100, applied post-LUT)
    #[serde(default)]
    pub skin_smoothing: f32,
    /// Spatial luminance Unsharp Mask strength (0 to 100, applied post-LUT)
    #[serde(default)]
    pub sharpness: f32,
    /// Shadow split-tone hue in degrees (0..360)
    pub shadow_hue: f32,
    /// Shadow split-tone strength (0..100)
    pub shadow_sat: f32,
    /// Highlight split-tone hue in degrees (0..360)
    pub highlight_hue: f32,
    /// Highlight split-tone strength (0..100)
    pub highlight_sat: f32,
}

impl Default for FineTuneParams {
    fn default() -> Self {
        Self {
            intensity: 1.0,
            temperature: 0.0,
            tint: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            vibrance: 0.0,
            skin_smoothing: 0.0,
            sharpness: 0.0,
            shadow_hue: 210.0,
            shadow_sat: 0.0,
            highlight_hue: 40.0,
            highlight_sat: 0.0,
        }
    }
}

#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Convert D65 sRGB `[0..1]` to CIELAB `[L* (0..100), a*, b*]`.
#[inline]
pub fn srgb_to_lab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let lr = srgb_to_linear(r);
    let lg = srgb_to_linear(g);
    let lb = srgb_to_linear(b);

    // sRGB D65 -> CIE XYZ
    let x = (0.4124564 * lr + 0.3575761 * lg + 0.1804375 * lb) / 0.95047;
    let y = 0.2126729 * lr + 0.7151522 * lg + 0.0721750 * lb;
    let z = (0.0193339 * lr + 0.1191920 * lg + 0.9503041 * lb) / 1.08883;

    #[inline]
    fn f(t: f32) -> f32 {
        const DELTA: f32 = 6.0 / 29.0;
        const DELTA3: f32 = DELTA * DELTA * DELTA;
        if t > DELTA3 {
            t.cbrt()
        } else {
            t / (3.0 * DELTA * DELTA) + (4.0 / 29.0)
        }
    }

    let fx = f(x);
    let fy = f(y);
    let fz = f(z);

    let l = (116.0 * fy - 16.0).clamp(0.0, 100.0);
    let a = 500.0 * (fx - fy);
    let b_out = 200.0 * (fy - fz);
    [l, a, b_out]
}

/// Convert CIELAB `[L*, a*, b*]` back to clamped D65 sRGB `[0..1]`.
#[inline]
pub fn lab_to_srgb(l: f32, a: f32, b_val: f32) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = a / 500.0 + fy;
    let fz = fy - b_val / 200.0;

    #[inline]
    fn finv(t: f32) -> f32 {
        const DELTA: f32 = 6.0 / 29.0;
        if t > DELTA {
            t * t * t
        } else {
            3.0 * DELTA * DELTA * (t - 4.0 / 29.0)
        }
    }

    let x = 0.95047 * finv(fx).max(0.0);
    let y = finv(fy).max(0.0);
    let z = 1.08883 * finv(fz).max(0.0);

    let lr = 3.2404542 * x - 1.5371385 * y - 0.4985314 * z;
    let lg = -0.9692660 * x + 1.8760108 * y + 0.0415560 * z;
    let lb = 0.0556434 * x - 0.2040259 * y + 1.0572252 * z;

    [
        linear_to_srgb(lr),
        linear_to_srgb(lg),
        linear_to_srgb(lb),
    ]
}

/// Soft elliptical skin-tone membership in `[0.0, 1.0]` across Fitzpatrick skin types I–VI.
#[inline]
pub fn skin_tone_weight(l: f32, a: f32, b_val: f32) -> f32 {
    if l < 16.0 || l > 93.0 || a <= 0.5 || b_val <= 1.0 {
        return 0.0;
    }
    let chroma = (a * a + b_val * b_val).sqrt();
    if !(4.0..=54.0).contains(&chroma) {
        return 0.0;
    }

    // Natural human skin locus sits around hue ~48 deg (0.84 rad) with chroma 8..42
    let hue = b_val.atan2(a); // radians in (0, pi/2) since a>0, b>0
    let hue_center = 0.84f32;
    let hue_sigma = 0.26f32;
    let hue_diff = (hue - hue_center) / hue_sigma;

    let chroma_center = 21.0f32;
    let chroma_sigma = 14.5f32;
    let chroma_diff = (chroma - chroma_center) / chroma_sigma;

    let l_weight = if l < 26.0 {
        ((l - 16.0) / 10.0).clamp(0.0, 1.0)
    } else if l > 82.0 {
        ((93.0 - l) / 11.0).clamp(0.0, 1.0)
    } else {
        1.0
    };

    let ellipse = (-0.5 * (hue_diff * hue_diff + 0.65 * chroma_diff * chroma_diff)).exp();
    (ellipse * l_weight).clamp(0.0, 1.0)
}

/// GPU-identical fine-tune operator applied after the base 3D LUT (or baked directly into the 33^3 export LUT).
/// Mirrors the exact GLSL math in `src/lib/webglLutRenderer.ts`.
#[inline]
pub fn apply_fine_tune_rgb(base_graded: [f32; 3], original: [f32; 3], ft: &FineTuneParams) -> [f32; 3] {
    let mut r = base_graded[0].clamp(0.0, 1.0);
    let mut g = base_graded[1].clamp(0.0, 1.0);
    let mut b = base_graded[2].clamp(0.0, 1.0);

    // 1. Temperature & Tint (-100..100)
    let temp = (ft.temperature / 100.0).clamp(-1.0, 1.0) * 0.14;
    let tint = (ft.tint / 100.0).clamp(-1.0, 1.0) * 0.12;
    r += temp + tint * 0.45;
    g -= tint * 0.75;
    b -= temp - tint * 0.45;

    // 1b. Highlight-shoulder-protected Brightness (-100..100)
    let bright = (ft.brightness / 100.0).clamp(-1.0, 1.0);
    if bright.abs() > 0.0001 {
        let gamma = (-bright * 0.42).exp();
        let apply_b = |v: f32| -> f32 {
            let vc = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            (vc.max(1e-5).powf(gamma) + bright * 0.12 * (1.0 - vc * 0.55)).clamp(0.0, 1.0)
        };
        r = apply_b(r);
        g = apply_b(g);
        b = apply_b(b);
    }

    // 2. Midtone-pivoted S-contrast (-100..100)
    let contrast = (ft.contrast / 100.0).clamp(-1.0, 1.0);
    let c_factor = 1.0 + contrast * 0.55;
    r = (r - 0.5) * c_factor + 0.5;
    g = (g - 0.5) * c_factor + 0.5;
    b = (b - 0.5) * c_factor + 0.5;

    // 3. Shadows / Highlights Split-Toning
    let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
    let sh_amt = (ft.shadow_sat / 100.0).clamp(0.0, 1.0) * 0.16;
    if sh_amt > 0.0001 {
        let sh_rad = ft.shadow_hue.to_radians();
        let sh_weight = (1.0 - luma).powi(2) * (4.0 * luma * (1.0 - luma) + 0.25).min(1.0);
        let tr = sh_rad.cos();
        let tg = (sh_rad - 2.094395).cos();
        let tb = (sh_rad + 2.094395).cos();
        r += tr * sh_amt * sh_weight;
        g += tg * sh_amt * sh_weight;
        b += tb * sh_amt * sh_weight;
    }

    let hi_amt = (ft.highlight_sat / 100.0).clamp(0.0, 1.0) * 0.16;
    if hi_amt > 0.0001 {
        let hi_rad = ft.highlight_hue.to_radians();
        let hi_weight = luma.powi(2) * (1.0 - (luma - 0.98).max(0.0) * 20.0).clamp(0.2, 1.0);
        let tr = hi_rad.cos();
        let tg = (hi_rad - 2.094395).cos();
        let tb = (hi_rad + 2.094395).cos();
        r += tr * hi_amt * hi_weight;
        g += tg * hi_amt * hi_weight;
        b += tb * hi_amt * hi_weight;
    }

    // 4. Vibrance (-100..100): boosts low-saturation hues more than already-saturated ones
    let vib = (ft.vibrance / 100.0).clamp(-1.0, 1.0);
    if vib.abs() > 0.0001 {
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = (max_c - min_c).clamp(0.0, 1.0);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let boost = if vib >= 0.0 {
            1.0 + vib * 0.75 * (1.0 - sat)
        } else {
            1.0 + vib * 0.85
        };
        r = l + (r - l) * boost;
        g = l + (g - l) * boost;
        b = l + (b - l) * boost;
    }

    r = if r.is_finite() { r.clamp(0.0, 1.0) } else { original[0].clamp(0.0, 1.0) };
    g = if g.is_finite() { g.clamp(0.0, 1.0) } else { original[1].clamp(0.0, 1.0) };
    b = if b.is_finite() { b.clamp(0.0, 1.0) } else { original[2].clamp(0.0, 1.0) };

    // 5. Global Intensity blend against original ungraded RGB
    let alpha = ft.intensity.clamp(0.0, 1.0);
    [
        original[0] + (r - original[0]) * alpha,
        original[1] + (g - original[1]) * alpha,
        original[2] + (b - original[2]) * alpha,
    ]
}

pub fn rgb_to_hex(r: f32, g: f32, b: f32) -> String {
    let ru = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let gu = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let bu = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("#{:02X}{:02X}{:02X}", ru, gu, bu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_srgb_lab_roundtrip() {
        let samples = [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5],
            [0.82, 0.61, 0.49], // warm skin tone
            [0.18, 0.42, 0.76], // sky blue
            [0.75, 0.22, 0.19], // crimson
        ];
        for s in samples {
            let lab = srgb_to_lab(s[0], s[1], s[2]);
            let back = lab_to_srgb(lab[0], lab[1], lab[2]);
            for c in 0..3 {
                assert!(
                    (s[c] - back[c]).abs() < 1e-4,
                    "roundtrip mismatch on {:?}: got {:?}",
                    s,
                    back
                );
            }
        }
    }

    #[test]
    fn test_skin_tone_detector_selectivity() {
        let light_skin = srgb_to_lab(0.87, 0.68, 0.56);
        let deep_skin = srgb_to_lab(0.45, 0.29, 0.21);
        let sky_blue = srgb_to_lab(0.20, 0.52, 0.88);
        let foliage = srgb_to_lab(0.24, 0.58, 0.22);

        assert!(skin_tone_weight(light_skin[0], light_skin[1], light_skin[2]) > 0.65);
        assert!(skin_tone_weight(deep_skin[0], deep_skin[1], deep_skin[2]) > 0.55);
        assert!(skin_tone_weight(sky_blue[0], sky_blue[1], sky_blue[2]) < 0.01);
        assert!(skin_tone_weight(foliage[0], foliage[1], foliage[2]) < 0.01);
    }
}

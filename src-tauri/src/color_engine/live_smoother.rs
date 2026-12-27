use super::analyzer::{describe_color_cast, ImageDiagnostics};
use super::lut::Lut3D;

/// Default Exponential Moving Average factor (`0.28` gives responsive ~1.2s convergence
/// at 550ms ticks while suppressing room-light ripple and minor hand motion).
pub const DEFAULT_LIVE_EMA_ALPHA: f32 = 0.28;

#[inline]
pub fn ema_step(prev: f32, target: f32, alpha: f32) -> f32 {
    if !prev.is_finite() {
        return if target.is_finite() { target } else { 0.0 };
    }
    if !target.is_finite() {
        return prev;
    }
    let a = alpha.clamp(0.05, 1.0);
    prev + a * (target - prev)
}

/// Stateful deadband + EMA temporal stabilizer for continuous Live Cam lighting analysis.
#[derive(Clone, Debug)]
pub struct LiveLightingSmoother {
    pub alpha: f32,
    smoothed_diag: Option<ImageDiagnostics>,
    smoothed_lut: Option<Lut3D>,
    last_grade_key: Option<String>,
}

impl Default for LiveLightingSmoother {
    fn default() -> Self {
        Self::new(DEFAULT_LIVE_EMA_ALPHA)
    }
}

impl LiveLightingSmoother {
    pub fn new(alpha: f32) -> Self {
        Self {
            alpha: alpha.clamp(0.05, 1.0),
            smoothed_diag: None,
            smoothed_lut: None,
            last_grade_key: None,
        }
    }

    pub fn reset(&mut self) {
        self.smoothed_diag = None;
        self.smoothed_lut = None;
        self.last_grade_key = None;
    }

    /// Stabilizes incoming `(raw_diag, target_lut)` using a micro-jitter deadband and EMA smoothing.
    /// - When `force_reset` is true or no prior state exists, snaps immediately (`alpha = 1.0`).
    /// - When `grade_key` changes (user switched preset or sliders), smooths diagnostics normally
    ///   but snaps the 3D LUT immediately so UI controls never feel sluggish.
    pub fn update(
        &mut self,
        raw_diag: ImageDiagnostics,
        target_lut: Lut3D,
        grade_key: &str,
        force_reset: bool,
    ) -> (ImageDiagnostics, Lut3D) {
        if force_reset || self.smoothed_diag.is_none() || self.smoothed_lut.is_none() {
            self.smoothed_diag = Some(raw_diag.clone());
            self.smoothed_lut = Some(target_lut.clone());
            self.last_grade_key = Some(grade_key.to_string());
            return (raw_diag, target_lut);
        }

        let grade_changed = self
            .last_grade_key
            .as_deref()
            .map(|k| k != grade_key)
            .unwrap_or(true);

        let prev_diag = self.smoothed_diag.as_ref().unwrap();
        let prev_lut = self.smoothed_lut.as_ref().unwrap();

        if !grade_changed && is_within_deadband(prev_diag, &raw_diag) {
            return (prev_diag.clone(), prev_lut.clone());
        }

        let a = self.alpha;
        let next_diag = blend_diagnostics_ema(prev_diag, &raw_diag, a);
        let next_lut = if grade_changed || prev_lut.size != target_lut.size {
            target_lut
        } else {
            blend_lut_ema(prev_lut, &target_lut, a)
        };

        self.smoothed_diag = Some(next_diag.clone());
        self.smoothed_lut = Some(next_lut.clone());
        self.last_grade_key = Some(grade_key.to_string());
        (next_diag, next_lut)
    }
}

#[inline]
fn is_within_deadband(prev: &ImageDiagnostics, curr: &ImageDiagnostics) -> bool {
    (curr.mean_luma - prev.mean_luma).abs() < 1.1
        && (curr.p1_luma - prev.p1_luma).abs() < 1.4
        && (curr.p99_luma - prev.p99_luma).abs() < 1.4
        && (curr.neutral_cast_a - prev.neutral_cast_a).abs() < 0.75
        && (curr.neutral_cast_b - prev.neutral_cast_b).abs() < 0.75
        && (curr.sharpness_score - prev.sharpness_score).abs() < 2.2
}

fn blend_hist_ema(prev: &[u32], curr: &[u32], alpha: f32) -> Vec<u32> {
    if prev.len() != curr.len() {
        return curr.to_vec();
    }
    prev.iter()
        .zip(curr.iter())
        .map(|(&p, &c)| ema_step(p as f32, c as f32, alpha).round().max(0.0) as u32)
        .collect()
}

fn blend_diagnostics_ema(
    prev: &ImageDiagnostics,
    curr: &ImageDiagnostics,
    alpha: f32,
) -> ImageDiagnostics {
    let mean_luma = ema_step(prev.mean_luma, curr.mean_luma, alpha).clamp(0.0, 100.0);
    let p1_luma = ema_step(prev.p1_luma, curr.p1_luma, alpha).clamp(0.0, 100.0);
    let p99_luma = ema_step(prev.p99_luma, curr.p99_luma, alpha).clamp(p1_luma, 100.0);
    let neutral_cast_a = ema_step(prev.neutral_cast_a, curr.neutral_cast_a, alpha);
    let neutral_cast_b = ema_step(prev.neutral_cast_b, curr.neutral_cast_b, alpha);

    let skin_mean_lab = match (prev.skin_mean_lab, curr.skin_mean_lab) {
        (Some(p), Some(c)) => Some([
            ema_step(p[0], c[0], alpha),
            ema_step(p[1], c[1], alpha),
            ema_step(p[2], c[2], alpha),
        ]),
        (None, Some(c)) => Some(c),
        (Some(p), None) if curr.skin_pixel_pct > 0.4 => Some(p),
        _ => None,
    };

    ImageDiagnostics {
        width: curr.width,
        height: curr.height,
        histogram_luma: blend_hist_ema(&prev.histogram_luma, &curr.histogram_luma, alpha),
        histogram_r: blend_hist_ema(&prev.histogram_r, &curr.histogram_r, alpha),
        histogram_g: blend_hist_ema(&prev.histogram_g, &curr.histogram_g, alpha),
        histogram_b: blend_hist_ema(&prev.histogram_b, &curr.histogram_b, alpha),
        mean_luma,
        p1_luma,
        p99_luma,
        dynamic_range_stops: ema_step(prev.dynamic_range_stops, curr.dynamic_range_stops, alpha)
            .clamp(1.0, 14.0),
        shadow_clip_pct: ema_step(prev.shadow_clip_pct, curr.shadow_clip_pct, alpha)
            .clamp(0.0, 100.0),
        highlight_clip_pct: ema_step(prev.highlight_clip_pct, curr.highlight_clip_pct, alpha)
            .clamp(0.0, 100.0),
        brightness_score: ema_step(prev.brightness_score, curr.brightness_score, alpha)
            .clamp(0.0, 100.0),
        shadow_headroom_pct: p1_luma,
        highlight_headroom_pct: (100.0 - p99_luma).clamp(0.0, 100.0),
        sharpness_score: ema_step(prev.sharpness_score, curr.sharpness_score, alpha)
            .clamp(0.0, 100.0),
        noise_estimate: ema_step(prev.noise_estimate, curr.noise_estimate, alpha)
            .clamp(0.0, 100.0),
        lab_mean_a: ema_step(prev.lab_mean_a, curr.lab_mean_a, alpha),
        lab_mean_b: ema_step(prev.lab_mean_b, curr.lab_mean_b, alpha),
        neutral_cast_a,
        neutral_cast_b,
        cast_description: describe_color_cast(neutral_cast_a, neutral_cast_b),
        dominant_palette: curr.dominant_palette.clone(),
        skin_pixel_pct: ema_step(prev.skin_pixel_pct, curr.skin_pixel_pct, alpha)
            .clamp(0.0, 100.0),
        skin_mean_lab,
    }
}

fn blend_lut_ema(prev: &Lut3D, target: &Lut3D, alpha: f32) -> Lut3D {
    let mut data = Vec::with_capacity(target.data.len());
    for (p, t) in prev.data.iter().zip(target.data.iter()) {
        data.push([
            ema_step(p[0], t[0], alpha).clamp(0.0, 1.0),
            ema_step(p[1], t[1], alpha).clamp(0.0, 1.0),
            ema_step(p[2], t[2], alpha).clamp(0.0, 1.0),
        ]);
    }
    Lut3D {
        size: target.size,
        data,
    }
}

/// Concise scene/illuminant label for the Live Cam Diagnostic HUD.
pub fn classify_scene_lighting(diag: &ImageDiagnostics) -> String {
    if diag.mean_luma < 26.0 {
        return "Low-Key / Dim".to_string();
    }
    if (diag.highlight_clip_pct > 4.0 && diag.shadow_clip_pct > 3.5)
        || (diag.dynamic_range_stops > 10.4 && diag.mean_luma < 45.0)
    {
        return "Backlit Contrast".to_string();
    }
    if diag.neutral_cast_b > 11.0 {
        return "Warm Tungsten".to_string();
    }
    if diag.neutral_cast_b > 4.8 {
        return "Warm Key".to_string();
    }
    if diag.neutral_cast_b < -5.0 {
        return "Cool Daylight".to_string();
    }
    if diag.neutral_cast_a < -4.2 {
        return "Fluorescent Tint".to_string();
    }
    if diag.mean_luma > 71.0 {
        return "High-Key Bright".to_string();
    }
    "Balanced Studio".to_string()
}

/// Concise exposure status badge label for the Live Cam Diagnostic HUD.
pub fn describe_exposure_status(diag: &ImageDiagnostics) -> String {
    if diag.mean_luma < 28.0 {
        "Underexposed".to_string()
    } else if diag.mean_luma < 40.0 {
        "Low Key".to_string()
    } else if diag.mean_luma > 74.0 || diag.highlight_clip_pct > 6.5 {
        "Hot Highlights".to_string()
    } else if diag.mean_luma > 63.0 {
        "Bright Key".to_string()
    } else {
        "Balanced EV".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color_engine::analyzer::analyze_image;
    use crate::color_engine::RgbF32Image;

    #[test]
    fn test_ema_deadband_rejects_flicker_and_converges_smoothly() {
        let mut smoother = LiveLightingSmoother::new(DEFAULT_LIVE_EMA_ALPHA);

        let base_img = RgbF32Image::new(16, 16, vec![0.42; 16 * 16 * 3]);
        let base_diag = analyze_image(&base_img);
        let base_lut = Lut3D::identity(17);

        let (d0, l0) = smoother.update(base_diag.clone(), base_lut.clone(), "adaptive:auto", false);
        assert!((d0.mean_luma - base_diag.mean_luma).abs() < 1e-4);

        // 1. Sub-threshold room-light ripple (+0.35 L*, +0.20 b*) must be completely ignored by deadband
        let mut jitter_diag = base_diag.clone();
        jitter_diag.mean_luma += 0.35;
        jitter_diag.neutral_cast_b += 0.20;
        let mut shifted_lut = base_lut.clone();
        for rgb in &mut shifted_lut.data {
            rgb[0] = (rgb[0] + 0.08).min(1.0);
        }
        let (d_jit, l_jit) = smoother.update(jitter_diag, shifted_lut.clone(), "adaptive:auto", false);
        assert_eq!(d_jit.mean_luma, d0.mean_luma, "deadband must reject minor luma jitter");
        assert_eq!(l_jit.data[1000], l0.data[1000], "deadband must freeze LUT on minor ripple");

        // 2. Real scene lighting step (+24 L*, warm tungsten +14 b*) converges smoothly without overshoot
        let mut warm_diag = base_diag.clone();
        warm_diag.mean_luma += 24.0;
        warm_diag.brightness_score += 24.0;
        warm_diag.neutral_cast_b += 14.0;

        let mut prev_luma = d0.mean_luma;
        let mut prev_lut_r = l0.data[1000][0];
        let target_lut_r = shifted_lut.data[1000][0];

        for _ in 0..8 {
            let (dn, ln) =
                smoother.update(warm_diag.clone(), shifted_lut.clone(), "adaptive:auto", false);
            assert!(
                dn.mean_luma > prev_luma && dn.mean_luma <= warm_diag.mean_luma,
                "EMA luma must step monotonically toward target without overshoot"
            );
            assert!(
                ln.data[1000][0] > prev_lut_r && ln.data[1000][0] <= target_lut_r + 1e-6,
                "EMA LUT vertex must step monotonically toward target"
            );
            prev_luma = dn.mean_luma;
            prev_lut_r = ln.data[1000][0];
        }
        assert!(
            (prev_luma - warm_diag.mean_luma).abs() < 2.5,
            "EMA should converge near target after 8 ticks"
        );
        assert_eq!(classify_scene_lighting(&warm_diag), "Warm Tungsten");
    }
}

use super::analyzer::ImageDiagnostics;
use super::lut::Lut3D;
use super::{lab_to_srgb, skin_tone_weight, srgb_to_lab};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveStyle {
    AutoBalance,
    CinematicComplementary,
    FilmEmulation,
    MoodyEditorial,
}

impl AdaptiveStyle {
    pub fn display_name(&self) -> &'static str {
        match self {
            AdaptiveStyle::AutoBalance => "Auto Balance",
            AdaptiveStyle::CinematicComplementary => "Cinematic Complementary",
            AdaptiveStyle::FilmEmulation => "Film Emulation",
            AdaptiveStyle::MoodyEditorial => "Moody Editorial",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiVisionRefinement {
    pub scene_type: String,
    pub lighting_summary: String,
    pub temp_offset: f32,
    pub tint_offset: f32,
    pub contrast_offset: f32,
    pub saturation_scale: f32,
    pub skin_protection_floor: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptiveProposal {
    pub style: AdaptiveStyle,
    pub title: String,
    pub subtitle: String,
    pub rationale: String,
    pub recommended_skin_protection: f32,
    #[serde(default)]
    pub recommended_brightness: f32,
    #[serde(default)]
    pub recommended_sharpness: f32,
}

fn compute_adaptive_sharpness_rec(diag: &ImageDiagnostics, scale: f32) -> f32 {
    let base = if diag.sharpness_score < 50.0 {
        ((50.0 - diag.sharpness_score) * 0.60).clamp(4.0, 28.0)
    } else {
        4.0
    };
    let noise_atten = 1.0 - (diag.noise_estimate / 65.0).clamp(0.0, 0.85);
    (base * noise_atten * scale).round().clamp(0.0, 28.0)
}

pub fn build_adaptive_proposals(
    diag: &ImageDiagnostics,
    ai: Option<&AiVisionRefinement>,
) -> Vec<AdaptiveProposal> {
    let skin_rec: f32 = if diag.skin_pixel_pct > 5.0 {
        75.0
    } else if diag.skin_pixel_pct > 1.5 {
        50.0
    } else {
        25.0
    };
    let skin_rec = ai
        .map(|a| skin_rec.max(a.skin_protection_floor))
        .unwrap_or(skin_rec);

    let scene_tag = ai
        .map(|a| format!(" · AI: {}", a.scene_type))
        .unwrap_or_default();

    let dominant_hex = diag
        .dominant_palette
        .first()
        .map(|s| s.hex.as_str())
        .unwrap_or("#808080");

    let shp_clean = compute_adaptive_sharpness_rec(diag, 1.0);
    let shp_cinema = compute_adaptive_sharpness_rec(diag, 0.85);
    let shp_film = compute_adaptive_sharpness_rec(diag, 0.35);

    let exposure_note = if diag.brightness_score < 40.0 {
        format!(" Lifts dark exposure (Bri {:.0}).", diag.brightness_score)
    } else if diag.brightness_score > 67.0 {
        format!(" Recovers bright exposure (Bri {:.0}).", diag.brightness_score)
    } else {
        String::new()
    };
    let sharp_note = if shp_clean >= 10.0 {
        format!(" Adds +{:.0} acutance for soft focus.", shp_clean)
    } else {
        String::new()
    };

    vec![
        AdaptiveProposal {
            style: AdaptiveStyle::AutoBalance,
            title: "Auto Balance".to_string(),
            subtitle: format!("Neutralize cast & optimize {:.1} EV{}", diag.dynamic_range_stops, scene_tag),
            rationale: format!(
                "Corrects {} (a* {:+.1}, b* {:+.1}) and anchors P1/P99 contrast.{}{}",
                diag.cast_description, diag.neutral_cast_a, diag.neutral_cast_b, exposure_note, sharp_note
            ),
            recommended_skin_protection: skin_rec,
            recommended_brightness: 0.0,
            recommended_sharpness: shp_clean,
        },
        AdaptiveProposal {
            style: AdaptiveStyle::CinematicComplementary,
            title: "Cinematic Complementary".to_string(),
            subtitle: format!("Complementary split-tone vs {}{}", dominant_hex, scene_tag),
            rationale: format!(
                "Steers shadows opposite dominant scene hue while protecting {:.0}% detected skin.{}",
                diag.skin_pixel_pct, exposure_note
            ),
            recommended_skin_protection: skin_rec.max(65.0),
            recommended_brightness: 0.0,
            recommended_sharpness: shp_cinema,
        },
        AdaptiveProposal {
            style: AdaptiveStyle::FilmEmulation,
            title: "Film Emulation".to_string(),
            subtitle: format!("Soft shoulder roll-off & lifted toe{}", scene_tag),
            rationale: if diag.highlight_clip_pct > 1.0 {
                format!(
                    "Compresses upper highlights ({:.1}% near clip) with warm halation & matte black floor.",
                    diag.highlight_clip_pct
                )
            } else {
                format!(
                    "Analog print S-curve with lifted matte shadows and subtle warm mid-highs.{}",
                    exposure_note
                )
            },
            recommended_skin_protection: skin_rec.max(55.0),
            recommended_brightness: 0.0,
            recommended_sharpness: shp_film,
        },
        AdaptiveProposal {
            style: AdaptiveStyle::MoodyEditorial,
            title: "Moody / Editorial".to_string(),
            subtitle: format!("Controlled chroma & deep midtones{}", scene_tag),
            rationale: format!(
                "Attenuates secondary background saturation while retaining key focal accents.{}",
                sharp_note
            ),
            recommended_skin_protection: skin_rec.max(70.0),
            recommended_brightness: 0.0,
            recommended_sharpness: shp_cinema,
        },
    ]
}

/// Generates a base `Lut3D` (`17` for preview, `33` for `.cube` / Photoshop / Batch) tailored to `diag`.
pub fn generate_adaptive_base_lut(
    size: usize,
    style: AdaptiveStyle,
    skin_protection_pct: f32,
    diag: &ImageDiagnostics,
    ai: Option<&AiVisionRefinement>,
) -> Lut3D {
    let skin_prot = (skin_protection_pct / 100.0).clamp(0.0, 1.0);

    // Determine dominant non-skin hue angle in CIELAB for complementary/editorial steering
    let mut dom_hue = 0.72f32; // default warm-amber key
    for sw in &diag.dominant_palette {
        let chroma = (sw.lab[1] * sw.lab[1] + sw.lab[2] * sw.lab[2]).sqrt();
        let sw_skin = skin_tone_weight(sw.lab[0], sw.lab[1], sw.lab[2]);
        if chroma > 7.0 && (sw_skin < 0.45 || diag.dominant_palette.len() == 1) {
            dom_hue = sw.lab[2].atan2(sw.lab[1]);
            break;
        }
    }
    let comp_hue = dom_hue + std::f32::consts::PI;

    // Adaptive exposure / black-white stretch derived from P1 and P99 luminance
    let black_anchor = (diag.p1_luma * 0.65).clamp(0.0, 14.0);
    let white_anchor = (100.0 - (100.0 - diag.p99_luma) * 0.65).clamp(84.0, 100.0);
    let range_span = (white_anchor - black_anchor).max(40.0);

    // Cast neutralization offsets (clamped so bold creative lighting isn't destroyed)
    let cast_corr_a = (-diag.neutral_cast_a * 0.68).clamp(-14.0, 14.0);
    let cast_corr_b = (-diag.neutral_cast_b * 0.68).clamp(-16.0, 16.0);

    let ai_da = ai.map(|a| (a.tint_offset * 0.18).clamp(-8.0, 8.0)).unwrap_or(0.0);
    let ai_db = ai.map(|a| (a.temp_offset * 0.22).clamp(-10.0, 10.0)).unwrap_or(0.0);
    let ai_contrast = ai.map(|a| (a.contrast_offset * 0.01).clamp(-0.2, 0.2)).unwrap_or(0.0);
    let ai_sat = ai.map(|a| a.saturation_scale.clamp(0.75, 1.25)).unwrap_or(1.0);

    // Adaptive brightness lift / highlight recovery anchored to headroom
    let eff_bright = if diag.brightness_score > 0.1 {
        diag.brightness_score
    } else {
        diag.mean_luma
    };
    let auto_bright_l = if eff_bright < 42.0 {
        let lift = (42.0 - eff_bright) * 0.24;
        let max_safe = (diag.highlight_headroom_pct * 0.8 + 2.5).clamp(2.5, 7.5);
        lift.min(max_safe)
    } else if eff_bright > 66.0 {
        -((eff_bright - 66.0) * 0.20).clamp(0.0, 6.0)
    } else {
        0.0
    };

    Lut3D::from_operator(size, move |rgb| {
        let orig_lab = srgb_to_lab(rgb[0], rgb[1], rgb[2]);
        let mut l = orig_lab[0];
        let mut a = orig_lab[1];
        let mut b = orig_lab[2];

        let w_skin = skin_tone_weight(orig_lab[0], orig_lab[1], orig_lab[2]) * skin_prot;
        let ln = (l / 100.0).clamp(0.0, 1.0);
        // Taper color shifts at pure black/white to prevent clipping tint casts
        let mid_envelope = (4.0 * ln * (1.0 - ln)).max(0.0).powf(0.45);

        match style {
            AdaptiveStyle::AutoBalance => {
                // Stretch dynamic range gently + mild S-curve
                let stretched = ((l - black_anchor) / range_span).clamp(0.0, 1.0);
                let s_curve = smooth_s_curve(stretched, 0.14 + ai_contrast);
                l = l * 0.25 + (s_curve * 100.0) * 0.75;

                // Neutralize color cast, gently preserving natural skin warmth
                let corr_scale = mid_envelope * (1.0 - 0.35 * w_skin);
                a += (cast_corr_a + ai_da) * corr_scale;
                b += (cast_corr_b + ai_db) * corr_scale;

                // Subtle chroma vitality boost
                let sat = 1.05 * ai_sat;
                a *= sat;
                b *= sat;
            }
            AdaptiveStyle::CinematicComplementary => {
                // Partial cast cleanup first
                a += (cast_corr_a * 0.4 + ai_da) * mid_envelope;
                b += (cast_corr_b * 0.4 + ai_db) * mid_envelope;

                // Crisp cinema contrast curve
                let s = smooth_s_curve(ln, 0.24 + ai_contrast);
                l = (s * 100.0).clamp(0.0, 100.0);

                // Complementary shadow push & warm-key highlight push
                let shadow_w = (1.0 - ln).powi(2) * (1.0 - 0.2 * (1.0 - ln)) * (1.0 - 0.8 * w_skin);
                let highlight_w = ln.powi(2) * (1.0 - ln).max(0.0).powf(0.35) * (1.0 - 0.55 * w_skin);

                let sh_strength = 9.5f32;
                let hi_strength = 6.5f32;

                a += comp_hue.cos() * sh_strength * shadow_w + dom_hue.cos() * hi_strength * highlight_w;
                b += comp_hue.sin() * sh_strength * shadow_w + dom_hue.sin() * hi_strength * highlight_w;

                let sat = (1.04 * ai_sat) * (1.0 - 0.08 * w_skin) + 0.08 * w_skin;
                a *= sat;
                b *= sat;
            }
            AdaptiveStyle::FilmEmulation => {
                // Adaptive toe lift (more lift if shadows aren't already washed out) & soft print shoulder
                let toe_lift = if diag.p1_luma < 8.0 { 4.8 } else { 2.6 };
                let s = smooth_s_curve(ln, 0.20 + ai_contrast);
                // Logarithmic highlight roll-off above 0.75
                let rolled = if s > 0.74 {
                    0.74 + 0.235 * (1.0 - (-((s - 0.74) / 0.26) * 1.9).exp())
                } else {
                    s
                };
                l = toe_lift + rolled * (98.2 - toe_lift);

                // Subtle cooling in deep shadows + warm halation in upper midtones
                let sh_w = (1.0 - ln).powi(2) * mid_envelope * (1.0 - 0.7 * w_skin);
                let hi_w = ln.max(0.0).powf(1.4) * (1.0 - ln).max(0.0).powf(0.4) * (1.0 - 0.45 * w_skin);
                a += -1.8 * sh_w + (2.6 + ai_da) * hi_w + cast_corr_a * 0.3 * mid_envelope;
                b += -3.4 * sh_w + (5.2 + ai_db) * hi_w + cast_corr_b * 0.3 * mid_envelope;

                // Film chroma taper in extreme shadows & highlights
                let film_sat = (0.94 + 0.14 * mid_envelope) * ai_sat;
                let eff_sat = film_sat * (1.0 - w_skin) + 1.0 * w_skin;
                a *= eff_sat;
                b *= eff_sat;
            }
            AdaptiveStyle::MoodyEditorial => {
                // Deeper lower-midtones, restrained highlights
                let moody_l = smooth_s_curve(ln.max(0.0).powf(1.08), 0.26 + ai_contrast);
                l = 2.2 + moody_l * 94.5;

                // Attenuate chroma on background hues while keeping focal dominant hue & skin intact
                let px_hue = b.atan2(a);
                let hue_cos = (px_hue - dom_hue).cos(); // +1 near dominant hue, -1 opposite
                let accent_keep = ((hue_cos + 1.0) * 0.5).max(0.0).powf(1.6); // 0..1
                let keep = accent_keep.max(w_skin);
                let chroma_scale = (0.62 + 0.40 * keep) * ai_sat;

                a = a * chroma_scale + (cast_corr_a * 0.25 + ai_da - 1.2 * (1.0 - ln)) * mid_envelope * (1.0 - w_skin);
                b = b * chroma_scale + (cast_corr_b * 0.25 + ai_db - 2.6 * (1.0 - ln)) * mid_envelope * (1.0 - w_skin);
            }
        }

        // Blend back original skin hue angle proportionally to w_skin
        if w_skin > 0.01 {
            a = a * (1.0 - 0.65 * w_skin) + orig_lab[1] * (0.65 * w_skin);
            b = b * (1.0 - 0.65 * w_skin) + orig_lab[2] * (0.65 * w_skin);
        }

        // Apply scene-adaptive brightness lift/recovery smoothly across shadows & midtones
        // NOTE: Use non-negative parabola `(4 * l_norm * (1 - l_norm)).max(0.0)` instead of `(PI * l_norm).sin()`
        // because `f32::consts::PI > π` makes `(PI * 1.0_f32).sin()` negative (-8.74e-8), causing `.powf(0.75)` -> NaN on pure white!
        if auto_bright_l.abs() > 0.05 {
            let style_weight = match style {
                AdaptiveStyle::AutoBalance => 1.0,
                AdaptiveStyle::CinematicComplementary | AdaptiveStyle::FilmEmulation => 0.75,
                AdaptiveStyle::MoodyEditorial => 0.45,
            };
            let l_norm = (l / 100.0).clamp(0.0, 1.0);
            let env = (4.0 * l_norm * (1.0 - l_norm)).max(0.0).powf(0.75);
            l += auto_bright_l * style_weight * env;
        }

        lab_to_srgb(l.clamp(0.0, 100.0), a, b)
    })
}

#[inline]
fn smooth_s_curve(x: f32, amount: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    // Smooth sine-based S-curve preserving 0, 0.5, and 1 endpoints cleanly
    let delta = (std::f32::consts::TAU * x).sin() * (-0.12 * amount);
    (x + delta).clamp(0.0, 1.0)
}

/// Optional online scene analysis via Gemini 2.5 Flash using pure-Rust `ureq`.
/// Never required — ChromaBridge runs 100% offline when no API key is configured.
pub fn query_gemini_vision(
    proxy_jpeg_bytes: &[u8],
    api_key: &str,
    diag: &ImageDiagnostics,
) -> Result<AiVisionRefinement, String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err("No Gemini API key configured in Settings.".to_string());
    }

    let b64_img = base64::engine::general_purpose::STANDARD.encode(proxy_jpeg_bytes);
    let prompt = format!(
        "Analyze this photograph for professional color grading in Photoshop. \
         Measured LAB cast: a*={:.1}, b*={:.1}, dynamic range={:.1} EV, skin area={:.1}%. \
         Return strict JSON with keys: \
         sceneType (short label e.g. 'Golden Hour Portrait', 'Moody Street Night', 'Studio Product', 'Alpine Landscape'), \
         lightingSummary (1 concise sentence), \
         tempOffset (float -25 to 25), \
         tintOffset (float -20 to 20), \
         contrastOffset (float -15 to 15), \
         saturationScale (float 0.80 to 1.20), \
         skinProtectionFloor (float 0 to 90).",
        diag.neutral_cast_a, diag.neutral_cast_b, diag.dynamic_range_stops, diag.skin_pixel_pct
    );

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
        trimmed
    );

    let body = serde_json::json!({
        "contents": [{
            "parts": [
                { "text": prompt },
                {
                    "inline_data": {
                        "mime_type": "image/jpeg",
                        "data": b64_img
                    }
                }
            ]
        }],
        "generationConfig": {
            "responseMimeType": "application/json",
            "temperature": 0.2
        }
    });

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .build();

    let resp = agent
        .post(&url)
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| format!("Gemini Vision request failed: {e}"))?;

    let root: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Failed to parse Gemini JSON response: {e}"))?;

    let text = root["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .ok_or_else(|| "Gemini response did not include candidate JSON text.".to_string())?;

    serde_json::from_str::<AiVisionRefinement>(text)
        .map_err(|e| format!("Invalid Gemini schema payload: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color_engine::analyzer::analyze_image;
    use crate::color_engine::{FineTuneParams, RgbF32Image};

    #[test]
    fn test_pure_white_and_highlights_never_turn_black_or_nan() {
        // Test dark (underexposed -> triggers +auto_bright_l), mid, and bright (overexposed -> triggers -auto_bright_l) scenes
        for &scene_val in &[0.18_f32, 0.50, 0.85] {
            let img = RgbF32Image::new(16, 16, vec![scene_val; 16 * 16 * 3]);
            let diag = analyze_image(&img);

            for style in [
                AdaptiveStyle::AutoBalance,
                AdaptiveStyle::CinematicComplementary,
                AdaptiveStyle::FilmEmulation,
                AdaptiveStyle::MoodyEditorial,
            ] {
                let base_lut = generate_adaptive_base_lut(17, style, 75.0, &diag, None);
                let ft = FineTuneParams {
                    brightness: 25.0,
                    contrast: 15.0,
                    shadow_sat: 30.0,
                    highlight_sat: 25.0,
                    ..FineTuneParams::default()
                };
                let baked = base_lut.bake_with_fine_tune(&ft, true);

                for vertex in &baked.data {
                    for &ch in vertex {
                        assert!(
                            ch.is_finite() && (0.0..=1.0).contains(&ch),
                            "non-finite or out-of-range LUT vertex {:?} for {:?}",
                            vertex,
                            style
                        );
                    }
                }

                // Pure white [1, 1, 1] and near-white [0.96, 0.98, 1.0] must remain bright white (never NaN -> 0 black!)
                for white_px in [[1.0_f32, 1.0, 1.0], [0.96, 0.98, 1.0], [0.99, 0.99, 0.99]] {
                    let graded = baked.sample_trilinear(white_px);
                    for &ch in &graded {
                        assert!(
                            ch.is_finite() && ch > 0.85,
                            "white pixel {:?} turned dark {:?} under {:?} (scene={})",
                            white_px,
                            graded,
                            style,
                            scene_val
                        );
                    }
                }

                // Pure black [0, 0, 0] must also remain finite
                let black_graded = baked.sample_trilinear([0.0, 0.0, 0.0]);
                for &ch in &black_graded {
                    assert!(ch.is_finite() && (0.0..=0.35).contains(&ch));
                }
            }
        }
    }
}

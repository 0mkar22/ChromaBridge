use super::{lab_to_srgb, rgb_to_hex, skin_tone_weight, srgb_to_lab, RgbF32Image};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteSwatch {
    pub hex: String,
    pub rgb: [u8; 3],
    pub lab: [f32; 3],
    pub weight: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageDiagnostics {
    pub width: u32,
    pub height: u32,
    pub histogram_luma: Vec<u32>,
    pub histogram_r: Vec<u32>,
    pub histogram_g: Vec<u32>,
    pub histogram_b: Vec<u32>,
    pub mean_luma: f32,
    pub p1_luma: f32,
    pub p99_luma: f32,
    pub dynamic_range_stops: f32,
    pub shadow_clip_pct: f32,
    pub highlight_clip_pct: f32,
    #[serde(default)]
    pub brightness_score: f32,
    #[serde(default)]
    pub shadow_headroom_pct: f32,
    #[serde(default)]
    pub highlight_headroom_pct: f32,
    #[serde(default)]
    pub sharpness_score: f32,
    #[serde(default)]
    pub noise_estimate: f32,
    pub lab_mean_a: f32,
    pub lab_mean_b: f32,
    pub neutral_cast_a: f32,
    pub neutral_cast_b: f32,
    pub cast_description: String,
    pub dominant_palette: Vec<PaletteSwatch>,
    pub skin_pixel_pct: f32,
    pub skin_mean_lab: Option<[f32; 3]>,
}

const HIST_BINS: usize = 64;

pub fn analyze_image(img: &RgbF32Image) -> ImageDiagnostics {
    let sample_img = img.downsample_max_edge(128);
    let total_pixels = ((sample_img.width as usize) * (sample_img.height as usize)).max(1);

    let mut hist_luma = vec![0u32; HIST_BINS];
    let mut hist_r = vec![0u32; HIST_BINS];
    let mut hist_g = vec![0u32; HIST_BINS];
    let mut hist_b = vec![0u32; HIST_BINS];
    let mut fine_luma_hist = [0u32; 256];

    let mut sum_l = 0.0f64;
    let mut sum_a = 0.0f64;
    let mut sum_b = 0.0f64;

    let mut neutral_weight_sum = 0.0f64;
    let mut neutral_a_sum = 0.0f64;
    let mut neutral_b_sum = 0.0f64;

    let mut shadow_clipped = 0usize;
    let mut highlight_clipped = 0usize;

    let mut skin_weight_sum = 0.0f64;
    let mut skin_l_sum = 0.0f64;
    let mut skin_a_sum = 0.0f64;
    let mut skin_b_sum = 0.0f64;

    let mut lab_samples: Vec<[f32; 3]> = Vec::with_capacity(total_pixels);

    for chunk in sample_img.data.chunks_exact(3) {
        let r = chunk[0].clamp(0.0, 1.0);
        let g = chunk[1].clamp(0.0, 1.0);
        let b = chunk[2].clamp(0.0, 1.0);

        let rb = ((r * ((HIST_BINS - 1) as f32)).round() as usize).min(HIST_BINS - 1);
        let gb = ((g * ((HIST_BINS - 1) as f32)).round() as usize).min(HIST_BINS - 1);
        let bb = ((b * ((HIST_BINS - 1) as f32)).round() as usize).min(HIST_BINS - 1);
        hist_r[rb] += 1;
        hist_g[gb] += 1;
        hist_b[bb] += 1;

        let lab = srgb_to_lab(r, g, b);
        let l = lab[0];
        let a = lab[1];
        let b_val = lab[2];
        lab_samples.push(lab);

        let lb64 = (((l / 100.0) * ((HIST_BINS - 1) as f32)).round() as usize).min(HIST_BINS - 1);
        hist_luma[lb64] += 1;
        let lb256 = (((l / 100.0) * 255.0).round() as usize).min(255);
        fine_luma_hist[lb256] += 1;

        if l <= 2.0 {
            shadow_clipped += 1;
        }
        if l >= 98.0 {
            highlight_clipped += 1;
        }

        sum_l += l as f64;
        sum_a += a as f64;
        sum_b += b_val as f64;

        // Mid-luminance low/medium-chroma pixels reveal illuminant cast best
        if (12.0..=90.0).contains(&l) {
            let chroma = (a * a + b_val * b_val).sqrt();
            let w = (1.0 / (1.0 + (chroma / 22.0).powi(2))) as f64;
            neutral_weight_sum += w;
            neutral_a_sum += (a as f64) * w;
            neutral_b_sum += (b_val as f64) * w;
        }

        let sw = skin_tone_weight(l, a, b_val) as f64;
        if sw > 0.15 {
            skin_weight_sum += sw;
            skin_l_sum += (l as f64) * sw;
            skin_a_sum += (a as f64) * sw;
            skin_b_sum += (b_val as f64) * sw;
        }
    }

    let n = total_pixels as f64;
    let mean_luma = (sum_l / n) as f32;
    let lab_mean_a = (sum_a / n) as f32;
    let lab_mean_b = (sum_b / n) as f32;

    let (neutral_cast_a, neutral_cast_b) = if neutral_weight_sum > 1e-5 {
        (
            (neutral_a_sum / neutral_weight_sum) as f32,
            (neutral_b_sum / neutral_weight_sum) as f32,
        )
    } else {
        (lab_mean_a, lab_mean_b)
    };

    let p1_luma = percentile_from_hist(&fine_luma_hist, total_pixels, 0.01);
    let p99_luma = percentile_from_hist(&fine_luma_hist, total_pixels, 0.99);

    // Estimate usable dynamic range in EV stops from P1..P99 luminance spread
    let lin_low = ((p1_luma / 100.0).powf(2.2)).max(0.0015);
    let lin_high = ((p99_luma / 100.0).powf(2.2)).max(lin_low + 0.001);
    let dynamic_range_stops = (lin_high / lin_low).log2().clamp(1.0, 14.0);

    let shadow_clip_pct = ((shadow_clipped as f64 / n) * 100.0) as f32;
    let highlight_clip_pct = ((highlight_clipped as f64 / n) * 100.0) as f32;

    let brightness_score = mean_luma.clamp(0.0, 100.0);
    let shadow_headroom_pct = p1_luma.clamp(0.0, 100.0);
    let highlight_headroom_pct = (100.0 - p99_luma).clamp(0.0, 100.0);
    let (sharpness_score, noise_estimate) = compute_acutance_and_noise(img);

    let cast_description = describe_color_cast(neutral_cast_a, neutral_cast_b);
    let dominant_palette = extract_kmeans_palette(&lab_samples, 5);

    let skin_pixel_pct = ((skin_weight_sum / n) * 100.0).clamp(0.0, 100.0) as f32;
    let skin_mean_lab = if skin_weight_sum > (n * 0.01) {
        Some([
            (skin_l_sum / skin_weight_sum) as f32,
            (skin_a_sum / skin_weight_sum) as f32,
            (skin_b_sum / skin_weight_sum) as f32,
        ])
    } else {
        None
    };

    ImageDiagnostics {
        width: img.width,
        height: img.height,
        histogram_luma: hist_luma,
        histogram_r: hist_r,
        histogram_g: hist_g,
        histogram_b: hist_b,
        mean_luma,
        p1_luma,
        p99_luma,
        dynamic_range_stops,
        shadow_clip_pct,
        highlight_clip_pct,
        brightness_score,
        shadow_headroom_pct,
        highlight_headroom_pct,
        sharpness_score,
        noise_estimate,
        lab_mean_a,
        lab_mean_b,
        neutral_cast_a,
        neutral_cast_b,
        cast_description,
        dominant_palette,
        skin_pixel_pct,
        skin_mean_lab,
    }
}

fn percentile_from_hist(hist: &[u32; 256], total: usize, q: f32) -> f32 {
    let target = ((total as f32) * q).round() as u32;
    let mut acc = 0u32;
    for (i, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= target {
            return (i as f32 / 255.0) * 100.0;
        }
    }
    100.0
}

/// Computes `(sharpness_score, noise_estimate)` in `[0.0, 100.0]` using 3x3 Laplacian variance
/// on perceptual luminance (normalized to `max_edge <= 384`), separating true structural edge acutance
/// from flat-area high-frequency sensor noise.
fn compute_acutance_and_noise(img: &RgbF32Image) -> (f32, f32) {
    let probe = img.downsample_max_edge(384);
    let w = probe.width as usize;
    let h = probe.height as usize;
    if w < 3 || h < 3 {
        return (50.0, 0.0);
    }

    let mut y_plane = Vec::with_capacity(w * h);
    for px in probe.data.chunks_exact(3) {
        y_plane.push((0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]).clamp(0.0, 1.0));
    }

    let mut count = 0usize;
    let mut sum_lap = 0.0f64;
    let mut sum_lap_sq = 0.0f64;
    let mut flat_hist = [0u32; 128];
    let mut flat_count = 0usize;

    for y in 1..(h - 1) {
        let r_prev = (y - 1) * w;
        let r_curr = y * w;
        let r_next = (y + 1) * w;
        for x in 1..(w - 1) {
            let c = y_plane[r_curr + x];
            let left = y_plane[r_curr + x - 1];
            let right = y_plane[r_curr + x + 1];
            let up = y_plane[r_prev + x];
            let down = y_plane[r_next + x];

            let lap = 4.0 * c - left - right - up - down;
            sum_lap += lap as f64;
            sum_lap_sq += (lap as f64) * (lap as f64);
            count += 1;

            let grad = (right - left).abs() + (down - up).abs();
            if grad < 0.045 {
                let bin = ((lap.abs() / 0.12) * 127.0).round().clamp(0.0, 127.0) as usize;
                flat_hist[bin] += 1;
                flat_count += 1;
            }
        }
    }

    if count == 0 {
        return (50.0, 0.0);
    }

    let mean = sum_lap / (count as f64);
    let var_lap = (sum_lap_sq / (count as f64) - mean * mean).max(0.0);

    // Median absolute Laplacian in low-gradient regions estimates high-ISO grain
    let mut mad_flat = 0.0f64;
    if flat_count > 16 {
        let half = (flat_count / 2) as u32;
        let mut acc = 0u32;
        for (i, &c) in flat_hist.iter().enumerate() {
            acc += c;
            if acc >= half {
                mad_flat = ((i as f64) / 127.0) * 0.12;
                break;
            }
        }
    }

    let noise_std = mad_flat * 1.4826;
    let clean_var = (var_lap - noise_std * noise_std).max(0.0);
    let clean_std = clean_var.sqrt() as f32;

    let sharpness_score = ((clean_std / 0.11).powf(0.72) * 100.0).clamp(0.0, 100.0);
    let noise_estimate = ((mad_flat as f32) * 1600.0).clamp(0.0, 100.0);
    (sharpness_score, noise_estimate)
}

pub(crate) fn describe_color_cast(ca: f32, cb: f32) -> String {
    let mag = (ca * ca + cb * cb).sqrt();
    if mag < 2.4 {
        return "Balanced Neutral".to_string();
    }
    let strength = if mag > 9.0 { "Strong " } else { "Subtle " };
    if cb.abs() >= ca.abs() * 1.15 {
        if cb > 0.0 {
            format!("{strength}Warm Amber (+b*)")
        } else {
            format!("{strength}Cool Blue (-b*)")
        }
    } else if ca.abs() >= cb.abs() * 1.15 {
        if ca > 0.0 {
            format!("{strength}Magenta Tint (+a*)")
        } else {
            format!("{strength}Green Tint (-a*)")
        }
    } else if cb > 0.0 && ca > 0.0 {
        format!("{strength}Warm Peach Cast")
    } else if cb > 0.0 && ca < 0.0 {
        format!("{strength}Warm Olive Cast")
    } else if cb < 0.0 && ca < 0.0 {
        format!("{strength}Cool Cyan Cast")
    } else {
        format!("{strength}Cool Violet Cast")
    }
}

/// Deterministic K-means++ in CIELAB space (`k` clusters, 12 iterations).
pub fn extract_kmeans_palette(samples: &[[f32; 3]], k: usize) -> Vec<PaletteSwatch> {
    if samples.is_empty() || k == 0 {
        return Vec::new();
    }

    // Subsample evenly up to 4096 points for fast clustering
    let step = (samples.len() / 4096).max(1);
    let pts: Vec<[f32; 3]> = samples.iter().step_by(step).copied().collect();
    let n = pts.len();
    let k_eff = k.min(n);

    // Deterministic K-means++ seeding: pick furthest point each step from anchor
    let mut centroids = Vec::with_capacity(k_eff);
    centroids.push(pts[n / 2]);

    let mut min_dist_sq = vec![f32::MAX; n];
    for _ in 1..k_eff {
        let last = *centroids.last().unwrap();
        let mut best_idx = 0usize;
        let mut best_dist = -1.0f32;
        for (i, p) in pts.iter().enumerate() {
            let d = lab_dist_sq(*p, last);
            if d < min_dist_sq[i] {
                min_dist_sq[i] = d;
            }
            if min_dist_sq[i] > best_dist {
                best_dist = min_dist_sq[i];
                best_idx = i;
            }
        }
        centroids.push(pts[best_idx]);
    }

    let mut assignments = vec![0usize; n];
    for _iter in 0..12 {
        let mut changed = false;
        for (i, p) in pts.iter().enumerate() {
            let mut best_c = 0usize;
            let mut best_d = f32::MAX;
            for (ci, c) in centroids.iter().enumerate() {
                let d = lab_dist_sq(*p, *c);
                if d < best_d {
                    best_d = d;
                    best_c = ci;
                }
            }
            if assignments[i] != best_c {
                assignments[i] = best_c;
                changed = true;
            }
        }
        if !changed {
            break;
        }

        let mut sums = vec![[0.0f64; 3]; k_eff];
        let mut counts = vec![0usize; k_eff];
        for (p, &ci) in pts.iter().zip(assignments.iter()) {
            sums[ci][0] += p[0] as f64;
            sums[ci][1] += p[1] as f64;
            sums[ci][2] += p[2] as f64;
            counts[ci] += 1;
        }
        for ci in 0..k_eff {
            if counts[ci] > 0 {
                let inv = 1.0 / (counts[ci] as f64);
                centroids[ci] = [
                    (sums[ci][0] * inv) as f32,
                    (sums[ci][1] * inv) as f32,
                    (sums[ci][2] * inv) as f32,
                ];
            }
        }
    }

    let mut counts = vec![0usize; k_eff];
    for &ci in &assignments {
        counts[ci] += 1;
    }

    let mut swatches: Vec<PaletteSwatch> = centroids
        .into_iter()
        .zip(counts)
        .filter(|(_, c)| *c > 0)
        .map(|(lab, count)| {
            let rgb_f = lab_to_srgb(lab[0], lab[1], lab[2]);
            let rgb_u8 = [
                (rgb_f[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (rgb_f[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (rgb_f[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ];
            PaletteSwatch {
                hex: rgb_to_hex(rgb_f[0], rgb_f[1], rgb_f[2]),
                rgb: rgb_u8,
                lab,
                weight: (count as f32) / (n as f32),
            }
        })
        .collect();

    swatches.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    swatches
}

#[inline]
fn lab_dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_analyzer_detects_warm_cast_and_palette() {
        // 32x32 synthetic warm amber image
        let mut data = Vec::with_capacity(32 * 32 * 3);
        for i in 0..(32 * 32) {
            if i < 512 {
                // Warm amber midtone
                data.extend_from_slice(&[0.72, 0.56, 0.36]);
            } else {
                // Warm skin-like highlight
                data.extend_from_slice(&[0.85, 0.67, 0.54]);
            }
        }
        let img = RgbF32Image::new(32, 32, data);
        let diag = analyze_image(&img);

        assert!(diag.neutral_cast_b > 8.0, "expected positive warm b* cast, got {}", diag.neutral_cast_b);
        assert!(!diag.dominant_palette.is_empty());
        assert!(diag.skin_pixel_pct > 30.0);
        let hist_sum: u32 = diag.histogram_luma.iter().sum();
        assert_eq!(hist_sum, 32 * 32);
    }

    #[test]
    fn test_analyzer_brightness_and_laplacian_sharpness_scoring() {
        let w = 48u32;
        let h = 48u32;

        // 1. Soft / blurry low-brightness gradient image
        let mut soft_data = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let v = 0.12 + 0.10 * ((x + y) as f32 / ((w + h) as f32));
                soft_data.extend_from_slice(&[v, v, v]);
            }
        }
        let soft_diag = analyze_image(&RgbF32Image::new(w, h, soft_data));

        // 2. Crisp high-acutance high-brightness grid image
        let mut crisp_data = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let cell = ((x / 4) + (y / 4)) % 2 == 0;
                let v = if cell { 0.82 } else { 0.38 };
                crisp_data.extend_from_slice(&[v, v, v]);
            }
        }
        let crisp_diag = analyze_image(&RgbF32Image::new(w, h, crisp_data));

        assert!(
            crisp_diag.brightness_score > soft_diag.brightness_score + 30.0,
            "expected crisp bright frame ({}) > dark soft frame ({})",
            crisp_diag.brightness_score,
            soft_diag.brightness_score
        );
        assert!(
            crisp_diag.sharpness_score > soft_diag.sharpness_score + 40.0,
            "expected crisp frame sharpness ({}) >> blurry gradient sharpness ({})",
            crisp_diag.sharpness_score,
            soft_diag.sharpness_score
        );
    }
}

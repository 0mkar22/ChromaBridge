use super::lut::Lut3D;
use super::{skin_tone_weight, srgb_to_lab};

#[derive(Clone, Debug)]
pub struct ParsedCubeLut {
    pub title: Option<String>,
    pub original_size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    /// Normalized `[0.0, 1.0]` domain 3D LUT ready for trilinear sampling or resampling.
    pub lut: Lut3D,
}

fn parse_rgb_triplet(tokens: &[&str], line_no: usize) -> Result<[f32; 3], String> {
    if tokens.len() < 3 {
        return Err(format!(
            "Invalid .cube file at line {line_no}: expected 3 numeric values, found {}.",
            tokens.len()
        ));
    }
    let r = tokens[0]
        .parse::<f32>()
        .map_err(|_| format!("Invalid float '{}' at line {line_no}.", tokens[0]))?;
    let g = tokens[1]
        .parse::<f32>()
        .map_err(|_| format!("Invalid float '{}' at line {line_no}.", tokens[1]))?;
    let b = tokens[2]
        .parse::<f32>()
        .map_err(|_| format!("Invalid float '{}' at line {line_no}.", tokens[2]))?;
    if !r.is_finite() || !g.is_finite() || !b.is_finite() {
        return Err(format!(
            "Non-finite LUT value at line {line_no} in .cube file."
        ));
    }
    Ok([r, g, b])
}

/// Parses a standard Adobe / Iridas `.cube` 3D LUT string (`17x17x17`, `33x33x33`, `65x65x65`,
/// or any `2..=129` `LUT_3D_SIZE`), honoring `DOMAIN_MIN` / `DOMAIN_MAX` / `LUT_3D_INPUT_RANGE`.
pub fn parse_cube_lut_str(content: &str) -> Result<ParsedCubeLut, String> {
    let mut title: Option<String> = None;
    let mut lut_size: Option<usize> = None;
    let mut domain_min = [0.0f32, 0.0, 0.0];
    let mut domain_max = [1.0f32, 1.0, 1.0];
    let mut raw_vertices: Vec<[f32; 3]> = Vec::new();

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        // Strip trailing comments `# ...` (preserving quotes inside TITLE if present)
        let trimmed_full = raw_line.trim().trim_start_matches('\u{feff}');
        if trimmed_full.is_empty() || trimmed_full.starts_with('#') {
            continue;
        }

        let upper_head = trimmed_full
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();

        match upper_head.as_str() {
            "TITLE" => {
                let rest = trimmed_full["TITLE".len()..].trim();
                let unquoted = rest.trim_matches('"').trim_matches('\'').trim();
                if !unquoted.is_empty() {
                    title = Some(unquoted.to_string());
                }
                continue;
            }
            "LUT_1D_SIZE" | "LUT_1D_INPUT_RANGE" => {
                return Err(
                    "1D .cube LUTs are not supported. Please import a 3D .cube LUT (e.g. 17x17x17, 33x33x33, or 65x65x65)."
                        .to_string(),
                );
            }
            "LUT_3D_SIZE" => {
                let without_comment = trimmed_full.split('#').next().unwrap_or(trimmed_full);
                let parts: Vec<&str> = without_comment.split_whitespace().collect();
                if parts.len() < 2 {
                    return Err(format!("Missing size value after LUT_3D_SIZE on line {line_no}."));
                }
                let n = parts[1].parse::<usize>().map_err(|_| {
                    format!("Invalid LUT_3D_SIZE '{}' on line {line_no}.", parts[1])
                })?;
                if !(2..=129).contains(&n) {
                    return Err(format!(
                        "Unsupported LUT_3D_SIZE {n} on line {line_no} (must be between 2 and 129)."
                    ));
                }
                lut_size = Some(n);
                raw_vertices.reserve(n * n * n);
                continue;
            }
            "DOMAIN_MIN" => {
                let without_comment = trimmed_full.split('#').next().unwrap_or(trimmed_full);
                let parts: Vec<&str> = without_comment.split_whitespace().collect();
                domain_min = parse_rgb_triplet(&parts[1..], line_no)?;
                continue;
            }
            "DOMAIN_MAX" => {
                let without_comment = trimmed_full.split('#').next().unwrap_or(trimmed_full);
                let parts: Vec<&str> = without_comment.split_whitespace().collect();
                domain_max = parse_rgb_triplet(&parts[1..], line_no)?;
                continue;
            }
            "LUT_3D_INPUT_RANGE" => {
                let without_comment = trimmed_full.split('#').next().unwrap_or(trimmed_full);
                let parts: Vec<&str> = without_comment.split_whitespace().collect();
                if parts.len() < 3 {
                    return Err(format!(
                        "Invalid LUT_3D_INPUT_RANGE on line {line_no}: expected min and max."
                    ));
                }
                let lo = parts[1]
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid range min on line {line_no}."))?;
                let hi = parts[2]
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid range max on line {line_no}."))?;
                domain_min = [lo, lo, lo];
                domain_max = [hi, hi, hi];
                continue;
            }
            _ => {}
        }

        let without_comment = trimmed_full.split('#').next().unwrap_or(trimmed_full).trim();
        if without_comment.is_empty() {
            continue;
        }
        let parts: Vec<&str> = without_comment.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(format!(
                "Malformed .cube line {line_no}: expected keyword or 3 RGB floats, found '{}'.",
                without_comment
            ));
        }
        raw_vertices.push(parse_rgb_triplet(&parts, line_no)?);
    }

    let size = lut_size.ok_or_else(|| "Missing LUT_3D_SIZE header in .cube file.".to_string())?;
    for ch in 0..3 {
        if !(domain_max[ch] > domain_min[ch] + 1e-6) {
            return Err(format!(
                "Invalid .cube DOMAIN_MIN ({:?}) / DOMAIN_MAX ({:?}): max must exceed min.",
                domain_min, domain_max
            ));
        }
    }

    let expected = size * size * size;
    if raw_vertices.len() != expected {
        return Err(format!(
            "Incomplete or corrupt .cube table: LUT_3D_SIZE {size} requires {expected} RGB rows, found {}.",
            raw_vertices.len()
        ));
    }

    let raw_lut = Lut3D {
        size,
        data: raw_vertices,
    };

    // Normalize non-unit DOMAIN_MIN..DOMAIN_MAX into standard [0, 1] sRGB input coordinates
    let is_unit_domain = (domain_min[0]).abs() < 1e-5
        && (domain_min[1]).abs() < 1e-5
        && (domain_min[2]).abs() < 1e-5
        && (domain_max[0] - 1.0).abs() < 1e-5
        && (domain_max[1] - 1.0).abs() < 1e-5
        && (domain_max[2] - 1.0).abs() < 1e-5;

    let normalized_lut = if is_unit_domain {
        let clamped_data = raw_lut
            .data
            .into_iter()
            .map(|v| [v[0].clamp(0.0, 1.0), v[1].clamp(0.0, 1.0), v[2].clamp(0.0, 1.0)])
            .collect();
        Lut3D {
            size,
            data: clamped_data,
        }
    } else {
        // Resample onto standard [0, 1] grid mapping c in [0..1] -> (c - domain_min) / (domain_max - domain_min)
        let denom = (size - 1) as f32;
        let mut norm_data = Vec::with_capacity(expected);
        for b in 0..size {
            let bf = (b as f32) / denom;
            let t_b = ((bf - domain_min[2]) / (domain_max[2] - domain_min[2])).clamp(0.0, 1.0);
            for g in 0..size {
                let gf = (g as f32) / denom;
                let t_g = ((gf - domain_min[1]) / (domain_max[1] - domain_min[1])).clamp(0.0, 1.0);
                for r in 0..size {
                    let rf = (r as f32) / denom;
                    let t_r =
                        ((rf - domain_min[0]) / (domain_max[0] - domain_min[0])).clamp(0.0, 1.0);
                    let sampled = raw_lut.sample_trilinear([t_r, t_g, t_b]);
                    norm_data.push([
                        sampled[0].clamp(0.0, 1.0),
                        sampled[1].clamp(0.0, 1.0),
                        sampled[2].clamp(0.0, 1.0),
                    ]);
                }
            }
        }
        Lut3D {
            size,
            data: norm_data,
        }
    };

    Ok(ParsedCubeLut {
        title,
        original_size: size,
        domain_min,
        domain_max,
        lut: normalized_lut,
    })
}

/// Resamples any `Lut3D` (`17^3`, `33^3`, `65^3`, etc.) to `target_size` (`17` for preview, `33` for export)
/// with optional `skin_protection_pct` (`0..=100`) preserving natural skin tones on strong creative LUTs.
pub fn resample_lut_with_skin_protection(
    src: &Lut3D,
    target_size: usize,
    skin_protection_pct: f32,
) -> Lut3D {
    assert!(target_size >= 2);
    let skin_prot = (skin_protection_pct / 100.0).clamp(0.0, 1.0);
    if src.size == target_size && skin_prot < 1e-4 {
        return src.clone();
    }

    let denom = (target_size - 1) as f32;
    let mut out = Vec::with_capacity(target_size * target_size * target_size);
    for b in 0..target_size {
        let bf = (b as f32) / denom;
        for g in 0..target_size {
            let gf = (g as f32) / denom;
            for r in 0..target_size {
                let rf = (r as f32) / denom;
                let mut rgb = src.sample_trilinear([rf, gf, bf]);
                if skin_prot > 1e-4 {
                    let lab = srgb_to_lab(rf, gf, bf);
                    let w = (skin_tone_weight(lab[0], lab[1], lab[2]) * skin_prot * 0.85)
                        .clamp(0.0, 0.88);
                    rgb[0] = (rgb[0] * (1.0 - w) + rf * w).clamp(0.0, 1.0);
                    rgb[1] = (rgb[1] * (1.0 - w) + gf * w).clamp(0.0, 1.0);
                    rgb[2] = (rgb[2] * (1.0 - w) + bf * w).clamp(0.0, 1.0);
                }
                out.push(rgb);
            }
        }
    }
    Lut3D {
        size: target_size,
        data: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cube_sizes_17_33_65_and_resample() {
        for &sz in &[17usize, 33, 65] {
            let ident = Lut3D::identity(sz);
            let cube_text = ident.to_cube_string(&format!("Test_{sz}"));
            let parsed = parse_cube_lut_str(&cube_text).expect("valid .cube should parse");
            assert_eq!(parsed.original_size, sz);
            assert_eq!(parsed.title.as_deref(), Some(format!("Test_{sz}").as_str()));

            let resampled_33 = resample_lut_with_skin_protection(&parsed.lut, 33, 0.0);
            assert_eq!(resampled_33.size, 33);
            let probe = [0.27_f32, 0.54, 0.81];
            let out = resampled_33.sample_trilinear(probe);
            for c in 0..3 {
                assert!(
                    (out[c] - probe[c]).abs() < 1e-4,
                    "size {sz} -> 33 identity drift on ch {c}: {} vs {}",
                    out[c],
                    probe[c]
                );
            }
        }
    }

    #[test]
    fn test_parse_cube_respects_custom_domain_min_max() {
        // 2x2x2 LUT with DOMAIN_MIN -0.5 and DOMAIN_MAX 1.5 where output equals table grid index (0 or 1)
        let mut s = String::from(
            "# Comment header\nTITLE \"Custom Domain\"\nDOMAIN_MIN -0.5 -0.5 -0.5\nDOMAIN_MAX 1.5 1.5 1.5\nLUT_3D_SIZE 2\n",
        );
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    s.push_str(&format!("{}.0 {}.0 {}.0\n", r, g, b));
                }
            }
        }
        let parsed = parse_cube_lut_str(&s).expect("parse custom domain .cube");
        // At sRGB input [0.5, 0.5, 0.5], normalized coord t = (0.5 - (-0.5)) / 2.0 = 0.5 -> output [0.5, 0.5, 0.5]
        let mid = parsed.lut.sample_trilinear([0.5, 0.5, 0.5]);
        assert!((mid[0] - 0.5).abs() < 1e-4);
        // At sRGB input [0.0, 0.0, 0.0], normalized coord t = (0.0 - (-0.5)) / 2.0 = 0.25 -> output [0.25, 0.25, 0.25]
        let zero = parsed.lut.sample_trilinear([0.0, 0.0, 0.0]);
        assert!((zero[0] - 0.25).abs() < 1e-4);
    }

    #[test]
    fn test_parse_cube_rejects_malformed_files_cleanly() {
        // 1. Missing LUT_3D_SIZE
        assert!(parse_cube_lut_str("0.0 0.0 0.0\n1.0 1.0 1.0\n").is_err());

        // 2. 1D LUT rejected with clear error
        let err_1d = parse_cube_lut_str("LUT_1D_SIZE 16\n0.0 0.0 0.0\n").unwrap_err();
        assert!(err_1d.contains("1D"));

        // 3. Truncated vertex rows
        assert!(parse_cube_lut_str("LUT_3D_SIZE 17\n0.0 0.0 0.0\n0.5 0.5 0.5\n").is_err());

        // 4. Corrupt non-float token
        assert!(parse_cube_lut_str("LUT_3D_SIZE 2\n0.0 NaN_bad 0.0\n").is_err());

        // 5. Inverted DOMAIN_MIN >= DOMAIN_MAX
        assert!(parse_cube_lut_str(
            "DOMAIN_MIN 1.0 0.0 0.0\nDOMAIN_MAX 0.5 1.0 1.0\nLUT_3D_SIZE 2\n"
        )
        .is_err());
    }
}

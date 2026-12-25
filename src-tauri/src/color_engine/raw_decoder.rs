use super::RgbF32Image;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::{Intermediate, RawDevelop};
use rawler::rawsource::RawSource;
use rawler::Orientation as RawOrientation;
use std::path::Path;

pub const RAW_EXTENSIONS: &[&str] = &["cr2", "cr3", "nef", "arw", "dng"];
pub const STANDARD_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "tif", "tiff"];

pub fn is_raw_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_standard_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| STANDARD_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_supported_image_path(path: &Path) -> bool {
    is_raw_path(path) || is_standard_image_path(path)
}

/// Loads any standard image (`JPEG`, `PNG`, `WebP`, `TIFF`) respecting EXIF orientation into `RgbF32Image`.
pub fn decode_standard_image_f32(path: &Path) -> Result<RgbF32Image, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("Failed to open '{}': {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Failed to sniff format of '{}': {e}", path.display()))?;

    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("Unsupported or corrupt image '{}': {e}", path.display()))?;

    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);

    let mut dyn_img = DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Failed decoding pixels of '{}': {e}", path.display()))?;
    dyn_img.apply_orientation(orientation);

    Ok(RgbF32Image::from_dynamic_image(&dyn_img))
}

/// Fast preview / thumbnail extraction for both RAW and standard files.
/// For RAW files (`CR2`, `CR3`, `NEF`, `ARW`, `DNG`), extracts the embedded JPEG preview first
/// without running full Bayer/X-Trans demosaicing, falling back to development only if no preview exists.
pub fn extract_fast_preview_rgb8(path: &Path, max_edge: u32) -> Result<(RgbImage, u32, u32), String> {
    if is_raw_path(path) {
        extract_raw_embedded_preview(path, max_edge)
    } else {
        let full = decode_standard_image_f32(path)?;
        let orig_w = full.width;
        let orig_h = full.height;
        let resized = full.downsample_max_edge(max_edge);
        Ok((resized.to_rgb8_image(), orig_w, orig_h))
    }
}

fn extract_raw_embedded_preview(path: &Path, max_edge: u32) -> Result<(RgbImage, u32, u32), String> {
    let source = RawSource::new(path)
        .map_err(|e| format!("Failed to open RAW source '{}': {e}", path.display()))?;
    let decoder = rawler::get_decoder(&source)
        .map_err(|e| format!("Unsupported or corrupt RAW container '{}': {e}", path.display()))?;
    let params = RawDecodeParams::default();

    let orientation = decoder
        .raw_metadata(&source, &params)
        .ok()
        .and_then(|md| md.exif.orientation)
        .map(RawOrientation::from_u16)
        .unwrap_or(RawOrientation::Normal);

    // Attempt embedded full/preview JPEG extraction first (typically <15 ms, zero demosaic cost)
    if let Ok(Some(preview_dyn)) = decoder.full_image(&source, &params) {
        let rgb_raw = preview_dyn.to_rgb8();
        let pw = rgb_raw.width();
        let ph = rgb_raw.height();
        let bytes = rgb_raw.into_raw();
        let local_rgb = RgbImage::from_raw(pw, ph, bytes)
            .ok_or_else(|| "Invalid embedded preview buffer dimensions".to_string())?;
        let mut f32_img = RgbF32Image::from_dynamic_image(&DynamicImage::ImageRgb8(local_rgb));
        f32_img = apply_rawler_orientation(f32_img, orientation);
        let orig_w = f32_img.width;
        let orig_h = f32_img.height;
        let down = f32_img.downsample_max_edge(max_edge);
        return Ok((down.to_rgb8_image(), orig_w, orig_h));
    }

    // Fallback: develop RAW if container had no embedded JPEG preview (e.g., certain linear DNGs)
    let developed = develop_raw_f32(path)?;
    let orig_w = developed.width;
    let orig_h = developed.height;
    let down = developed.downsample_max_edge(max_edge);
    Ok((down.to_rgb8_image(), orig_w, orig_h))
}

/// Full-precision pure-Rust RAW development pipeline (`rawler`):
/// Rescale black/white levels -> Demosaic -> Camera "As Shot" WB -> Camera-to-sRGB matrix -> sRGB transfer -> `f32` RGB buffer.
pub fn develop_raw_f32(path: &Path) -> Result<RgbF32Image, String> {
    let source = RawSource::new(path)
        .map_err(|e| format!("Failed to open RAW file '{}': {e}", path.display()))?;
    let decoder = rawler::get_decoder(&source)
        .map_err(|e| format!("Unsupported or corrupt RAW file '{}': {e}", path.display()))?;
    let params = RawDecodeParams::default();

    let orientation = decoder
        .raw_metadata(&source, &params)
        .ok()
        .and_then(|md| md.exif.orientation)
        .map(RawOrientation::from_u16)
        .unwrap_or(RawOrientation::Normal);

    let raw_image = decoder
        .raw_image(&source, &params, false)
        .map_err(|e| format!("Failed decoding RAW sensor data '{}': {e}", path.display()))?;

    let effective_orientation = if orientation != RawOrientation::Normal {
        orientation
    } else {
        raw_image.orientation
    };

    let intermediate = RawDevelop::default()
        .develop_intermediate(&raw_image)
        .map_err(|e| format!("Failed developing RAW image '{}': {e}", path.display()))?;

    let f32_img = match intermediate {
        Intermediate::ThreeColor(pix) => {
            let w = pix.width as u32;
            let h = pix.height as u32;
            let mut data = Vec::with_capacity(pix.data.len() * 3);
            for rgb in &pix.data {
                data.push(rgb[0].clamp(0.0, 1.0));
                data.push(rgb[1].clamp(0.0, 1.0));
                data.push(rgb[2].clamp(0.0, 1.0));
            }
            RgbF32Image::new(w, h, data)
        }
        Intermediate::Monochrome(pix) => {
            let w = pix.width as u32;
            let h = pix.height as u32;
            let mut data = Vec::with_capacity(pix.data.len() * 3);
            for &v in &pix.data {
                let c = v.clamp(0.0, 1.0);
                data.push(c);
                data.push(c);
                data.push(c);
            }
            RgbF32Image::new(w, h, data)
        }
        Intermediate::FourColor(pix) => {
            let w = pix.width as u32;
            let h = pix.height as u32;
            let mut data = Vec::with_capacity(pix.data.len() * 3);
            for c4 in &pix.data {
                data.push(c4[0].clamp(0.0, 1.0));
                data.push(c4[1].clamp(0.0, 1.0));
                data.push(c4[2].clamp(0.0, 1.0));
            }
            RgbF32Image::new(w, h, data)
        }
    };

    Ok(apply_rawler_orientation(f32_img, effective_orientation))
}

/// Decodes either a RAW file (via `develop_raw_f32`) or a standard image (via `decode_standard_image_f32`) into `RgbF32Image`.
pub fn decode_any_image_f32(path: &Path) -> Result<RgbF32Image, String> {
    if is_raw_path(path) {
        develop_raw_f32(path)
    } else {
        decode_standard_image_f32(path)
    }
}

fn apply_rawler_orientation(img: RgbF32Image, orient: RawOrientation) -> RgbF32Image {
    let w = img.width as usize;
    let h = img.height as usize;
    match orient {
        RawOrientation::Normal | RawOrientation::Unknown => img,
        RawOrientation::Rotate180 => {
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let dst = ((h - 1 - y) * w + (w - 1 - x)) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(img.width, img.height, out)
        }
        RawOrientation::Rotate90 => {
            // 90 deg CW: new_w = h, new_h = w
            let new_w = h;
            let new_h = w;
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let nx = h - 1 - y;
                    let ny = x;
                    let dst = (ny * new_w + nx) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(new_w as u32, new_h as u32, out)
        }
        RawOrientation::Rotate270 => {
            // 270 deg CW (90 CCW): new_w = h, new_h = w
            let new_w = h;
            let new_h = w;
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let nx = y;
                    let ny = w - 1 - x;
                    let dst = (ny * new_w + nx) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(new_w as u32, new_h as u32, out)
        }
        RawOrientation::HorizontalFlip => {
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let dst = (y * w + (w - 1 - x)) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(img.width, img.height, out)
        }
        RawOrientation::VerticalFlip => {
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let dst = ((h - 1 - y) * w + x) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(img.width, img.height, out)
        }
        RawOrientation::Transpose => {
            let new_w = h;
            let new_h = w;
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let dst = (x * new_w + y) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(new_w as u32, new_h as u32, out)
        }
        RawOrientation::Transverse => {
            let new_w = h;
            let new_h = w;
            let mut out = vec![0.0f32; img.data.len()];
            for y in 0..h {
                for x in 0..w {
                    let src = (y * w + x) * 3;
                    let nx = h - 1 - y;
                    let ny = w - 1 - x;
                    let dst = (ny * new_w + nx) * 3;
                    out[dst..dst + 3].copy_from_slice(&img.data[src..src + 3]);
                }
            }
            RgbF32Image::new(new_w as u32, new_h as u32, out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_corrupt_raw_returns_clean_error_without_panic() {
        let dir = tempfile::tempdir().unwrap();
        let fake_cr3 = dir.path().join("corrupt_sample.cr3");
        let mut f = std::fs::File::create(&fake_cr3).unwrap();
        f.write_all(b"NOT_A_VALID_CANON_CR3_HEADER_0123456789").unwrap();

        assert!(is_raw_path(&fake_cr3));
        let preview_res = extract_fast_preview_rgb8(&fake_cr3, 256);
        assert!(preview_res.is_err());

        let dev_res = develop_raw_f32(&fake_cr3);
        assert!(dev_res.is_err());
    }
}

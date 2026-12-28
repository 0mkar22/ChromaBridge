use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageEncoder, RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use uuid::Uuid;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Exact filename inside `temp_print_dir()` storing the most recent verified ready-to-print sRGB file.
pub const LAST_PRINT_READY_FILENAME: &str = "cb_last_print_ready.jpg";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
    pub status: String,
    pub is_offline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperSizePreset {
    #[serde(rename = "4x6")]
    Size4x6,
    #[serde(rename = "5x7")]
    Size5x7,
    #[serde(rename = "6x8")]
    Size6x8,
    #[serde(rename = "a4")]
    A4,
    #[serde(rename = "letter")]
    Letter,
    #[serde(rename = "printer_default")]
    PrinterDefault,
}

impl PaperSizePreset {
    /// Returns `(short_edge_hundredths_inch, long_edge_hundredths_inch)` in canonical portrait orientation.
    pub fn dimensions_hundredths_inch(self) -> Option<(u32, u32)> {
        match self {
            PaperSizePreset::Size4x6 => Some((400, 600)),
            PaperSizePreset::Size5x7 => Some((500, 700)),
            PaperSizePreset::Size6x8 => Some((600, 800)),
            PaperSizePreset::A4 => Some((827, 1169)),
            PaperSizePreset::Letter => Some((850, 1100)),
            PaperSizePreset::PrinterDefault => None,
        }
    }

    /// Returns `(short_edge_microns, long_edge_microns)` in canonical portrait orientation for Windows PrintSchema XML matching.
    pub fn dimensions_microns(self) -> Option<(u32, u32)> {
        match self {
            PaperSizePreset::Size4x6 => Some((101_600, 152_400)),
            PaperSizePreset::Size5x7 => Some((127_000, 177_800)),
            PaperSizePreset::Size6x8 => Some((152_400, 203_200)),
            PaperSizePreset::A4 => Some((210_000, 297_000)),
            PaperSizePreset::Letter => Some((215_900, 279_400)),
            PaperSizePreset::PrinterDefault => None,
        }
    }

    /// Returns `(short_edge_inches, long_edge_inches)` in portrait orientation for DPI & sheet preview calculation.
    pub fn dimensions_inches_f32(self) -> (f32, f32) {
        match self {
            PaperSizePreset::Size4x6 => (4.0, 6.0),
            PaperSizePreset::Size5x7 => (5.0, 7.0),
            PaperSizePreset::Size6x8 => (6.0, 8.0),
            PaperSizePreset::A4 => (8.2677, 11.6929),
            PaperSizePreset::Letter => (8.5, 11.0),
            PaperSizePreset::PrinterDefault => (4.0, 6.0),
        }
    }

    pub fn cups_media_name(self) -> Option<&'static str> {
        match self {
            PaperSizePreset::Size4x6 => Some("4x6"),
            PaperSizePreset::Size5x7 => Some("5x7"),
            PaperSizePreset::Size6x8 => Some("6x8"),
            PaperSizePreset::A4 => Some("A4"),
            PaperSizePreset::Letter => Some("Letter"),
            PaperSizePreset::PrinterDefault => None,
        }
    }

    pub fn cups_borderless_media_name(self) -> Option<&'static str> {
        match self {
            PaperSizePreset::Size4x6 => Some("4x6.Borderless"),
            PaperSizePreset::Size5x7 => Some("5x7.Borderless"),
            PaperSizePreset::Size6x8 => Some("6x8.Borderless"),
            PaperSizePreset::A4 => Some("A4.Borderless"),
            PaperSizePreset::Letter => Some("Letter.Borderless"),
            PaperSizePreset::PrinterDefault => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintFitMode {
    FillBorderless,
    Fit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintOrientation {
    Auto,
    Portrait,
    Landscape,
}

/// Target paper/media type passed into Windows `PrintTicket` (`psk:PageMediaType`).
/// `AutoPhoto` preserves any photo paper already selected in the user's driver preferences,
/// and automatically upgrades factory `psk:Plain` to the printer's native Glossy Photo Paper
/// so 6-ink photo printers (like Epson L8050) engage their Light-Cyan/Light-Magenta photo LUT
/// instead of clipping highlights and crushing dark suits with the Plain Paper office LUT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintMediaType {
    #[default]
    AutoPhoto,
    DriverDefault,
    PhotoGlossy,
    PhotoHighGloss,
    PhotoSemiGloss,
    PhotoMatte,
    Plain,
}

impl PrintMediaType {
    pub fn as_script_token(self) -> &'static str {
        match self {
            PrintMediaType::AutoPhoto => "auto_photo",
            PrintMediaType::DriverDefault => "driver_default",
            PrintMediaType::PhotoGlossy => "photo_glossy",
            PrintMediaType::PhotoHighGloss => "photo_high_gloss",
            PrintMediaType::PhotoSemiGloss => "photo_semi_gloss",
            PrintMediaType::PhotoMatte => "photo_matte",
            PrintMediaType::Plain => "plain",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintJobConfig {
    pub printer_name: String,
    pub paper_size: PaperSizePreset,
    pub fit_mode: PrintFitMode,
    pub orientation: PrintOrientation,
    pub copies: u8,
    #[serde(default)]
    pub media_type: PrintMediaType,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintExecutionReport {
    pub printer_name: String,
    pub borderless_requested: bool,
    pub borderless_applied: bool,
    pub effective_media_size: Option<String>,
    pub effective_media_type: Option<String>,
    pub warning: Option<String>,
}

/// Candidate entry for deterministic native paper matching.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePaperCandidate {
    pub index: usize,
    pub name: String,
    pub width_hun: u32,
    pub height_hun: u32,
}

pub fn is_borderless_paper_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("borderless")
        || lower.contains("fullsize")
        || lower.contains("no margins")
        || lower.contains("zero margin")
        || lower.contains("edge to edge")
        || lower.contains("randlos")
        || lower.contains("sans marges")
        || lower.contains("sin bordes")
        || lower.contains("senza bordi")
        || name.contains("フチなし")
}

/// Matches a `PaperSizePreset` against a printer driver's `PaperSizes` list within ±5 hundredths of an inch.
pub fn select_best_native_paper_size(
    candidates: &[NativePaperCandidate],
    preset: PaperSizePreset,
    prefer_borderless: bool,
) -> Option<usize> {
    let (target_short, target_long) = preset.dimensions_hundredths_inch()?;
    let mut best: Option<(i32, usize)> = None;

    for cand in candidates {
        let short = cand.width_hun.min(cand.height_hun);
        let long = cand.width_hun.max(cand.height_hun);
        let d_short = (short as i32 - target_short as i32).abs();
        let d_long = (long as i32 - target_long as i32).abs();
        if d_short > 5 || d_long > 5 {
            continue;
        }

        let is_bl = is_borderless_paper_name(&cand.name);
        let borderless_bonus = if prefer_borderless {
            if is_bl { 1000 } else { 0 }
        } else if !is_bl {
            1000
        } else {
            0
        };
        let dim_score = 100 - (d_short + d_long) * 10;
        let total_score = borderless_bonus + dim_score;

        if best.map(|(best_s, _)| total_score > best_s).unwrap_or(true) {
            best = Some((total_score, cand.index));
        }
    }

    best.map(|(_, idx)| idx)
}

#[inline]
pub fn resolve_print_is_landscape(img_w: u32, img_h: u32, orientation: PrintOrientation) -> bool {
    match orientation {
        PrintOrientation::Auto => img_w > img_h,
        PrintOrientation::Landscape => true,
        PrintOrientation::Portrait => false,
    }
}

/// Computes an aspect-preserving center-crop ("cover" fit) rectangle `(crop_x, crop_y, crop_w, crop_h)`
/// matching the target paper's exact aspect ratio in the resolved portrait/landscape orientation.
pub fn compute_cover_crop_rect(
    img_w: u32,
    img_h: u32,
    paper_size: PaperSizePreset,
    orientation: PrintOrientation,
) -> (u32, u32, u32, u32) {
    if img_w == 0 || img_h == 0 {
        return (0, 0, img_w.max(1), img_h.max(1));
    }
    let Some((short_hun, long_hun)) = paper_size.dimensions_hundredths_inch() else {
        return (0, 0, img_w, img_h);
    };

    let is_landscape = resolve_print_is_landscape(img_w, img_h, orientation);
    let (page_w, page_h) = if is_landscape {
        (long_hun as f64, short_hun as f64)
    } else {
        (short_hun as f64, long_hun as f64)
    };

    let target_aspect = page_w / page_h;
    let cur_aspect = (img_w as f64) / (img_h as f64);

    if (cur_aspect - target_aspect).abs() <= 0.002 {
        return (0, 0, img_w, img_h);
    }

    if cur_aspect > target_aspect {
        let crop_w = ((img_h as f64) * target_aspect)
            .round()
            .clamp(1.0, img_w as f64) as u32;
        let crop_x = (img_w - crop_w) / 2;
        (crop_x, 0, crop_w, img_h)
    } else {
        let crop_h = ((img_w as f64) / target_aspect)
            .round()
            .clamp(1.0, img_h as f64) as u32;
        let crop_y = (img_h - crop_h) / 2;
        (0, crop_y, img_w, crop_h)
    }
}

pub fn crop_rgb8_cover_to_paper(
    rgb: &RgbImage,
    paper_size: PaperSizePreset,
    orientation: PrintOrientation,
) -> RgbImage {
    let (cx, cy, cw, ch) =
        compute_cover_crop_rect(rgb.width(), rgb.height(), paper_size, orientation);
    if cx == 0 && cy == 0 && cw == rgb.width() && ch == rgb.height() {
        return rgb.clone();
    }
    image::imageops::crop_imm(rgb, cx, cy, cw, ch).to_image()
}

/// Straight-alpha composites an `RgbaImage` onto solid pure white `(255, 255, 255)` (`24bpp`, no alpha).
pub fn flatten_rgba8_to_opaque_white_rgb8(rgba: &RgbaImage) -> RgbImage {
    let (w, h) = rgba.dimensions();
    let mut out = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for px in rgba.pixels() {
        let a = px[3] as u32;
        if a == 255 {
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        } else if a == 0 {
            out.extend_from_slice(&[255, 255, 255]);
        } else {
            let inv = 255 - a;
            out.push(((px[0] as u32 * a + 255 * inv + 127) / 255) as u8);
            out.push(((px[1] as u32 * a + 255 * inv + 127) / 255) as u8);
            out.push(((px[2] as u32 * a + 255 * inv + 127) / 255) as u8);
        }
    }
    RgbImage::from_raw(w, h, out).expect("valid 24bpp flattened RgbImage")
}

/// Converts any `DynamicImage` into an opaque white-backed `24bpp` `RgbImage` with zero tonal or gamma shifts.
pub fn flatten_dynamic_to_opaque_white_rgb8(img: &DynamicImage) -> RgbImage {
    match img {
        DynamicImage::ImageRgb8(rgb) => rgb.clone(),
        DynamicImage::ImageRgba8(rgba) => flatten_rgba8_to_opaque_white_rgb8(rgba),
        DynamicImage::ImageRgba16(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageLumaA16(_) => flatten_rgba8_to_opaque_white_rgb8(&img.to_rgba8()),
        _ => img.to_rgb8(),
    }
}

/// Pure-Rust fallback ICC.1:1998-09 (`v2.1.0`) `sRGB IEC61966-2.1` display profile (`mntr` / `RGB ` / `XYZ `).
pub fn build_srgb_v2_icc_profile() -> Vec<u8> {
    #[inline]
    fn push_u16_be(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_be_bytes());
    }
    #[inline]
    fn push_u32_be(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_be_bytes());
    }
    #[inline]
    fn push_i32_be(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_be_bytes());
    }
    #[inline]
    fn pad4(buf: &mut Vec<u8>) {
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
    }
    #[inline]
    fn make_xyz_tag(x: i32, y: i32, z: i32) -> Vec<u8> {
        let mut t = Vec::with_capacity(20);
        t.extend_from_slice(b"XYZ ");
        push_u32_be(&mut t, 0);
        push_i32_be(&mut t, x);
        push_i32_be(&mut t, y);
        push_i32_be(&mut t, z);
        t
    }

    let desc_ascii = b"sRGB IEC61966-2.1\0";
    let mut desc_tag = Vec::with_capacity(90 + desc_ascii.len());
    desc_tag.extend_from_slice(b"desc");
    push_u32_be(&mut desc_tag, 0);
    push_u32_be(&mut desc_tag, desc_ascii.len() as u32);
    desc_tag.extend_from_slice(desc_ascii);
    push_u32_be(&mut desc_tag, 0);
    push_u32_be(&mut desc_tag, 0);
    push_u16_be(&mut desc_tag, 0);
    desc_tag.push(0);
    desc_tag.extend_from_slice(&[0u8; 67]);

    let cprt_ascii = b"Public Domain - IEC 61966-2-1\0";
    let mut cprt_tag = Vec::with_capacity(8 + cprt_ascii.len());
    cprt_tag.extend_from_slice(b"text");
    push_u32_be(&mut cprt_tag, 0);
    cprt_tag.extend_from_slice(cprt_ascii);

    let wtpt_tag = make_xyz_tag(0x0000_F351, 0x0001_0000, 0x0001_16CC);
    let bkpt_tag = make_xyz_tag(0, 0, 0);
    let rxyz_tag = make_xyz_tag(0x0000_6FA2, 0x0000_38F5, 0x0000_0390);
    let gxyz_tag = make_xyz_tag(0x0000_6299, 0x0000_B785, 0x0000_18DA);
    let bxyz_tag = make_xyz_tag(0x0000_24A0, 0x0000_0F84, 0x0000_B6CF);

    let mut curv_tag = Vec::with_capacity(12 + 1024 * 2);
    curv_tag.extend_from_slice(b"curv");
    push_u32_be(&mut curv_tag, 0);
    push_u32_be(&mut curv_tag, 1024);
    for i in 0..1024 {
        let s = (i as f64) / 1023.0;
        let lin = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        let q = (lin.clamp(0.0, 1.0) * 65535.0).round() as u16;
        push_u16_be(&mut curv_tag, q);
    }

    let tag_count: u32 = 10;
    let raw_table_end = 128 + 4 + (tag_count as usize) * 12;
    let data_start = (raw_table_end + 3) & !3;
    let mut data_blob = Vec::with_capacity(2400);

    let mut append_data = |chunk: &[u8]| -> (u32, u32) {
        pad4(&mut data_blob);
        let off = (data_start + data_blob.len()) as u32;
        let len = chunk.len() as u32;
        data_blob.extend_from_slice(chunk);
        pad4(&mut data_blob);
        (off, len)
    };

    let (desc_off, desc_len) = append_data(&desc_tag);
    let (cprt_off, cprt_len) = append_data(&cprt_tag);
    let (wtpt_off, wtpt_len) = append_data(&wtpt_tag);
    let (bkpt_off, bkpt_len) = append_data(&bkpt_tag);
    let (rxyz_off, rxyz_len) = append_data(&rxyz_tag);
    let (gxyz_off, gxyz_len) = append_data(&gxyz_tag);
    let (bxyz_off, bxyz_len) = append_data(&bxyz_tag);
    let (trc_off, trc_len) = append_data(&curv_tag);

    let total_size = (data_start + data_blob.len()) as u32;
    let mut profile = Vec::with_capacity(total_size as usize);

    push_u32_be(&mut profile, total_size);
    profile.extend_from_slice(&[0, 0, 0, 0]);
    push_u32_be(&mut profile, 0x0210_0000);
    profile.extend_from_slice(b"mntr");
    profile.extend_from_slice(b"RGB ");
    profile.extend_from_slice(b"XYZ ");
    push_u16_be(&mut profile, 2026);
    push_u16_be(&mut profile, 1);
    push_u16_be(&mut profile, 1);
    push_u16_be(&mut profile, 0);
    push_u16_be(&mut profile, 0);
    push_u16_be(&mut profile, 0);
    profile.extend_from_slice(b"acsp");
    profile.extend_from_slice(b"MSFT");
    push_u32_be(&mut profile, 0);
    profile.extend_from_slice(b"IEC ");
    profile.extend_from_slice(b"sRGB");
    profile.extend_from_slice(&[0u8; 8]);
    push_u32_be(&mut profile, 0);
    push_i32_be(&mut profile, 0x0000_F6D6);
    push_i32_be(&mut profile, 0x0001_0000);
    push_i32_be(&mut profile, 0x0000_D32D);
    profile.extend_from_slice(b"CHBR");
    profile.extend_from_slice(&[0u8; 44]);
    debug_assert_eq!(profile.len(), 128);

    push_u32_be(&mut profile, tag_count);
    let tags: [(&[u8; 4], u32, u32); 10] = [
        (b"desc", desc_off, desc_len),
        (b"cprt", cprt_off, cprt_len),
        (b"wtpt", wtpt_off, wtpt_len),
        (b"bkpt", bkpt_off, bkpt_len),
        (b"rXYZ", rxyz_off, rxyz_len),
        (b"gXYZ", gxyz_off, gxyz_len),
        (b"bXYZ", bxyz_off, bxyz_len),
        (b"rTRC", trc_off, trc_len),
        (b"gTRC", trc_off, trc_len),
        (b"bTRC", trc_off, trc_len),
    ];
    for (sig, off, len) in tags {
        profile.extend_from_slice(sig);
        push_u32_be(&mut profile, off);
        push_u32_be(&mut profile, len);
    }
    pad4(&mut profile);
    debug_assert_eq!(profile.len(), data_start);
    profile.extend_from_slice(&data_blob);
    debug_assert_eq!(profile.len(), total_size as usize);
    profile
}

/// Returns the OS-native reference `sRGB IEC61966-2.1` ICC profile bytes (Windows `sRGB Color Space Profile.icm`
/// or macOS `sRGB Profile.icc`) for exact 0-LSB WIC/ColorSync matching, falling back to `build_srgb_v2_icc_profile()`.
pub fn srgb_v2_icc_profile() -> &'static [u8] {
    static PROFILE: OnceLock<Vec<u8>> = OnceLock::new();
    PROFILE
        .get_or_init(|| {
            #[cfg(target_os = "windows")]
            {
                let sys_root =
                    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
                let icm_path = PathBuf::from(sys_root)
                    .join("System32")
                    .join("spool")
                    .join("drivers")
                    .join("color")
                    .join("sRGB Color Space Profile.icm");
                if let Ok(bytes) = std::fs::read(&icm_path) {
                    if bytes.len() >= 400 && &bytes[36..40] == b"acsp" {
                        return bytes;
                    }
                }
            }
            #[cfg(target_os = "macos")]
            {
                let icc_path = Path::new("/System/Library/ColorSync/Profiles/sRGB Profile.icc");
                if let Ok(bytes) = std::fs::read(icc_path) {
                    if bytes.len() >= 400 && &bytes[36..40] == b"acsp" {
                        return bytes;
                    }
                }
            }
            build_srgb_v2_icc_profile()
        })
        .as_slice()
}

/// Encodes a `24bpp` `RgbImage` to disk as a JPEG with an embedded `sRGB IEC61966-2.1` `APP2 ICC_PROFILE` chunk.
pub fn save_rgb8_jpeg_with_srgb_icc(
    rgb: &RgbImage,
    dst_path: &Path,
    quality: u8,
) -> Result<(), String> {
    if let Some(parent) = dst_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating directory '{}': {e}", parent.display()))?;
    }
    let file = File::create(dst_path)
        .map_err(|e| format!("Failed creating '{}': {e}", dst_path.display()))?;
    let writer = BufWriter::new(file);
    let mut enc = JpegEncoder::new_with_quality(writer, quality.clamp(70, 100));
    let _ = enc.set_icc_profile(srgb_v2_icc_profile().to_vec());
    enc.encode_image(rgb)
        .map_err(|e| format!("Failed encoding sRGB JPEG '{}': {e}", dst_path.display()))
}

/// Loads an already-rendered image, flattens any alpha over pure white `(255, 255, 255)`,
/// center-crops to exact paper aspect ratio when `FillBorderless` is selected (zero hidden color/gamma transforms),
/// and saves a Q98 `sRGB IEC61966-2.1` JPEG ready for the OS printer.
pub fn prepare_clean_print_ready_file(
    source_image_path: &Path,
    job: &PrintJobConfig,
    dest_spool_path: &Path,
) -> Result<PathBuf, String> {
    let dyn_img = image::open(source_image_path).map_err(|e| {
        format!(
            "Failed decoding image '{}' for print spooling: {e}",
            source_image_path.display()
        )
    })?;
    let flat_rgb8 = flatten_dynamic_to_opaque_white_rgb8(&dyn_img);
    let final_rgb8 = if job.fit_mode == PrintFitMode::FillBorderless {
        crop_rgb8_cover_to_paper(&flat_rgb8, job.paper_size, job.orientation)
    } else {
        flat_rgb8
    };

    save_rgb8_jpeg_with_srgb_icc(&final_rgb8, dest_spool_path, 98)?;
    Ok(dest_spool_path.to_path_buf())
}

pub fn list_system_printers() -> Result<Vec<PrinterInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        list_printers_windows()
    }
    #[cfg(target_os = "macos")]
    {
        list_printers_macos()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Ok(Vec::new())
    }
}

/// Opens the selected printer's native OS Printing Preferences dialog (`rundll32 printui.dll,PrintUIEntry /e /n ...`).
pub fn open_printer_driver_properties_dialog(printer_name: &str) -> Result<(), String> {
    let trimmed = printer_name.trim();
    if trimmed.is_empty() {
        return Err("Select a printer first before opening driver properties.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32.exe")
            .args(["printui.dll,PrintUIEntry", "/e", "/n", trimmed])
            .spawn()
            .map_err(|e| format!("Failed launching Windows Printing Preferences: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("x-apple.systempreferences:com.apple.Print-Scan-Settings.extension")
            .spawn()
            .map_err(|e| format!("Failed opening macOS Printers & Scanners settings: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Err("Printer driver properties dialog is supported on Windows and macOS.".to_string())
    }
}

/// Sends an already-verified, white-flattened, sRGB-ICC-tagged ready-to-print file directly to the OS printer
/// with zero hidden color or tone modifications, returning structured `PrintExecutionReport`.
pub fn print_ready_spool_file(
    ready_spool_path: &Path,
    job: &PrintJobConfig,
) -> Result<PrintExecutionReport, String> {
    if !ready_spool_path.exists() {
        return Err(format!(
            "Ready-to-print file '{}' does not exist.",
            ready_spool_path.display()
        ));
    }
    if job.printer_name.trim().is_empty() {
        return Err("Select a target printer before printing.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        print_image_windows(ready_spool_path, job)
    }
    #[cfg(target_os = "macos")]
    {
        print_image_macos(ready_spool_path, job)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = job;
        Err("Direct printing is supported on Windows and macOS.".to_string())
    }
}

/// Convenience entry point for Auto-Print (Live Capture / USB Tether) from a newly saved file.
pub fn print_image_file(image_path: &Path, job: &PrintJobConfig) -> Result<PrintExecutionReport, String> {
    if !image_path.exists() {
        return Err(format!(
            "Print image file '{}' does not exist.",
            image_path.display()
        ));
    }
    if job.printer_name.trim().is_empty() {
        return Err("Select a target printer before printing.".to_string());
    }

    let spool_dir = crate::state::temp_print_dir()?;
    let spool_path = spool_dir.join(LAST_PRINT_READY_FILENAME);
    prepare_clean_print_ready_file(image_path, job, &spool_path)?;
    print_ready_spool_file(&spool_path, job)
}

/// Generates the silent Windows STA PowerShell script using `System.Printing.PrintTicket` +
/// WPF WIC-color-managed `BitmapFrame` + `DrawingVisual` + `XpsDocumentWriter`.
pub fn build_windows_wpf_print_script(spool_image_path: &Path, job: &PrintJobConfig) -> String {
    let copies = job.copies.clamp(1, 10);
    let escaped_printer = job.printer_name.replace('\'', "''");
    let escaped_img = spool_image_path.to_string_lossy().replace('\'', "''");

    let (target_short_um, target_long_um, has_target_size) = match job.paper_size.dimensions_microns()
    {
        Some((w, h)) => (w, h, true),
        None => (0, 0, false),
    };

    let orient_str = match job.orientation {
        PrintOrientation::Auto => "auto",
        PrintOrientation::Portrait => "portrait",
        PrintOrientation::Landscape => "landscape",
    };

    let fit_str = match job.fit_mode {
        PrintFitMode::FillBorderless => "fill",
        PrintFitMode::Fit => "fit",
    };

    let want_borderless_str = if job.fit_mode == PrintFitMode::FillBorderless {
        "true"
    } else {
        "false"
    };
    let has_size_str = if has_target_size { "true" } else { "false" };
    let media_mode_str = job.media_type.as_script_token();

    format!(
        r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName ReachFramework, System.Printing, PresentationCore, PresentationFramework, WindowsBase

$printerName    = '{escaped_printer}'
$imagePath      = '{escaped_img}'
$copies         = {copies}
$hasSize        = ${has_size_str}
$targetShortUm  = {target_short_um}
$targetLongUm   = {target_long_um}
$orientMode     = '{orient_str}'
$fitMode        = '{fit_str}'
$wantBorderless = ${want_borderless_str}
$mediaMode      = '{media_mode_str}'

$server = New-Object System.Printing.LocalPrintServer
$queue = $null
$enumTypes = @([System.Printing.EnumeratedPrintQueueTypes]::Local, [System.Printing.EnumeratedPrintQueueTypes]::Connections)
foreach ($q in $server.GetPrintQueues($enumTypes)) {{
    if ($q.FullName -ieq $printerName -or $q.Name -ieq $printerName) {{
        $queue = $q
        break
    }}
}}
if ($null -eq $queue) {{
    throw "Printer '$printerName' is not available or offline."
}}

# Load print-ready JPEG/PNG via WIC with BitmapCreateOptions::None so embedded sRGB ICC ColorContext is preserved!
$uri = New-Object System.Uri($imagePath)
$bmp = [System.Windows.Media.Imaging.BitmapFrame]::Create(
    $uri,
    [System.Windows.Media.Imaging.BitmapCreateOptions]::None,
    [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad
)

$isLandscape = if ($orientMode -eq 'landscape') {{
    $true
}} elseif ($orientMode -eq 'portrait') {{
    $false
}} else {{
    ($bmp.PixelWidth -gt $bmp.PixelHeight)
}}

# Clone UserPrintTicket so user's saved Printing Preferences (paper profile, tray, ICM) are preserved
$baseTicket = $queue.UserPrintTicket
if ($null -eq $baseTicket) {{
    $baseTicket = $queue.DefaultPrintTicket
}}

$capsXml = [xml]([System.IO.StreamReader]::new($queue.GetPrintCapabilitiesAsXml()).ReadToEnd())
$capsNs = New-Object System.Xml.XmlNamespaceManager($capsXml.NameTable)
$capsNs.AddNamespace('psf', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework')
$capsNs.AddNamespace('psk', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemakeywords')

$ticketXml = [xml]([System.IO.StreamReader]::new($baseTicket.GetXmlStream()).ReadToEnd())
$ticketNs = New-Object System.Xml.XmlNamespaceManager($ticketXml.NameTable)
$ticketNs.AddNamespace('psf', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework')
$ticketNs.AddNamespace('psk', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemakeywords')

function Set-TicketFeatureOption([string]$featureName, [System.Xml.XmlElement]$sourceOption) {{
    if ($null -eq $sourceOption) {{ return }}
    $feat = $ticketXml.SelectSingleNode("//psf:Feature[@name='$featureName']", $ticketNs)
    if ($null -eq $feat) {{
        $feat = $ticketXml.CreateElement('psf', 'Feature', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework')
        $feat.SetAttribute('name', $featureName)
        [void]$ticketXml.DocumentElement.AppendChild($feat)
    }}
    $oldOpts = @($feat.SelectNodes('psf:Option', $ticketNs))
    foreach ($old in $oldOpts) {{
        [void]$feat.RemoveChild($old)
    }}
    $imported = $ticketXml.ImportNode($sourceOption, $true)
    # Strip any attributes other than 'name' (PrintTicket Option only allows 'name')
    foreach ($attr in @($imported.Attributes)) {{
        if ($attr.Name -ne 'name') {{
            [void]$imported.RemoveAttribute($attr.Name)
        }}
    }}
    [void]$feat.AppendChild($imported)
}}

function Find-CapOptionByPatterns([string]$featureName, [string[]]$patterns) {{
    $opts = $capsXml.SelectNodes("//psf:Feature[@name='$featureName']/psf:Option", $capsNs)
    if ($null -eq $opts) {{ return $null }}
    foreach ($pat in $patterns) {{
        foreach ($opt in $opts) {{
            $n = $opt.GetAttribute('name')
            if (-not [string]::IsNullOrEmpty($n) -and ($n -match $pat)) {{
                return $opt
            }}
        }}
    }}
    return $null
}}

# 1. Match native PageMediaSize in XML (supports both standard `psk:*` and vendor `ns0000:Fullsize4x6` options!)
if ($hasSize) {{
    $sizeOpts = $capsXml.SelectNodes("//psf:Feature[@name='psk:PageMediaSize']/psf:Option", $capsNs)
    $bestSizeOpt = $null
    $bestSizeScore = -999999
    if ($null -ne $sizeOpts) {{
        foreach ($opt in $sizeOpts) {{
            $optName = $opt.GetAttribute('name')
            if ($optName -eq 'psk:CustomMediaSize') {{ continue }}
            $wVal = $opt.SelectSingleNode("psf:ScoredProperty[@name='psk:MediaSizeWidth']/psf:Value", $capsNs)
            $hVal = $opt.SelectSingleNode("psf:ScoredProperty[@name='psk:MediaSizeHeight']/psf:Value", $capsNs)
            if ($null -eq $wVal -or $null -eq $hVal) {{ continue }}
            $mw = 0
            $mh = 0
            if (-not [int]::TryParse($wVal.InnerText, [ref]$mw) -or -not [int]::TryParse($hVal.InnerText, [ref]$mh)) {{ continue }}
            $s = [Math]::Min($mw, $mh)
            $l = [Math]::Max($mw, $mh)
            $ds = [Math]::Abs($s - $targetShortUm)
            $dl = [Math]::Abs($l - $targetLongUm)
            if ($ds -le 1800 -and $dl -le 1800) {{
                $blBonus = if ($wantBorderless -and ($optName -match '(?i)borderless|fullsize')) {{ 2500 }} else {{ 0 }}
                $score = $blBonus + (3600 - ($ds + $dl))
                if ($score -gt $bestSizeScore) {{
                    $bestSizeScore = $score
                    $bestSizeOpt = $opt
                }}
            }}
        }}
    }}
    if ($null -ne $bestSizeOpt) {{
        Set-TicketFeatureOption 'psk:PageMediaSize' $bestSizeOpt
    }}
}}

# 2. Set hardware PageBorderless in XML
if ($wantBorderless) {{
    $blOpt = Find-CapOptionByPatterns 'psk:PageBorderless' @(':Borderless$')
    if ($null -ne $blOpt) {{
        Set-TicketFeatureOption 'psk:PageBorderless' $blOpt
    }}
}} else {{
    $noneOpt = Find-CapOptionByPatterns 'psk:PageBorderless' @(':None$')
    if ($null -ne $noneOpt) {{
        Set-TicketFeatureOption 'psk:PageBorderless' $noneOpt
    }}
}}

# 3. Resolve PageMediaType & PageOutputQuality (prevents Plain Paper office LUT from blowing out shirts & crushing suits)
$curMediaNode = $ticketXml.SelectSingleNode("//psf:Feature[@name='psk:PageMediaType']/psf:Option", $ticketNs)
$curMediaName = if ($null -ne $curMediaNode) {{ $curMediaNode.GetAttribute('name') }} else {{ '' }}

$targetMediaOpt = $null
switch ($mediaMode) {{
    'auto_photo' {{
        if ([string]::IsNullOrEmpty($curMediaName) -or ($curMediaName -match '(?i):Plain$|:Letterhead$|:Bond$|Envelope')) {{
            $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i)EpsonPhotoPaperGlossy', '(?i):PhotographicGlossy$', '(?i)PhotoPaperGlossy', '(?i):PhotographicHighGloss$', '(?i):PhotographicSemiGloss$', '(?i)Photographic')
        }}
    }}
    'photo_glossy' {{
        $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i)EpsonPhotoPaperGlossy', '(?i):PhotographicGlossy$', '(?i)Glossy')
    }}
    'photo_high_gloss' {{
        $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i):PhotographicHighGloss$', '(?i)UltraGloss', '(?i)HighGloss', '(?i)Glossy')
    }}
    'photo_semi_gloss' {{
        $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i):PhotographicSemiGloss$', '(?i)SemiGloss', '(?i)Luster', '(?i)Satin')
    }}
    'photo_matte' {{
        $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i):PhotographicMatte$', '(?i):HighResolution$', '(?i)Matte')
    }}
    'plain' {{
        $targetMediaOpt = Find-CapOptionByPatterns 'psk:PageMediaType' @('(?i):Plain$')
    }}
}}
if ($null -ne $targetMediaOpt) {{
    Set-TicketFeatureOption 'psk:PageMediaType' $targetMediaOpt
}}

if ($mediaMode -ne 'driver_default' -and $mediaMode -ne 'plain') {{
    $curQualNode = $ticketXml.SelectSingleNode("//psf:Feature[@name='psk:PageOutputQuality']/psf:Option", $ticketNs)
    $curQualName = if ($null -ne $curQualNode) {{ $curQualNode.GetAttribute('name') }} else {{ '' }}
    if ([string]::IsNullOrEmpty($curQualName) -or ($curQualName -match '(?i):Standard$|:Draft$|:Fast')) {{
        $hqOpt = Find-CapOptionByPatterns 'psk:PageOutputQuality' @('(?i)HighQuality$', '(?i):High$', '(?i):Photo$')
        if ($null -ne $hqOpt) {{
            Set-TicketFeatureOption 'psk:PageOutputQuality' $hqOpt
        }}
    }}
    $photoIntentOpt = Find-CapOptionByPatterns 'psk:PageICMRenderingIntent' @('(?i):Photographs$')
    if ($null -ne $photoIntentOpt) {{
        Set-TicketFeatureOption 'psk:PageICMRenderingIntent' $photoIntentOpt
    }}
}}

# 4. Build PrintTicket, apply typed Color / Orientation / Copies / Borderless, and MergeAndValidate against UserPrintTicket
$memStream = New-Object System.IO.MemoryStream
$ticketXml.Save($memStream)
$memStream.Position = 0
$deltaTicket = New-Object System.Printing.PrintTicket($memStream)
$deltaTicket.CopyCount = [int]$copies
$deltaTicket.OutputColor = [System.Printing.OutputColor]::Color
$deltaTicket.PageOrientation = if ($isLandscape) {{
    [System.Printing.PageOrientation]::Landscape
}} else {{
    [System.Printing.PageOrientation]::Portrait
}}
if ($wantBorderless) {{
    $deltaTicket.PageBorderless = [System.Printing.PageBorderless]::Borderless
}}

$valResult = $queue.MergeAndValidatePrintTicket($baseTicket, $deltaTicket)
$validatedTicket = $valResult.ValidatedPrintTicket

$valXml = [xml]([System.IO.StreamReader]::new($validatedTicket.GetXmlStream()).ReadToEnd())
$valNs = New-Object System.Xml.XmlNamespaceManager($valXml.NameTable)
$valNs.AddNamespace('psf', 'http://schemas.microsoft.com/windows/2003/08/printing/printschemaframework')

$valBlNode = $valXml.SelectSingleNode("//psf:Feature[@name='psk:PageBorderless']/psf:Option", $valNs)
$valBlName = if ($null -ne $valBlNode) {{ $valBlNode.GetAttribute('name') }} else {{ '' }}
$borderlessApplied = ($validatedTicket.PageBorderless -eq [System.Printing.PageBorderless]::Borderless) -or ($valBlName -match '(?i):Borderless$')

$valSizeNode = $valXml.SelectSingleNode("//psf:Feature[@name='psk:PageMediaSize']/psf:Option", $valNs)
$effSizeName = if ($null -ne $valSizeNode) {{ $valSizeNode.GetAttribute('name') }} else {{ [string]$validatedTicket.PageMediaSize.PageMediaSizeName }}

$valMediaNode = $valXml.SelectSingleNode("//psf:Feature[@name='psk:PageMediaType']/psf:Option", $valNs)
$effMediaName = if ($null -ne $valMediaNode) {{ $valMediaNode.GetAttribute('name') }} else {{ [string]$validatedTicket.PageMediaType }}

# 5. Query final PrintCapabilities and render full-bleed / fit DrawingVisual via XpsDocumentWriter
$finalCaps = $queue.GetPrintCapabilities($validatedTicket)
$rawW = if ($null -ne $finalCaps.OrientedPageMediaWidth -and $finalCaps.OrientedPageMediaWidth -gt 1.0) {{
    [double]$finalCaps.OrientedPageMediaWidth
}} elseif ($null -ne $validatedTicket.PageMediaSize.Width -and $validatedTicket.PageMediaSize.Width -gt 1.0) {{
    [double]$validatedTicket.PageMediaSize.Width
}} else {{
    384.0
}}
$rawH = if ($null -ne $finalCaps.OrientedPageMediaHeight -and $finalCaps.OrientedPageMediaHeight -gt 1.0) {{
    [double]$finalCaps.OrientedPageMediaHeight
}} elseif ($null -ne $validatedTicket.PageMediaSize.Height -and $validatedTicket.PageMediaSize.Height -gt 1.0) {{
    [double]$validatedTicket.PageMediaSize.Height
}} else {{
    576.0
}}

if ($isLandscape -and ($rawW -lt $rawH)) {{
    $pageW = $rawH
    $pageH = $rawW
}} elseif ((-not $isLandscape) -and ($rawW -gt $rawH)) {{
    $pageW = $rawH
    $pageH = $rawW
}} else {{
    $pageW = $rawW
    $pageH = $rawH
}}

$origX = 0.0
$origY = 0.0
$extW = $pageW
$extH = $pageH
if ($null -ne $finalCaps.PageImageableArea) {{
    $iaOrigX = [double]$finalCaps.PageImageableArea.OriginWidth
    $iaOrigY = [double]$finalCaps.PageImageableArea.OriginHeight
    $iaExtW  = [double]$finalCaps.PageImageableArea.ExtentWidth
    $iaExtH  = [double]$finalCaps.PageImageableArea.ExtentHeight
    if ($isLandscape -and ($iaExtW -lt $iaExtH) -and ($pageW -gt $pageH)) {{
        $origX = $iaOrigY
        $origY = $iaOrigX
        $extW  = $iaExtH
        $extH  = $iaExtW
    }} elseif ((-not $isLandscape) -and ($iaExtW -gt $iaExtH) -and ($pageH -gt $pageW)) {{
        $origX = $iaOrigY
        $origY = $iaOrigX
        $extW  = $iaExtH
        $extH  = $iaExtW
    }} else {{
        $origX = $iaOrigX
        $origY = $iaOrigY
        $extW  = $iaExtW
        $extH  = $iaExtH
    }}
}}

$iw = [double]$bmp.PixelWidth
$ih = [double]$bmp.PixelHeight

$visual = New-Object System.Windows.Media.DrawingVisual
[System.Windows.Media.RenderOptions]::SetBitmapScalingMode($visual, [System.Windows.Media.BitmapScalingMode]::HighQuality)
$dc = $visual.RenderOpen()

if ($fitMode -eq 'fill') {{
    # Full physical page placement (0, 0, pageW, pageH) with subtle 1.0% edge guard so zero hairline white edge appears
    $bleed = if ($borderlessApplied) {{ 1.008 }} else {{ 1.0 }}
    $scale = [Math]::Max($pageW / $iw, $pageH / $ih) * $bleed
    $dw = $iw * $scale
    $dh = $ih * $scale
    $dx = ($pageW - $dw) * 0.5
    $dy = ($pageH - $dh) * 0.5
    $pageRect = New-Object System.Windows.Rect(0.0, 0.0, $pageW, $pageH)
    $dc.DrawRectangle([System.Windows.Media.Brushes]::White, $null, $pageRect)
    $dc.PushClip((New-Object System.Windows.Media.RectangleGeometry($pageRect)))
    $dc.DrawImage($bmp, (New-Object System.Windows.Rect($dx, $dy, $dw, $dh)))
    $dc.Pop()
}} else {{
    $dc.DrawRectangle([System.Windows.Media.Brushes]::White, $null, (New-Object System.Windows.Rect(0.0, 0.0, $pageW, $pageH)))
    $availW = [Math]::Max(1.0, $extW)
    $availH = [Math]::Max(1.0, $extH)
    $scale = [Math]::Min($availW / $iw, $availH / $ih)
    $dw = $iw * $scale
    $dh = $ih * $scale
    $dx = $origX + ($availW - $dw) * 0.5
    $dy = $origY + ($availH - $dh) * 0.5
    $dc.DrawImage($bmp, (New-Object System.Windows.Rect($dx, $dy, $dw, $dh)))
}}
$dc.Close()

$writer = [System.Printing.PrintQueue]::CreateXpsDocumentWriter($queue)
$writer.Write($visual, $validatedTicket)

$report = @{{
    borderlessRequested = [bool]$wantBorderless
    borderlessApplied   = [bool]$borderlessApplied
    effectiveMediaSize  = [string]$effSizeName
    effectiveMediaType  = [string]$effMediaName
}}
Write-Output ("CB_PRINT_REPORT:" + ($report | ConvertTo-Json -Compress))
"#
    )
}

/// Parses the `CB_PRINT_REPORT:{...}` JSON status line emitted by `build_windows_wpf_print_script`.
pub fn parse_windows_print_report(stdout: &str, job: &PrintJobConfig) -> PrintExecutionReport {
    let want_bl = job.fit_mode == PrintFitMode::FillBorderless;
    for line in stdout.lines().rev() {
        if let Some(json_part) = line.trim().strip_prefix("CB_PRINT_REPORT:") {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_part.trim()) {
                let bl_applied = val["borderlessApplied"].as_bool().unwrap_or(false);
                let eff_size = val["effectiveMediaSize"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let eff_media = val["effectiveMediaType"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                let warning = if want_bl && !bl_applied {
                    Some(format!(
                        "Printer driver '{}' rejected hardware Borderless for media '{}' / size '{}'. Open Printer Driver Properties and select a Photo Paper type & Borderless-supported paper size.",
                        job.printer_name,
                        eff_media.as_deref().unwrap_or("current media"),
                        eff_size.as_deref().unwrap_or("current size")
                    ))
                } else {
                    None
                };

                return PrintExecutionReport {
                    printer_name: job.printer_name.clone(),
                    borderless_requested: want_bl,
                    borderless_applied: bl_applied,
                    effective_media_size: eff_size,
                    effective_media_type: eff_media,
                    warning,
                };
            }
        }
    }

    PrintExecutionReport {
        printer_name: job.printer_name.clone(),
        borderless_requested: want_bl,
        borderless_applied: want_bl,
        effective_media_size: None,
        effective_media_type: None,
        warning: None,
    }
}

/// Parses PowerShell JSON output from `Get-CimInstance Win32_Printer` or `Get-Printer`.
pub fn parse_windows_printers_json(json_raw: &str) -> Vec<PrinterInfo> {
    let trimmed = json_raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };

    let items: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        serde_json::Value::Object(_) => vec![&val],
        _ => Vec::new(),
    };

    let mut printers = Vec::new();
    for obj in items {
        let Some(name) = obj["Name"].as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let is_default = obj["Default"].as_bool().unwrap_or(false);
        let work_offline = obj["WorkOffline"].as_bool().unwrap_or(false);
        let status_code = obj["PrinterStatus"].as_u64();
        let status_str = obj["PrinterStatus"]
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| match status_code {
                Some(3) | Some(0) | None => {
                    if work_offline {
                        "Offline".to_string()
                    } else {
                        "Ready".to_string()
                    }
                }
                Some(4) => "Printing".to_string(),
                Some(5) => "Warmup".to_string(),
                Some(7) => "Offline".to_string(),
                Some(other) => format!("Status {other}"),
            });

        let is_offline = work_offline
            || status_code == Some(7)
            || status_str.to_ascii_lowercase().contains("offline");

        printers.push(PrinterInfo {
            name: name.to_string(),
            is_default,
            status: status_str,
            is_offline,
        });
    }

    printers.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    printers
}

pub fn parse_macos_lpstat_output(lpstat_p: &str, lpstat_d: &str) -> Vec<PrinterInfo> {
    let default_name = lpstat_d
        .lines()
        .find_map(|line| line.split(':').nth(1))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let mut printers = Vec::new();
    for line in lpstat_p.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("printer ") {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let lower = rest.to_ascii_lowercase();
            let is_offline = lower.contains("disabled") || lower.contains("offline");
            let status = if is_offline {
                "Offline".to_string()
            } else if lower.contains("printing") {
                "Printing".to_string()
            } else {
                "Ready".to_string()
            };
            let is_default = !default_name.is_empty() && name == default_name;
            printers.push(PrinterInfo {
                name,
                is_default,
                status,
                is_offline,
            });
        }
    }

    printers.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    printers
}

/// Computes exact `(draw_x, draw_y, draw_w, draw_h)` destination rectangle in page units.
pub fn compute_print_draw_rect(
    page_w: f64,
    page_h: f64,
    img_w: f64,
    img_h: f64,
    fit_mode: PrintFitMode,
) -> (f64, f64, f64, f64) {
    if page_w <= 0.0 || page_h <= 0.0 || img_w <= 0.0 || img_h <= 0.0 {
        return (0.0, 0.0, page_w.max(1.0), page_h.max(1.0));
    }
    let scale = match fit_mode {
        PrintFitMode::FillBorderless => (page_w / img_w).max(page_h / img_h),
        PrintFitMode::Fit => (page_w / img_w).min(page_h / img_h),
    };
    let draw_w = img_w * scale;
    let draw_h = img_h * scale;
    let draw_x = (page_w - draw_w) * 0.5;
    let draw_y = (page_h - draw_h) * 0.5;
    (draw_x, draw_y, draw_w, draw_h)
}

#[cfg(target_os = "windows")]
fn list_printers_windows() -> Result<Vec<PrinterInfo>, String> {
    let ps_cmd = "try { Get-CimInstance Win32_Printer -ErrorAction Stop | Select-Object Name, Default, WorkOffline, PrinterStatus | ConvertTo-Json -Compress } catch { Get-Printer | Select-Object Name, Default, PrinterStatus | ConvertTo-Json -Compress }";
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed querying Windows printers: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("Windows printer query failed: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_windows_printers_json(&stdout))
}

#[cfg(target_os = "windows")]
fn print_image_windows(
    spool_image_path: &Path,
    job: &PrintJobConfig,
) -> Result<PrintExecutionReport, String> {
    let ps_script = build_windows_wpf_print_script(spool_image_path, job);

    let spool_dir = crate::state::temp_print_dir()?;
    let script_path = spool_dir.join(format!("cb_wpf_print_{}.ps1", Uuid::new_v4()));
    std::fs::write(&script_path, ps_script)
        .map_err(|e| format!("Failed writing temporary WPF print script: {e}"))?;

    let output = Command::new("powershell.exe")
        .args([
            "-Sta",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = std::fs::remove_file(&script_path);

    let out = output.map_err(|e| format!("Failed spawning Windows WPF print engine: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!(
                "Failed printing to '{}'. Check that the printer is powered on and online.",
                job.printer_name
            )
        } else {
            format!("Print error: {stderr}")
        });
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_windows_print_report(&stdout, job))
}

#[cfg(target_os = "macos")]
fn list_printers_macos() -> Result<Vec<PrinterInfo>, String> {
    let p_out = Command::new("lpstat")
        .arg("-p")
        .output()
        .map_err(|e| format!("Failed invoking lpstat -p: {e}"))?;
    let d_out = Command::new("lpstat").arg("-d").output().ok();

    let p_str = String::from_utf8_lossy(&p_out.stdout);
    let d_str = d_out
        .as_ref()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();

    Ok(parse_macos_lpstat_output(&p_str, &d_str))
}

#[cfg(target_os = "macos")]
fn print_image_macos(
    spool_image_path: &Path,
    job: &PrintJobConfig,
) -> Result<PrintExecutionReport, String> {
    use image::GenericImageView;

    let copies = job.copies.clamp(1, 10);
    let is_landscape = image::open(spool_image_path)
        .map(|im| {
            let (iw, ih) = im.dimensions();
            resolve_print_is_landscape(iw, ih, job.orientation)
        })
        .unwrap_or(job.orientation == PrintOrientation::Landscape);

    let is_borderless = job.fit_mode == PrintFitMode::FillBorderless;

    let run_lp = |media_opt: Option<&str>, zero_margins: bool| -> Result<std::process::Output, String> {
        let mut cmd = Command::new("lp");
        cmd.arg("-d")
            .arg(job.printer_name.trim())
            .arg("-n")
            .arg(copies.to_string())
            .arg("-o")
            .arg("fit-to-page");

        if zero_margins {
            cmd.args([
                "-o",
                "page-left=0",
                "-o",
                "page-right=0",
                "-o",
                "page-top=0",
                "-o",
                "page-bottom=0",
            ]);
        }
        if let Some(media) = media_opt {
            cmd.arg("-o").arg(format!("media={media}"));
        }
        if is_landscape {
            cmd.arg("-o").arg("landscape");
        } else if job.orientation == PrintOrientation::Portrait {
            cmd.arg("-o").arg("orientation-requested=3");
        }
        cmd.arg(spool_image_path);
        cmd.output()
            .map_err(|e| format!("Failed invoking macOS CUPS lp command: {e}"))
    };

    let primary_media = if is_borderless {
        job.paper_size
            .cups_borderless_media_name()
            .or_else(|| job.paper_size.cups_media_name())
    } else {
        job.paper_size.cups_media_name()
    };

    let out = run_lp(primary_media, is_borderless)?;
    if out.status.success() {
        return Ok(PrintExecutionReport {
            printer_name: job.printer_name.clone(),
            borderless_requested: is_borderless,
            borderless_applied: is_borderless,
            effective_media_size: primary_media.map(|s| s.to_string()),
            effective_media_type: None,
            warning: None,
        });
    }

    if is_borderless && job.paper_size.cups_borderless_media_name().is_some() {
        let fallback_media = job.paper_size.cups_media_name();
        let fallback_out = run_lp(fallback_media, true)?;
        if fallback_out.status.success() {
            return Ok(PrintExecutionReport {
                printer_name: job.printer_name.clone(),
                borderless_requested: true,
                borderless_applied: false,
                effective_media_size: fallback_media.map(|s| s.to_string()),
                effective_media_type: None,
                warning: Some(
                    "CUPS PPD did not accept '.Borderless' media suffix; printed with zero-margin flags on standard media."
                        .to_string(),
                ),
            });
        }
    }

    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(format!("CUPS print error: {stderr}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color_engine::lut::Lut3D;
    use crate::color_engine::sharpen::apply_luminance_unsharp_mask_f32;
    use crate::color_engine::{FineTuneParams, RgbF32Image};

    #[test]
    fn test_parse_windows_printers_single_and_array() {
        let single_json = r#"{"Name":"DNP DS620","Default":true,"WorkOffline":false,"PrinterStatus":3}"#;
        let single = parse_windows_printers_json(single_json);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].name, "DNP DS620");
        assert!(single[0].is_default);
        assert!(!single[0].is_offline);

        let multi_json = r#"[
            {"Name":"Office LaserJet","Default":false,"WorkOffline":true,"PrinterStatus":7},
            {"Name":"Canon SELPHY CP1500","Default":true,"WorkOffline":false,"PrinterStatus":3}
        ]"#;
        let multi = parse_windows_printers_json(multi_json);
        assert_eq!(multi.len(), 2);
        assert_eq!(multi[0].name, "Canon SELPHY CP1500");
        assert!(multi[0].is_default);
        assert_eq!(multi[1].name, "Office LaserJet");
        assert!(multi[1].is_offline);
    }

    #[test]
    fn test_cover_crop_and_fit_math_zero_white_margins() {
        // 1. 4x6 Landscape from 16:9 frame (1920x1080 -> 1620x1080, zero margins on 600x400 sheet)
        let (x1, y1, w1, h1) = compute_cover_crop_rect(
            1920,
            1080,
            PaperSizePreset::Size4x6,
            PrintOrientation::Auto,
        );
        assert_eq!((x1, y1, w1, h1), (150, 0, 1620, 1080));
        let (dx, dy, dw, dh) =
            compute_print_draw_rect(576.0, 384.0, w1 as f64, h1 as f64, PrintFitMode::FillBorderless);
        assert!((dx - 0.0).abs() < 1e-6 && (dy - 0.0).abs() < 1e-6);
        assert!((dw - 576.0).abs() < 1e-6 && (dh - 384.0).abs() < 1e-6);

        // 2. 4x6 Portrait from 9:16 vertical snapshot (1080x1920 -> 1080x1620)
        let (x2, y2, w2, h2) = compute_cover_crop_rect(
            1080,
            1920,
            PaperSizePreset::Size4x6,
            PrintOrientation::Portrait,
        );
        assert_eq!((x2, y2, w2, h2), (0, 150, 1080, 1620));
        let (dx2, dy2, dw2, dh2) =
            compute_print_draw_rect(384.0, 576.0, w2 as f64, h2 as f64, PrintFitMode::FillBorderless);
        assert!((dx2 - 0.0).abs() < 1e-6 && (dy2 - 0.0).abs() < 1e-6);
        assert!((dw2 - 384.0).abs() < 1e-6 && (dh2 - 576.0).abs() < 1e-6);

        // 3. 5x7 Portrait & Landscape + A4 Portrait & Landscape
        let (_, _, w3, h3) = compute_cover_crop_rect(
            2000,
            3000,
            PaperSizePreset::Size5x7,
            PrintOrientation::Auto,
        );
        assert_eq!((w3, h3), (2000, 2800));

        let (_, _, wa, ha) = compute_cover_crop_rect(
            4000,
            3000,
            PaperSizePreset::A4,
            PrintOrientation::Landscape,
        );
        assert!(((wa as f64 / ha as f64) - (1169.0 / 827.0)).abs() < 1e-3);

        // 4. Fit mode preserves 100% of image centered inside printable rect
        let (fx, fy, fw, fh) =
            compute_print_draw_rect(576.0, 384.0, 1600.0, 1200.0, PrintFitMode::Fit);
        assert!((fh - 384.0).abs() < 1e-6);
        assert!((fw - 512.0).abs() < 1e-6);
        assert!((fx - 32.0).abs() < 1e-6);
        assert!((fy - 0.0).abs() < 1e-6);
    }

    #[test]
    fn test_print_render_tonal_parity_identity_zero_drift() {
        // Full 0..=255 shadow-to-highlight ramp + dark suit & bright shirt RGB samples
        let mut orig_rgb = RgbImage::new(256, 2);
        for x in 0..=255u8 {
            orig_rgb.put_pixel(x as u32, 0, image::Rgb([x, x, x]));
            // Row 1: chromatic skin / shirt / dark-suit test colors
            orig_rgb.put_pixel(
                x as u32,
                1,
                image::Rgb([x, x.saturating_add(14), x.saturating_sub(19)]),
            );
        }

        let mut f32_buf =
            RgbF32Image::from_dynamic_image(&DynamicImage::ImageRgb8(orig_rgb.clone()));
        let identity_lut = Lut3D::identity(33);
        let neutral_ft = FineTuneParams::default();

        // Execute exact print render grading pipeline
        identity_lut.apply_with_fine_tune_in_place_f32(&mut f32_buf, &neutral_ft);
        apply_luminance_unsharp_mask_f32(&mut f32_buf, neutral_ft.sharpness, neutral_ft.intensity);
        let out_rgb = f32_buf.to_rgb8_image();

        // Every single pixel across 0..=255 blacks, dark suits, midtones, and white shirts must match 0-LSB!
        for y in 0..2 {
            for x in 0..256 {
                assert_eq!(
                    out_rgb.get_pixel(x, y),
                    orig_rgb.get_pixel(x, y),
                    "tonal or gamma drift at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn test_wpf_printticket_script_generation_and_borderless_status_parsing() {
        let job = PrintJobConfig {
            printer_name: "EPSON L8050 Series".to_string(),
            paper_size: PaperSizePreset::Size4x6,
            fit_mode: PrintFitMode::FillBorderless,
            orientation: PrintOrientation::Auto,
            copies: 2,
            media_type: PrintMediaType::AutoPhoto,
        };
        let script = build_windows_wpf_print_script(Path::new("C:\\temp\\print.jpg"), &job);

        // Verify hardware PrintTicket + WIC sRGB + XpsDocumentWriter invariants
        assert!(script.contains("UserPrintTicket"));
        assert!(script.contains("[System.Printing.PageBorderless]::Borderless"));
        assert!(script.contains("$targetShortUm  = 101600"));
        assert!(script.contains("$targetLongUm   = 152400"));
        assert!(script.contains("[System.Windows.Media.Imaging.BitmapCreateOptions]::None"));
        assert!(!script.contains("IgnoreColorProfile"));
        assert!(script.contains("[System.Printing.OutputColor]::Color"));
        assert!(script.contains("CreateXpsDocumentWriter($queue)"));

        // 1. Validated borderless success report
        let ok_stdout = r#"CB_PRINT_REPORT:{"borderlessRequested":true,"borderlessApplied":true,"effectiveMediaSize":"ns0000:Fullsize4x6","effectiveMediaType":"ns0000:EpsonPhotoPaperGlossy"}"#;
        let ok_rep = parse_windows_print_report(ok_stdout, &job);
        assert!(ok_rep.borderless_requested);
        assert!(ok_rep.borderless_applied);
        assert_eq!(
            ok_rep.effective_media_size.as_deref(),
            Some("ns0000:Fullsize4x6")
        );
        assert_eq!(
            ok_rep.effective_media_type.as_deref(),
            Some("ns0000:EpsonPhotoPaperGlossy")
        );
        assert!(ok_rep.warning.is_none());

        // 2. Driver-rejected borderless report -> surfaces clear warning to UI
        let rejected_stdout = r#"CB_PRINT_REPORT:{"borderlessRequested":true,"borderlessApplied":false,"effectiveMediaSize":"psk:ISOA4","effectiveMediaType":"psk:Plain"}"#;
        let rej_rep = parse_windows_print_report(rejected_stdout, &job);
        assert!(rej_rep.borderless_requested);
        assert!(!rej_rep.borderless_applied);
        assert!(rej_rep.warning.is_some());
    }

    #[test]
    fn test_rgba_flattens_over_pure_white_24bit_and_embeds_srgb_icc() {
        let mut rgba = RgbaImage::new(3, 1);
        rgba.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        rgba.put_pixel(1, 0, image::Rgba([0, 0, 0, 128]));
        rgba.put_pixel(2, 0, image::Rgba([18, 22, 30, 255]));

        let flat = flatten_dynamic_to_opaque_white_rgb8(&DynamicImage::ImageRgba8(rgba));
        assert_eq!(flat.get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(flat.get_pixel(1, 0).0, [127, 127, 127]);
        assert_eq!(flat.get_pixel(2, 0).0, [18, 22, 30]);

        let icc = srgb_v2_icc_profile();
        assert!(icc.len() >= 400);
        assert_eq!(&icc[36..40], b"acsp");

        let mut sample = RgbImage::new(30, 20);
        for (x, y, px) in sample.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 8) as u8, (y * 12) as u8, 140]);
        }
        let temp_src =
            std::env::temp_dir().join(format!("cb_clean_print_src_{}.png", Uuid::new_v4()));
        let temp_dst =
            std::env::temp_dir().join(format!("cb_clean_print_dst_{}.jpg", Uuid::new_v4()));
        sample.save(&temp_src).expect("save temp png");

        let job = PrintJobConfig {
            printer_name: "EPSON L8050 Series".to_string(),
            paper_size: PaperSizePreset::Size4x6,
            fit_mode: PrintFitMode::FillBorderless,
            orientation: PrintOrientation::Auto,
            copies: 1,
            media_type: PrintMediaType::AutoPhoto,
        };
        prepare_clean_print_ready_file(&temp_src, &job, &temp_dst).expect("prepare ready spool");
        let _ = std::fs::remove_file(&temp_src);

        let jpg_bytes = std::fs::read(&temp_dst).expect("read spool jpg");
        let _ = std::fs::remove_file(&temp_dst);
        assert!(
            jpg_bytes.windows(11).any(|w| w == b"ICC_PROFILE"),
            "print-ready JPEG must embed standard sRGB APP2 ICC_PROFILE"
        );
    }
}

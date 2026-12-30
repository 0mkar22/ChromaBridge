use crate::print_manager::{save_rgb8_jpeg_with_srgb_icc, PrintMediaType};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const CALIBRATIONS_FILENAME: &str = "printer_calibrations.json";
pub const DEFAULT_TRAY_CAPACITY: u32 = 50;
pub const LOW_PAPER_SHEET_THRESHOLD: u32 = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrinterCalibrationProfile {
    pub printer_name: String,
    /// Per-unit brightness trim (`-20.0` to `+20.0`, default `0.0` = identity).
    pub brightness_trim: f32,
    /// Per-unit contrast trim (`-20.0` to `+20.0`, default `0.0` = identity).
    pub contrast_trim: f32,
    /// Per-unit warmth/temperature trim (`-20.0` cool to `+20.0` warm, default `0.0` = identity).
    pub temperature_trim: f32,
    /// Per-unit green/magenta tint trim (`-20.0` green to `+20.0` magenta, default `0.0` = identity).
    pub tint_trim: f32,
    /// Optional per-printer paper media override (e.g., Glossy vs Matte on secondary unit).
    pub media_type_override: Option<PrintMediaType>,
    /// Loaded paper tray sheet capacity (`0` disables sheet counting for this printer; default `50`).
    pub tray_capacity: u32,
    /// Remaining sheets currently in this printer's paper tray.
    pub remaining_sheets: u32,
}

impl Default for PrinterCalibrationProfile {
    fn default() -> Self {
        Self {
            printer_name: String::new(),
            brightness_trim: 0.0,
            contrast_trim: 0.0,
            temperature_trim: 0.0,
            tint_trim: 0.0,
            media_type_override: None,
            tray_capacity: DEFAULT_TRAY_CAPACITY,
            remaining_sheets: DEFAULT_TRAY_CAPACITY,
        }
    }
}

impl PrinterCalibrationProfile {
    pub fn for_printer(name: &str) -> Self {
        Self {
            printer_name: name.trim().to_string(),
            ..Self::default()
        }
    }

    pub fn sanitized(mut self) -> Self {
        self.printer_name = self.printer_name.trim().to_string();
        self.brightness_trim = self.brightness_trim.clamp(-20.0, 20.0);
        self.contrast_trim = self.contrast_trim.clamp(-20.0, 20.0);
        self.temperature_trim = self.temperature_trim.clamp(-20.0, 20.0);
        self.tint_trim = self.tint_trim.clamp(-20.0, 20.0);
        self.tray_capacity = self.tray_capacity.min(2000);
        if self.tray_capacity > 0 && self.remaining_sheets > self.tray_capacity {
            self.remaining_sheets = self.tray_capacity;
        }
        self
    }

    pub fn is_identity_color(&self) -> bool {
        self.brightness_trim.abs() < 1e-4
            && self.contrast_trim.abs() < 1e-4
            && self.temperature_trim.abs() < 1e-4
            && self.tint_trim.abs() < 1e-4
    }

    pub fn is_low_paper(&self) -> bool {
        self.tray_capacity > 0 && self.remaining_sheets < LOW_PAPER_SHEET_THRESHOLD
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayConsumptionReport {
    pub printer_name: String,
    pub copies_consumed: u32,
    pub tray_capacity: u32,
    pub remaining_sheets: u32,
    pub low_paper_alert: bool,
}

fn calibrations_file_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(CALIBRATIONS_FILENAME)
}

pub fn load_calibrations_from_dir(app_data_dir: &Path) -> Vec<PrinterCalibrationProfile> {
    let path = calibrations_file_path(app_data_dir);
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<PrinterCalibrationProfile>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .map(PrinterCalibrationProfile::sanitized)
        .filter(|p| !p.printer_name.is_empty())
        .collect()
}

pub fn save_calibrations_to_dir(
    app_data_dir: &Path,
    profiles: &[PrinterCalibrationProfile],
) -> Result<(), String> {
    std::fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Failed creating app data directory: {e}"))?;
    let dest = calibrations_file_path(app_data_dir);
    let tmp = app_data_dir.join("printer_calibrations.json.tmp");
    let raw = serde_json::to_string_pretty(profiles)
        .map_err(|e| format!("Failed serializing printer_calibrations.json: {e}"))?;
    std::fs::write(&tmp, &raw)
        .map_err(|e| format!("Failed writing temp printer_calibrations.json: {e}"))?;
    if std::fs::rename(&tmp, &dest).is_err() {
        std::fs::write(&dest, &raw)
            .map_err(|e| format!("Failed writing printer_calibrations.json: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn get_or_default_profile(
    profiles: &[PrinterCalibrationProfile],
    printer_name: &str,
) -> PrinterCalibrationProfile {
    let needle = printer_name.trim();
    profiles
        .iter()
        .find(|p| p.printer_name.eq_ignore_ascii_case(needle))
        .cloned()
        .unwrap_or_else(|| PrinterCalibrationProfile::for_printer(needle))
}

pub fn upsert_calibration_in_dir(
    app_data_dir: &Path,
    profile: PrinterCalibrationProfile,
) -> Result<PrinterCalibrationProfile, String> {
    let clean = profile.sanitized();
    if clean.printer_name.is_empty() {
        return Err("Printer name cannot be empty.".to_string());
    }
    let mut list = load_calibrations_from_dir(app_data_dir);
    if let Some(slot) = list
        .iter_mut()
        .find(|p| p.printer_name.eq_ignore_ascii_case(&clean.printer_name))
    {
        *slot = clean.clone();
    } else {
        list.push(clean.clone());
    }
    save_calibrations_to_dir(app_data_dir, &list)?;
    Ok(clean)
}

pub fn set_tray_capacity_in_dir(
    app_data_dir: &Path,
    printer_name: &str,
    capacity: u32,
    refill_to_full: bool,
) -> Result<PrinterCalibrationProfile, String> {
    let clean_name = printer_name.trim();
    if clean_name.is_empty() {
        return Err("Printer name cannot be empty.".to_string());
    }
    let mut list = load_calibrations_from_dir(app_data_dir);
    let clamped_cap = capacity.min(2000);
    let updated = if let Some(slot) = list
        .iter_mut()
        .find(|p| p.printer_name.eq_ignore_ascii_case(clean_name))
    {
        slot.tray_capacity = clamped_cap;
        if refill_to_full || slot.remaining_sheets > clamped_cap {
            slot.remaining_sheets = clamped_cap;
        }
        slot.clone()
    } else {
        let mut fresh = PrinterCalibrationProfile::for_printer(clean_name);
        fresh.tray_capacity = clamped_cap;
        fresh.remaining_sheets = clamped_cap;
        list.push(fresh.clone());
        fresh
    };
    save_calibrations_to_dir(app_data_dir, &list)?;
    Ok(updated)
}

pub fn refill_tray_in_dir(
    app_data_dir: &Path,
    printer_name: &str,
) -> Result<PrinterCalibrationProfile, String> {
    let clean_name = printer_name.trim();
    if clean_name.is_empty() {
        return Err("Printer name cannot be empty.".to_string());
    }
    let mut list = load_calibrations_from_dir(app_data_dir);
    let updated = if let Some(slot) = list
        .iter_mut()
        .find(|p| p.printer_name.eq_ignore_ascii_case(clean_name))
    {
        if slot.tray_capacity == 0 {
            slot.tray_capacity = DEFAULT_TRAY_CAPACITY;
        }
        slot.remaining_sheets = slot.tray_capacity;
        slot.clone()
    } else {
        let fresh = PrinterCalibrationProfile::for_printer(clean_name);
        list.push(fresh.clone());
        fresh
    };
    save_calibrations_to_dir(app_data_dir, &list)?;
    Ok(updated)
}

pub fn consume_tray_sheets_in_dir(
    app_data_dir: &Path,
    printer_name: &str,
    copies: u8,
) -> Result<TrayConsumptionReport, String> {
    let clean_name = printer_name.trim();
    let used = (copies.max(1)) as u32;
    if clean_name.is_empty() {
        return Ok(TrayConsumptionReport {
            printer_name: String::new(),
            copies_consumed: used,
            tray_capacity: 0,
            remaining_sheets: 0,
            low_paper_alert: false,
        });
    }

    let mut list = load_calibrations_from_dir(app_data_dir);
    let updated = if let Some(slot) = list
        .iter_mut()
        .find(|p| p.printer_name.eq_ignore_ascii_case(clean_name))
    {
        if slot.tray_capacity > 0 {
            slot.remaining_sheets = slot.remaining_sheets.saturating_sub(used);
        }
        slot.clone()
    } else {
        let mut fresh = PrinterCalibrationProfile::for_printer(clean_name);
        fresh.remaining_sheets = fresh.remaining_sheets.saturating_sub(used);
        list.push(fresh.clone());
        fresh
    };
    save_calibrations_to_dir(app_data_dir, &list)?;

    Ok(TrayConsumptionReport {
        printer_name: updated.printer_name.clone(),
        copies_consumed: used,
        tray_capacity: updated.tray_capacity,
        remaining_sheets: updated.remaining_sheets,
        low_paper_alert: updated.is_low_paper(),
    })
}

/// Applies subtle per-printer hardware calibration trims (`-20..+20`) to a `24bpp` sRGB buffer.
/// When `profile.is_identity_color()` is true, returns an exact clone without altering pixels.
pub fn apply_printer_calibration_to_rgb8(
    src: &RgbImage,
    profile: &PrinterCalibrationProfile,
) -> RgbImage {
    let clean = profile.clone().sanitized();
    if clean.is_identity_color() {
        return src.clone();
    }

    // Gentle per-unit trim scales (`±20` -> `±8%` exposure/contrast/channel balance)
    let bright_offset = (clean.brightness_trim / 100.0) * 0.42;
    let contrast_gain = 1.0 + (clean.contrast_trim / 100.0) * 0.45;
    let temp_shift = (clean.temperature_trim / 100.0) * 0.16;
    let tint_shift = (clean.tint_trim / 100.0) * 0.14;

    let mut out = RgbImage::new(src.width(), src.height());
    for (x, y, px) in src.enumerate_pixels() {
        let mut r = (px[0] as f32) / 255.0;
        let mut g = (px[1] as f32) / 255.0;
        let mut b = (px[2] as f32) / 255.0;

        // Brightness + Midpoint contrast in perceptual sRGB domain (highlight roll-off safe)
        r = ((r - 0.5) * contrast_gain + 0.5) + bright_offset * (1.0 - 0.35 * r * r);
        g = ((g - 0.5) * contrast_gain + 0.5) + bright_offset * (1.0 - 0.35 * g * g);
        b = ((b - 0.5) * contrast_gain + 0.5) + bright_offset * (1.0 - 0.35 * b * b);

        // Per-printer ink warmth (R/B) and green-magenta tint (G vs R/B) trim
        r += temp_shift + tint_shift * 0.35;
        g -= tint_shift * 0.70;
        b -= temp_shift - tint_shift * 0.35;

        let ru8 = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let gu8 = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let bu8 = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
        out.put_pixel(x, y, Rgb([ru8, gu8, bu8]));
    }
    out
}

/// Produces the per-printer calibrated spool JPEG if non-identity calibration trims are active,
/// or returns `base_spool_path` untouched when the printer profile is identity.
pub fn prepare_calibrated_spool_file(
    base_spool_path: &Path,
    profile: &PrinterCalibrationProfile,
    calibrated_dest_path: &Path,
) -> Result<PathBuf, String> {
    if profile.is_identity_color() {
        return Ok(base_spool_path.to_path_buf());
    }
    let dyn_img = image::open(base_spool_path).map_err(|e| {
        format!(
            "Failed reading base spool image '{}' for printer calibration: {e}",
            base_spool_path.display()
        )
    })?;
    let rgb = dyn_img.to_rgb8();
    let calibrated = apply_printer_calibration_to_rgb8(&rgb, profile);
    save_rgb8_jpeg_with_srgb_icc(&calibrated, calibrated_dest_path, 98)?;
    Ok(calibrated_dest_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn identity_calibration_leaves_pixels_exact() {
        let mut src = RgbImage::new(4, 4);
        src.put_pixel(0, 0, Rgb([18, 42, 90]));
        src.put_pixel(1, 1, Rgb([210, 195, 180]));
        let prof = PrinterCalibrationProfile::for_printer("EPSON L8050 #1");
        assert!(prof.is_identity_color());
        let out = apply_printer_calibration_to_rgb8(&src, &prof);
        assert_eq!(out.get_pixel(0, 0), &Rgb([18, 42, 90]));
        assert_eq!(out.get_pixel(1, 1), &Rgb([210, 195, 180]));
    }

    #[test]
    fn paper_tray_low_sheet_alert_and_refill_lifecycle() {
        let dir = tempdir().expect("tempdir");
        let printer = "EPSON L8050 Series";

        // Configure 8-sheet capacity
        let p0 = set_tray_capacity_in_dir(dir.path(), printer, 8, true).expect("set cap");
        assert_eq!(p0.tray_capacity, 8);
        assert_eq!(p0.remaining_sheets, 8);
        assert!(!p0.is_low_paper());

        // Consume 3 sheets -> 5 remaining (threshold is strictly `< 5`, so NO alert at 5)
        let r1 = consume_tray_sheets_in_dir(dir.path(), printer, 3).expect("consume 3");
        assert_eq!(r1.remaining_sheets, 5);
        assert!(!r1.low_paper_alert);

        // Consume 1 more sheet -> 4 remaining (`< 5` triggers low-paper alert!)
        let r2 = consume_tray_sheets_in_dir(dir.path(), printer, 1).expect("consume 1");
        assert_eq!(r2.remaining_sheets, 4);
        assert!(r2.low_paper_alert);

        // Refilled Tray resets remaining back to 8 and clears alert
        let refilled = refill_tray_in_dir(dir.path(), printer).expect("refill");
        assert_eq!(refilled.remaining_sheets, 8);
        assert!(!refilled.is_low_paper());
    }
}

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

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
    /// Returns `(width_hundredths_inch, height_hundredths_inch)` in portrait orientation, if fixed.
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintJobConfig {
    pub printer_name: String,
    pub paper_size: PaperSizePreset,
    pub fit_mode: PrintFitMode,
    pub orientation: PrintOrientation,
    pub copies: u8,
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

pub fn print_image_file(image_path: &Path, job: &PrintJobConfig) -> Result<(), String> {
    if !image_path.exists() {
        return Err(format!(
            "Print image file '{}' does not exist.",
            image_path.display()
        ));
    }
    if job.printer_name.trim().is_empty() {
        return Err("Select a target printer before printing.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        print_image_windows(image_path, job)
    }
    #[cfg(target_os = "macos")]
    {
        print_image_macos(image_path, job)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = job;
        Err("Direct printing is supported on Windows and macOS.".to_string())
    }
}

/// Parses PowerShell JSON output from `Get-CimInstance Win32_Printer` or `Get-Printer`
/// (handles empty stdout, single JSON object `{...}`, or JSON array `[{...}, ...]`).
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

    // Sort default printer first, then alphabetically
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

/// Computes exact `(draw_x, draw_y, draw_w, draw_h)` destination rectangle in page units
/// for `FillBorderless` (cover-crop centered) vs `Fit` (letterbox-contain centered).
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
fn print_image_windows(image_path: &Path, job: &PrintJobConfig) -> Result<(), String> {
    use uuid::Uuid;

    let copies = job.copies.clamp(1, 10);
    let escaped_printer = job.printer_name.replace('\'', "''");
    let escaped_img = image_path.to_string_lossy().replace('\'', "''");

    let (target_w_hun, target_h_hun, has_custom_size) =
        match job.paper_size.dimensions_hundredths_inch() {
            Some((w, h)) => (w, h, true),
            None => (0, 0, false),
        };

    let orient_str = match job.orientation {
        PrintOrientation::Auto => "auto",
        PrintOrientation::Portrait => "portrait",
        PrintOrientation::Landscape => "landscape",
    };

    let fill_str = match job.fit_mode {
        PrintFitMode::FillBorderless => "fill",
        PrintFitMode::Fit => "fit",
    };

    let ps_script = format!(
        r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$printerName = '{escaped_printer}'
$imagePath   = '{escaped_img}'
$copies      = {copies}
$hasSize     = ${has_custom}
$targetW     = {target_w_hun}
$targetH     = {target_h_hun}
$orientMode  = '{orient_str}'
$fitMode     = '{fill_str}'

$img = [System.Drawing.Image]::FromFile($imagePath)
try {{
    $doc = New-Object System.Drawing.Printing.PrintDocument
    $doc.DocumentName = [System.IO.Path]::GetFileName($imagePath)
    $doc.PrinterSettings.PrinterName = $printerName
    if (-not $doc.PrinterSettings.IsValid) {{
        throw "Printer '$printerName' is not available or offline."
    }}
    $doc.PrinterSettings.Copies = [int16]$copies
    # Suppress modal OS printing popup dialog so ChromaBridge/Photoshop never lose focus
    $doc.PrintController = New-Object System.Drawing.Printing.StandardPrintController
    $doc.OriginAtMargins = $false

    if ($hasSize) {{
        $matched = $null
        foreach ($ps in $doc.PrinterSettings.PaperSizes) {{
            $pw = [Math]::Min($ps.Width, $ps.Height)
            $ph = [Math]::Max($ps.Width, $ps.Height)
            if ([Math]::Abs($pw - $targetW) -le 14 -and [Math]::Abs($ph - $targetH) -le 14) {{
                $matched = $ps
                break
            }}
        }}
        if ($null -ne $matched) {{
            $doc.DefaultPageSettings.PaperSize = $matched
        }} else {{
            $doc.DefaultPageSettings.PaperSize = New-Object System.Drawing.Printing.PaperSize('ChromaBridgeCustom', $targetW, $targetH)
        }}
    }}

    if ($orientMode -eq 'landscape') {{
        $doc.DefaultPageSettings.Landscape = $true
    }} elseif ($orientMode -eq 'portrait') {{
        $doc.DefaultPageSettings.Landscape = $false
    }} else {{
        $doc.DefaultPageSettings.Landscape = ($img.Width -gt $img.Height)
    }}

    $doc.add_PrintPage({{
        param($sender, $e)
        $g = $e.Graphics
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode   = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.SmoothingMode     = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality

        $bounds = $e.PageBounds
        $pw = [double]$bounds.Width
        $ph = [double]$bounds.Height
        $iw = [double]$img.Width
        $ih = [double]$img.Height

        if ($fitMode -eq 'fill') {{
            $scale = [Math]::Max($pw / $iw, $ph / $ih)
        }} else {{
            $scale = [Math]::Min($pw / $iw, $ph / $ih)
        }}

        $dw = [float]($iw * $scale)
        $dh = [float]($ih * $scale)
        $dx = [float]($bounds.X + ($pw - $dw) * 0.5)
        $dy = [float]($bounds.Y + ($ph - $dh) * 0.5)

        $g.DrawImage($img, $dx, $dy, $dw, $dh)
        $e.HasMorePages = $false
    }})

    $doc.Print()
    $doc.Dispose()
}} finally {{
    $img.Dispose()
}}
"#,
        has_custom = if has_custom_size { "true" } else { "false" }
    );

    let spool_dir = crate::state::temp_print_dir()?;
    let script_path = spool_dir.join(format!("cb_print_{}.ps1", Uuid::new_v4()));
    std::fs::write(&script_path, ps_script)
        .map_err(|e| format!("Failed writing temporary print script: {e}"))?;

    let output = Command::new("powershell.exe")
        .args([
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

    let out = output.map_err(|e| format!("Failed spawning Windows print engine: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Failed printing to '{}'. Check that the printer is online.", job.printer_name)
        } else {
            format!("Print error: {stderr}")
        });
    }

    Ok(())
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
fn print_image_macos(image_path: &Path, job: &PrintJobConfig) -> Result<(), String> {
    use image::GenericImageView;
    use uuid::Uuid;

    let copies = job.copies.clamp(1, 10);

    // Pre-crop for FillBorderless if a paper aspect ratio is known so CUPS dyesub/inkjet prints edge-to-edge
    let mut temp_cropped_path = None;
    let mut is_landscape = false;
    if let Ok(img) = image::open(image_path) {
        let (iw, ih) = img.dimensions();
        is_landscape = match job.orientation {
            PrintOrientation::Auto => iw > ih,
            PrintOrientation::Landscape => true,
            PrintOrientation::Portrait => false,
        };

        if job.fit_mode == PrintFitMode::FillBorderless {
            if let Some((pw, ph)) = job.paper_size.dimensions_hundredths_inch() {
                let target_aspect = if is_landscape {
                    (ph as f32) / (pw as f32)
                } else {
                    (pw as f32) / (ph as f32)
                };
                let cur_aspect = (iw as f32) / (ih.max(1) as f32);
                if (cur_aspect - target_aspect).abs() > 0.015 {
                    let (crop_w, crop_h) = if cur_aspect > target_aspect {
                        (((ih as f32) * target_aspect).round() as u32, ih)
                    } else {
                        (iw, ((iw as f32) / target_aspect).round() as u32)
                    };
                    let cx = iw.saturating_sub(crop_w) / 2;
                    let cy = ih.saturating_sub(crop_h) / 2;
                    let cropped = img.crop_imm(cx, cy, crop_w.max(1), crop_h.max(1));
                    let spool = crate::state::temp_print_dir()?;
                    let tp = spool.join(format!("cb_cups_crop_{}.jpg", Uuid::new_v4()));
                    if cropped.save(&tp).is_ok() {
                        temp_cropped_path = Some(tp);
                    }
                }
            }
        }
    }

    let send_path = temp_cropped_path.as_deref().unwrap_or(image_path);
    let mut cmd = Command::new("lp");
    cmd.arg("-d")
        .arg(job.printer_name.trim())
        .arg("-n")
        .arg(copies.to_string())
        .arg("-o")
        .arg("fit-to-page");

    if let Some(media) = job.paper_size.cups_media_name() {
        cmd.arg("-o").arg(format!("media={media}"));
    }
    if is_landscape {
        cmd.arg("-o").arg("landscape");
    } else if job.orientation == PrintOrientation::Portrait {
        cmd.arg("-o").arg("orientation-requested=3");
    }

    cmd.arg(send_path);
    let out = cmd
        .output()
        .map_err(|e| format!("Failed invoking macOS CUPS lp command: {e}"))?;

    if let Some(tp) = temp_cropped_path {
        let _ = std::fs::remove_file(tp);
    }

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("CUPS print error: {stderr}"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_windows_printers_single_and_array() {
        // Single printer JSON object (PowerShell ConvertTo-Json emits object instead of array for 1 item!)
        let single_json = r#"{"Name":"DNP DS620","Default":true,"WorkOffline":false,"PrinterStatus":3}"#;
        let single = parse_windows_printers_json(single_json);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].name, "DNP DS620");
        assert!(single[0].is_default);
        assert!(!single[0].is_offline);

        // Multi-printer array
        let multi_json = r#"[
            {"Name":"Office LaserJet","Default":false,"WorkOffline":true,"PrinterStatus":7},
            {"Name":"Canon SELPHY CP1500","Default":true,"WorkOffline":false,"PrinterStatus":3}
        ]"#;
        let multi = parse_windows_printers_json(multi_json);
        assert_eq!(multi.len(), 2);
        // Default sorted first
        assert_eq!(multi[0].name, "Canon SELPHY CP1500");
        assert!(multi[0].is_default);
        assert_eq!(multi[1].name, "Office LaserJet");
        assert!(multi[1].is_offline);
    }

    #[test]
    fn test_parse_macos_lpstat_and_print_rect_math() {
        let p = "printer DNP_RX1 is idle.  enabled since Thu Dec 24 12:00:00 2026\nprinter Old_USB disabled since Wed";
        let d = "system default destination: DNP_RX1";
        let list = parse_macos_lpstat_output(p, d);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "DNP_RX1");
        assert!(list[0].is_default);
        assert!(!list[0].is_offline);
        assert!(list[1].is_offline);

        // FillBorderless covers full 400x600 page without margins
        let (fx, fy, fw, fh) =
            compute_print_draw_rect(600.0, 400.0, 3000.0, 2400.0, PrintFitMode::FillBorderless);
        assert!((fw - 600.0).abs() < 1e-6);
        assert!(fh >= 480.0 - 1e-6);
        assert!((fx - 0.0).abs() < 1e-6);
        assert!(fy < 0.0);

        // Fit preserves full image inside 600x400 page
        let (kx, ky, kw, kh) =
            compute_print_draw_rect(600.0, 400.0, 3000.0, 2400.0, PrintFitMode::Fit);
        assert!((kh - 400.0).abs() < 1e-6);
        assert!((kw - 500.0).abs() < 1e-6);
        assert!((kx - 50.0).abs() < 1e-6);
        assert!((ky - 0.0).abs() < 1e-6);
    }
}

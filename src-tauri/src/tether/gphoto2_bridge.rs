use crate::tether::types::{
    detect_vendor_from_strings, DownloadedPhoto, TetherCameraInfo, TetherCameraStatus,
    TetherTransportKind,
};
use std::path::Path;
use std::process::Command;

/// Checks if the `gphoto2` CLI is installed on `PATH` (primarily macOS Homebrew / Linux).
pub fn is_gphoto2_available() -> bool {
    Command::new("gphoto2")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Parses `gphoto2 --auto-detect` tabular output into `TetherCameraInfo` items.
pub fn parse_gphoto2_auto_detect_output(stdout: &str) -> Vec<TetherCameraInfo> {
    let mut cameras = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Model")
            || trimmed.starts_with("---")
        {
            continue;
        }
        // Standard format: `Sony Alpha-A7r IV              usb:002,005`
        if let Some(usb_idx) = trimmed.rfind("usb:") {
            let model = trimmed[..usb_idx].trim();
            let port = trimmed[usb_idx..].trim();
            if model.is_empty() {
                continue;
            }
            let vendor = detect_vendor_from_strings("", model, port);
            cameras.push(TetherCameraInfo {
                id: format!("gphoto2::{port}"),
                model: model.to_string(),
                manufacturer: vendor.display_name().to_string(),
                vendor,
                transport: TetherTransportKind::GPhoto2,
                connection_label: "USB PTP Tether (gphoto2)".to_string(),
                status: TetherCameraStatus::Ready,
                supports_live_view: true,
                supports_remote_shutter: true,
            });
        }
    }
    cameras
}

pub fn enumerate_gphoto2_cameras() -> Vec<TetherCameraInfo> {
    if !is_gphoto2_available() {
        return Vec::new();
    }
    let Ok(out) = Command::new("gphoto2").arg("--auto-detect").output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_gphoto2_auto_detect_output(&String::from_utf8_lossy(&out.stdout))
}

pub fn gphoto2_port_from_id(camera_id: &str) -> &str {
    camera_id.strip_prefix("gphoto2::").unwrap_or(camera_id)
}

pub fn gphoto2_capture_preview_jpeg(port: &str) -> Result<Option<Vec<u8>>, String> {
    let out = Command::new("gphoto2")
        .args(["--port", port, "--capture-preview", "--stdout"])
        .output()
        .map_err(|e| format!("Failed invoking gphoto2 preview: {e}"))?;

    if !out.status.success() || out.stdout.len() < 16 {
        return Ok(None);
    }
    if out.stdout.starts_with(&[0xFF, 0xD8]) {
        return Ok(Some(out.stdout));
    }
    Ok(None)
}

pub fn gphoto2_trigger_and_download(
    port: &str,
    staging_dir: &Path,
) -> Result<Vec<DownloadedPhoto>, String> {
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Failed creating gphoto2 staging dir: {e}"))?;

    let filename_pattern = staging_dir.join("%f.%C");
    let out = Command::new("gphoto2")
        .args([
            "--port",
            port,
            "--capture-image-and-download",
            "--force-overwrite",
            "--filename",
            &filename_pattern.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("Failed invoking gphoto2 shutter capture: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("gphoto2 capture failed: {}", stderr.trim()));
    }

    collect_and_clear_staging_dir(staging_dir)
}

pub fn gphoto2_poll_camera_events(
    port: &str,
    staging_dir: &Path,
) -> Result<Vec<DownloadedPhoto>, String> {
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Failed creating gphoto2 staging dir: {e}"))?;

    let filename_pattern = staging_dir.join("%f.%C");
    let _ = Command::new("gphoto2")
        .args([
            "--port",
            port,
            "--wait-event-and-download=120ms",
            "--force-overwrite",
            "--filename",
            &filename_pattern.to_string_lossy(),
        ])
        .output();

    collect_and_clear_staging_dir(staging_dir)
}

fn collect_and_clear_staging_dir(staging_dir: &Path) -> Result<Vec<DownloadedPhoto>, String> {
    let mut results = Vec::new();
    let Ok(entries) = std::fs::read_dir(staging_dir) else {
        return Ok(results);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("DSC_0001.JPG")
                .to_string();
            if let Ok(bytes) = std::fs::read(&path) {
                let _ = std::fs::remove_file(&path);
                if !bytes.is_empty() {
                    results.push(DownloadedPhoto { file_name, bytes });
                }
            }
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tether::types::TetherVendor;

    #[test]
    fn test_parse_gphoto2_auto_detect() {
        let sample = "\
Model                          Port
----------------------------------------------------------
Sony ILCE-7M4                  usb:001,014
Canon EOS R6                   usb:002,003
";
        let list = parse_gphoto2_auto_detect_output(sample);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].model, "Sony ILCE-7M4");
        assert_eq!(list[0].vendor, TetherVendor::Sony);
        assert_eq!(list[0].id, "gphoto2::usb:001,014");
        assert_eq!(list[1].model, "Canon EOS R6");
        assert_eq!(list[1].vendor, TetherVendor::Canon);
    }
}

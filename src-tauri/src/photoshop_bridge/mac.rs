use std::path::Path;
use std::process::Command;

/// Executes an ExtendScript `.jsx` file against whichever Adobe Photoshop version (CS6 through CC)
/// is currently active on macOS via `osascript` + `System Events`, without launching Photoshop if closed.
pub fn run_jsx_macos(jsx_path: &Path) -> Result<String, String> {
    let detect_out = Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to get bundle identifier of (first application process whose name starts with \"Adobe Photoshop\")",
        ])
        .output()
        .map_err(|e| format!("Failed running osascript process check: {e}"))?;

    if !detect_out.status.success() {
        return Err(
            "Adobe Photoshop is not running. Launch Photoshop to sync canvas, or use ChromaBridge in Standalone mode."
                .to_string(),
        );
    }

    let bundle_id = String::from_utf8_lossy(&detect_out.stdout).trim().to_string();
    if bundle_id.is_empty() {
        return Err("Adobe Photoshop is not currently active.".to_string());
    }

    let posix_jsx = jsx_path.to_string_lossy().replace('"', "\\\"");
    let script = format!(
        "tell application id \"{}\" to do javascript file (POSIX file \"{}\")",
        bundle_id, posix_jsx
    );

    let exec_out = Command::new("osascript")
        .arg("-e")
        .arg(&script)
        .output()
        .map_err(|e| format!("Failed executing Photoshop AppleScript bridge: {e}"))?;

    if !exec_out.status.success() {
        let stderr = String::from_utf8_lossy(&exec_out.stderr).trim().to_string();
        return Err(format!(
            "Photoshop AppleScript error (check macOS Automation permission or open modal dialogs): {stderr}"
        ));
    }

    Ok(String::from_utf8_lossy(&exec_out.stdout).trim().to_string())
}

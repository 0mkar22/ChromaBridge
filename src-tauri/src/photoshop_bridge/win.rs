use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use uuid::Uuid;

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Checks if `Photoshop.exe` is currently running without launching Photoshop.
pub fn is_photoshop_process_running() -> bool {
    let output = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Photoshop.exe", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            stdout.contains("photoshop.exe")
        }
        Err(_) => false,
    }
}

/// Executes an ExtendScript `.jsx` file against the active `Photoshop.Application` COM object
/// via `cscript.exe //NoLogo` with `CREATE_NO_WINDOW` (zero console flash, ~25ms overhead, works on all PS CS6–CC).
pub fn run_jsx_windows(jsx_path: &Path) -> Result<String, String> {
    if !is_photoshop_process_running() {
        return Err(
            "Adobe Photoshop is not running. Launch Photoshop to sync canvas, or use ChromaBridge in Standalone mode."
                .to_string(),
        );
    }

    let escaped_jsx = jsx_path.to_string_lossy().replace('"', "\"\"");
    // Use GetObject(, "Photoshop.Application") first so we attach to the active running instance;
    // fall back to CreateObject only because we already verified Photoshop.exe is running (handles UAC/ROTs cleanly).
    let vbs_source = format!(
        concat!(
            "Option Explicit\r\n",
            "On Error Resume Next\r\n",
            "Dim psApp, result\r\n",
            "Set psApp = GetObject(, \"Photoshop.Application\")\r\n",
            "If Err.Number <> 0 Or (psApp Is Nothing) Then\r\n",
            "    Err.Clear\r\n",
            "    Set psApp = CreateObject(\"Photoshop.Application\")\r\n",
            "End If\r\n",
            "If Err.Number <> 0 Or (psApp Is Nothing) Then\r\n",
            "    WScript.StdErr.WriteLine \"COM_CONNECT_ERROR: \" & Err.Description\r\n",
            "    WScript.Quit 2\r\n",
            "End If\r\n",
            "result = psApp.DoJavaScriptFile(\"{}\")\r\n",
            "If Err.Number <> 0 Then\r\n",
            "    WScript.StdErr.WriteLine \"JSX_COM_ERROR: \" & Err.Description\r\n",
            "    WScript.Quit 3\r\n",
            "End If\r\n",
            "WScript.StdOut.WriteLine CStr(result)\r\n"
        ),
        escaped_jsx
    );

    let temp_dir = std::env::temp_dir().join("chromabridge_ps_bridge");
    let _ = std::fs::create_dir_all(&temp_dir);
    let vbs_path = temp_dir.join(format!("cb_bridge_{}.vbs", Uuid::new_v4()));
    std::fs::write(&vbs_path, vbs_source)
        .map_err(|e| format!("Failed writing temporary VBScript bridge: {e}"))?;

    let output = Command::new("cscript.exe")
        .arg("//NoLogo")
        .arg(&vbs_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = std::fs::remove_file(&vbs_path);

    let out = output.map_err(|e| format!("Failed invoking cscript.exe COM bridge: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Photoshop COM bridge returned a non-zero exit status (Photoshop may be busy in a modal dialog).".to_string()
        } else {
            format!("Photoshop COM bridge error: {stderr}")
        });
    }

    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

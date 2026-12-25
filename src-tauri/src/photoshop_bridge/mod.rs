#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "windows")]
mod win;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const DETECT_PS_JSX: &str = include_str!("scripts/detect_ps.jsx");
const EXPORT_PROXY_JSX: &str = include_str!("scripts/export_proxy.jsx");
const APPLY_GRADE_JSX: &str = include_str!("scripts/apply_grade.jsx");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoshopStatus {
    pub running: bool,
    pub version: Option<String>,
    pub app_name: Option<String>,
    pub has_document: bool,
    pub doc_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub color_mode: Option<String>,
    pub bit_depth: Option<String>,
    pub is_saved: Option<bool>,
}

impl PhotoshopStatus {
    pub fn offline() -> Self {
        Self {
            running: false,
            version: None,
            app_name: None,
            has_document: false,
            doc_name: None,
            width: None,
            height: None,
            color_mode: None,
            bit_depth: None,
            is_saved: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedProxyInfo {
    pub doc_name: String,
    pub width: u32,
    pub height: u32,
    pub color_mode: String,
    pub bit_depth: String,
    pub is_saved: bool,
    pub proxy_path: String,
    pub ps_version: String,
}

#[derive(Clone, Debug, Default)]
pub struct FallbackNativeParams {
    pub shadow_rgb: [i32; 3],
    pub mid_rgb: [i32; 3],
    pub high_rgb: [i32; 3],
    pub curve_shadow_out: i32,
    pub curve_high_out: i32,
    pub vibrance: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub applied_method: String,
    pub group_name: String,
    pub cube_path: String,
    pub warnings: Vec<String>,
}

fn bridge_temp_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("chromabridge_ps_bridge");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating bridge temp dir '{}': {e}", dir.display()))?;
    Ok(dir)
}

fn escape_jsx_path(p: &Path) -> String {
    // ExtendScript `new File(...)` accepts forward slashes cleanly on both Windows and macOS
    p.to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\\\"")
}

fn sanitize_jsx_label(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r' | '\t'))
        .take(64)
        .collect()
}

fn run_platform_jsx(jsx_source: &str, result_file: &Path) -> Result<String, String> {
    let dir = bridge_temp_dir()?;
    let script_path = dir.join(format!("cb_cmd_{}.jsx", Uuid::new_v4()));
    std::fs::write(&script_path, jsx_source)
        .map_err(|e| format!("Failed writing temporary JSX script: {e}"))?;

    let exec_res = execute_jsx_file(&script_path);
    let _ = std::fs::remove_file(&script_path);

    // Prefer UTF-8 result file written by JSX to avoid Windows ANSI stdout mojibake
    if result_file.exists() {
        let content = std::fs::read_to_string(result_file)
            .map_err(|e| format!("Failed reading JSX result file: {e}"))?;
        let _ = std::fs::remove_file(result_file);
        if !content.trim().is_empty() {
            return Ok(content);
        }
    }

    let stdout = exec_res?;
    let _ = std::fs::remove_file(result_file);
    Ok(stdout)
}

fn execute_jsx_file(jsx_path: &Path) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        win::run_jsx_windows(jsx_path)
    }
    #[cfg(target_os = "macos")]
    {
        mac::run_jsx_macos(jsx_path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = jsx_path;
        Err("PHOTOSHOP_NOT_RUNNING: Photoshop bridge is supported on Windows and macOS.".to_string())
    }
}

pub fn detect_photoshop() -> PhotoshopStatus {
    let Ok(dir) = bridge_temp_dir() else {
        return PhotoshopStatus::offline();
    };
    let result_path = dir.join(format!("cb_detect_{}.json", Uuid::new_v4()));
    let jsx = DETECT_PS_JSX.replace("__RESULT_PATH__", &escape_jsx_path(&result_path));

    let Ok(raw_json) = run_platform_jsx(&jsx, &result_path) else {
        return PhotoshopStatus::offline();
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json.trim()) else {
        return PhotoshopStatus::offline();
    };

    if !val["ok"].as_bool().unwrap_or(false) {
        return PhotoshopStatus::offline();
    }

    let has_doc = val["hasDocument"].as_bool().unwrap_or(false);
    PhotoshopStatus {
        running: true,
        version: val["version"].as_str().map(|s| s.to_string()),
        app_name: val["appName"].as_str().map(|s| s.to_string()),
        has_document: has_doc,
        doc_name: val["docName"].as_str().map(|s| s.to_string()),
        width: val["width"].as_u64().map(|v| v as u32),
        height: val["height"].as_u64().map(|v| v as u32),
        color_mode: val["colorMode"].as_str().map(|s| s.to_string()),
        bit_depth: val["bitDepth"].as_str().map(|s| s.to_string()),
        is_saved: val["isSaved"].as_bool(),
    }
}

pub fn export_active_canvas_proxy(max_edge: u32) -> Result<ExportedProxyInfo, String> {
    let dir = bridge_temp_dir()?;
    let proxy_path = dir.join(format!("cb_proxy_{}.jpg", Uuid::new_v4()));
    let result_path = dir.join(format!("cb_export_res_{}.json", Uuid::new_v4()));

    let jsx = EXPORT_PROXY_JSX
        .replace("__PROXY_PATH__", &escape_jsx_path(&proxy_path))
        .replace("__RESULT_PATH__", &escape_jsx_path(&result_path))
        .replace("__MAX_EDGE__", &max_edge.to_string());

    let raw_json = run_platform_jsx(&jsx, &result_path)?;
    let val: serde_json::Value = serde_json::from_str(raw_json.trim())
        .map_err(|e| format!("Invalid response from Photoshop bridge: {e} ({raw_json})"))?;

    if !val["ok"].as_bool().unwrap_or(false) {
        let msg = val["error"]
            .as_str()
            .unwrap_or("Photoshop failed to export active document proxy.");
        return Err(msg.to_string());
    }

    Ok(ExportedProxyInfo {
        doc_name: val["docName"].as_str().unwrap_or("Untitled").to_string(),
        width: val["width"].as_u64().unwrap_or(0) as u32,
        height: val["height"].as_u64().unwrap_or(0) as u32,
        color_mode: val["colorMode"].as_str().unwrap_or("DocumentMode.RGB").to_string(),
        bit_depth: val["bitDepth"].as_str().unwrap_or("BitsPerChannelType.EIGHT").to_string(),
        is_saved: val["isSaved"].as_bool().unwrap_or(false),
        proxy_path: proxy_path.to_string_lossy().to_string(),
        ps_version: val["psVersion"].as_str().unwrap_or("").to_string(),
    })
}

pub fn apply_grade_to_photoshop(
    cube_path: &Path,
    grade_name: &str,
    intensity_pct: f32,
    sharpness_pct: f32,
    include_native_layers: bool,
    fallback: &FallbackNativeParams,
) -> Result<ApplyResult, String> {
    let dir = bridge_temp_dir()?;
    let result_path = dir.join(format!("cb_apply_res_{}.json", Uuid::new_v4()));
    let clean_name = sanitize_jsx_label(grade_name);

    let jsx = APPLY_GRADE_JSX
        .replace("__CUBE_PATH__", &escape_jsx_path(cube_path))
        .replace("__RESULT_PATH__", &escape_jsx_path(&result_path))
        .replace("__GRADE_NAME__", if clean_name.is_empty() { "Grade" } else { &clean_name })
        .replace("__INTENSITY_PCT__", &format!("{:.0}", intensity_pct.clamp(0.0, 100.0)))
        .replace("__SHARPNESS_PCT__", &format!("{:.0}", sharpness_pct.clamp(0.0, 100.0)))
        .replace("__INCLUDE_NATIVE__", if include_native_layers { "true" } else { "false" })
        .replace("__FALLBACK_SHADOW_R__", &fallback.shadow_rgb[0].to_string())
        .replace("__FALLBACK_SHADOW_G__", &fallback.shadow_rgb[1].to_string())
        .replace("__FALLBACK_SHADOW_B__", &fallback.shadow_rgb[2].to_string())
        .replace("__FALLBACK_MID_R__", &fallback.mid_rgb[0].to_string())
        .replace("__FALLBACK_MID_G__", &fallback.mid_rgb[1].to_string())
        .replace("__FALLBACK_MID_B__", &fallback.mid_rgb[2].to_string())
        .replace("__FALLBACK_HIGH_R__", &fallback.high_rgb[0].to_string())
        .replace("__FALLBACK_HIGH_G__", &fallback.high_rgb[1].to_string())
        .replace("__FALLBACK_HIGH_B__", &fallback.high_rgb[2].to_string())
        .replace("__FALLBACK_CURVE_SHADOW__", &fallback.curve_shadow_out.to_string())
        .replace("__FALLBACK_CURVE_HIGH__", &fallback.curve_high_out.to_string())
        .replace("__FALLBACK_VIBRANCE__", &fallback.vibrance.to_string());

    let raw_json = run_platform_jsx(&jsx, &result_path)?;
    let val: serde_json::Value = serde_json::from_str(raw_json.trim())
        .map_err(|e| format!("Invalid response from Photoshop bridge: {e} ({raw_json})"))?;

    if !val["ok"].as_bool().unwrap_or(false) {
        let msg = val["error"]
            .as_str()
            .unwrap_or("Photoshop failed to apply ChromaBridge grade.");
        return Err(msg.to_string());
    }

    let warnings = val["warnings"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    Ok(ApplyResult {
        applied_method: val["appliedMethod"].as_str().unwrap_or("lut_3d").to_string(),
        group_name: val["groupName"]
            .as_str()
            .unwrap_or("ChromaBridge - Grade")
            .to_string(),
        cube_path: cube_path.to_string_lossy().to_string(),
        warnings,
    })
}

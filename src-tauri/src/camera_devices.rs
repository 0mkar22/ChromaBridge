use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbCameraDevice {
    pub friendly_name: String,
    pub device_class: String,
    pub instance_id: String,
    /// True when detected as a USB/PTP/WPD photo camera rather than an active UVC video stream device
    pub is_usb_still_hint: bool,
}

const KNOWN_CAMERA_KEYWORDS: &[&str] = &[
    "canon",
    "eos",
    "powershot",
    "nikon",
    "dsc",
    "sony",
    "ilce",
    "zv-",
    "alpha",
    "fujifilm",
    "fuji",
    "x-t",
    "x-s",
    "x-h",
    "gfx",
    "panasonic",
    "lumix",
    "olympus",
    "om system",
    "om-",
    "leica",
    "hasselblad",
    "pentax",
    "ricoh",
    "sigma",
    "gopro",
    "dji",
    "insta360",
    "blackmagic",
    "elgato",
    "cam link",
    "capture",
    "ptp",
    "camera",
    "webcam",
];

const EXCLUDED_DEVICE_KEYWORDS: &[&str] = &[
    "scanner",
    "scanjet",
    "perfection",
    "fax",
    "printer",
    "laserjet",
    "deskjet",
    "officejet",
    "pixma ts",
    "pixma mg",
    "wan miniport",
    "portable ssd",
    "flash drive",
];

fn looks_like_excluded_non_camera(name_lower: &str) -> bool {
    EXCLUDED_DEVICE_KEYWORDS
        .iter()
        .any(|kw| name_lower.contains(kw))
}

fn looks_like_camera_name(name_lower: &str) -> bool {
    if looks_like_excluded_non_camera(name_lower) {
        return false;
    }
    KNOWN_CAMERA_KEYWORDS
        .iter()
        .any(|kw| name_lower.contains(kw))
}

pub fn list_os_usb_cameras() -> Result<Vec<UsbCameraDevice>, String> {
    #[cfg(target_os = "windows")]
    {
        list_usb_cameras_windows()
    }
    #[cfg(target_os = "macos")]
    {
        list_usb_cameras_macos()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Ok(Vec::new())
    }
}

#[cfg(target_os = "windows")]
fn list_usb_cameras_windows() -> Result<Vec<UsbCameraDevice>, String> {
    let ps_cmd = "Get-PnpDevice -Class Camera,Image,WPD -Status OK -ErrorAction SilentlyContinue | Select-Object FriendlyName, Class, InstanceId | ConvertTo-Json -Compress";
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed querying Windows camera devices: {e}"))?;

    if !out.status.success() {
        return Ok(Vec::new());
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_windows_pnp_cameras_json(&stdout))
}

#[cfg(target_os = "macos")]
fn list_usb_cameras_macos() -> Result<Vec<UsbCameraDevice>, String> {
    let out = Command::new("system_profiler")
        .args(["SPCameraDataType", "SPUSBDataType", "-json"])
        .output()
        .map_err(|e| format!("Failed querying macOS camera devices: {e}"))?;

    if !out.status.success() {
        return Ok(Vec::new());
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_macos_system_profiler_json(&stdout))
}

/// Parses Windows `Get-PnpDevice -Class Camera,Image,WPD` JSON output into de-duplicated camera entries.
pub fn parse_windows_pnp_cameras_json(raw: &str) -> Vec<UsbCameraDevice> {
    let trimmed = raw.trim();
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

    // First pass: record names that already have a UVC `Camera` class endpoint
    let mut uvc_names_lower: HashSet<String> = HashSet::new();
    for obj in &items {
        let class = obj["Class"].as_str().unwrap_or("").trim();
        let name = obj["FriendlyName"].as_str().unwrap_or("").trim();
        if class.eq_ignore_ascii_case("Camera") && !name.is_empty() {
            uvc_names_lower.insert(name.to_ascii_lowercase());
        }
    }

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut results = Vec::new();

    for obj in items {
        let name = obj["FriendlyName"].as_str().unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let name_lower = name.to_ascii_lowercase();
        if looks_like_excluded_non_camera(&name_lower) {
            continue;
        }

        let class = obj["Class"].as_str().unwrap_or("Camera").trim();
        let instance_id = obj["InstanceId"].as_str().unwrap_or("").trim();

        let is_camera_class = class.eq_ignore_ascii_case("Camera");
        let is_wpd_or_image =
            class.eq_ignore_ascii_case("WPD") || class.eq_ignore_ascii_case("Image");

        if !is_camera_class && !(is_wpd_or_image && looks_like_camera_name(&name_lower)) {
            continue;
        }

        // If a camera exposes BOTH a `Camera` UVC node and a `WPD` node with the same friendly name, keep the UVC node
        if is_wpd_or_image && uvc_names_lower.contains(&name_lower) {
            continue;
        }

        let dedup_key = format!("{}::{}", class.to_ascii_lowercase(), name_lower);
        if !seen_keys.insert(dedup_key) {
            continue;
        }

        results.push(UsbCameraDevice {
            friendly_name: name.to_string(),
            device_class: class.to_string(),
            instance_id: instance_id.to_string(),
            is_usb_still_hint: !is_camera_class,
        });
    }

    results
}

/// Parses macOS `system_profiler SPCameraDataType SPUSBDataType -json` output.
pub fn parse_macos_system_profiler_json(raw: &str) -> Vec<UsbCameraDevice> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(root) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };

    let mut results = Vec::new();
    let mut uvc_names_lower: HashSet<String> = HashSet::new();

    if let Some(cam_arr) = root["SPCameraDataType"].as_array() {
        for cam in cam_arr {
            let name = cam["_name"].as_str().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            let model_id = cam["spcamera_model-id"]
                .as_str()
                .or_else(|| cam["spcamera_unique-id"].as_str())
                .unwrap_or("")
                .to_string();
            uvc_names_lower.insert(name.to_ascii_lowercase());
            results.push(UsbCameraDevice {
                friendly_name: name.to_string(),
                device_class: "SPCamera".to_string(),
                instance_id: model_id,
                is_usb_still_hint: false,
            });
        }
    }

    let mut seen_usb_lower: HashSet<String> = uvc_names_lower.clone();
    if let Some(usb_buses) = root["SPUSBDataType"].as_array() {
        for bus in usb_buses {
            collect_macos_usb_tree_cameras(bus, &uvc_names_lower, &mut seen_usb_lower, &mut results);
        }
    }

    results
}

fn collect_macos_usb_tree_cameras(
    node: &serde_json::Value,
    uvc_names_lower: &HashSet<String>,
    seen_lower: &mut HashSet<String>,
    results: &mut Vec<UsbCameraDevice>,
) {
    let raw_name = node["_name"].as_str().unwrap_or("").trim();
    let manufacturer = node["manufacturer"].as_str().unwrap_or("").trim();

    if !raw_name.is_empty() {
        let display_name = if !manufacturer.is_empty()
            && !raw_name
                .to_ascii_lowercase()
                .contains(&manufacturer.to_ascii_lowercase())
            && !manufacturer.eq_ignore_ascii_case("apple inc.")
        {
            format!("{manufacturer} {raw_name}")
        } else {
            raw_name.to_string()
        };

        let lower = display_name.to_ascii_lowercase();
        let matches_uvc = uvc_names_lower
            .iter()
            .any(|u| u.contains(&lower) || lower.contains(u));

        if !matches_uvc && looks_like_camera_name(&lower) && seen_lower.insert(lower) {
            let loc_id = node["location_id"]
                .as_str()
                .or_else(|| node["product_id"].as_str())
                .unwrap_or("")
                .to_string();
            results.push(UsbCameraDevice {
                friendly_name: display_name,
                device_class: "USB".to_string(),
                instance_id: loc_id,
                is_usb_still_hint: true,
            });
        }
    }

    if let Some(children) = node["_items"].as_array() {
        for child in children {
            collect_macos_usb_tree_cameras(child, uvc_names_lower, seen_lower, results);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_windows_pnp_cameras_filters_scanners_and_flags_ptp() {
        let sample = r#"[
            {"FriendlyName":"Integrated Webcam","Class":"Camera","InstanceId":"USB\\VID_0C45&PID_6723"},
            {"FriendlyName":"Cam Link 4K","Class":"Camera","InstanceId":"USB\\VID_0FD9&PID_0066"},
            {"FriendlyName":"Canon EOS R6 Mark II","Class":"WPD","InstanceId":"USB\\VID_04A9&PID_3302"},
            {"FriendlyName":"EPSON Perfection V600 Photo Scanner","Class":"Image","InstanceId":"USB\\VID_04B8&PID_013A"},
            {"FriendlyName":"SanDisk Portable SSD","Class":"WPD","InstanceId":"USB\\VID_0781&PID_5583"}
        ]"#;

        let parsed = parse_windows_pnp_cameras_json(sample);
        assert_eq!(parsed.len(), 3);

        assert_eq!(parsed[0].friendly_name, "Integrated Webcam");
        assert!(!parsed[0].is_usb_still_hint);

        assert_eq!(parsed[1].friendly_name, "Cam Link 4K");
        assert!(!parsed[1].is_usb_still_hint);

        assert_eq!(parsed[2].friendly_name, "Canon EOS R6 Mark II");
        assert!(parsed[2].is_usb_still_hint);
    }

    #[test]
    fn test_parse_macos_system_profiler_merges_uvc_and_nested_usb_ptp() {
        let sample = r#"{
            "SPCameraDataType": [
                {
                    "_name": "FaceTime HD Camera",
                    "spcamera_model-id": "UVC Camera VendorID_1452"
                }
            ],
            "SPUSBDataType": [
                {
                    "_name": "USB31Bus",
                    "_items": [
                        {
                            "_name": "USB3.0 Hub",
                            "_items": [
                                {
                                    "_name": "ILCE-7M4",
                                    "manufacturer": "Sony",
                                    "location_id": "0x02110000"
                                },
                                {
                                    "_name": "FaceTime HD Camera",
                                    "manufacturer": "Apple Inc."
                                }
                            ]
                        }
                    ]
                }
            ]
        }"#;

        let parsed = parse_macos_system_profiler_json(sample);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].friendly_name, "FaceTime HD Camera");
        assert!(!parsed[0].is_usb_still_hint);
        assert_eq!(parsed[1].friendly_name, "Sony ILCE-7M4");
        assert!(parsed[1].is_usb_still_hint);
    }
}

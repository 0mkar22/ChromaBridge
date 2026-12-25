use crate::tether::types::{
    detect_vendor_from_strings, PtpResponse, PtpTransport, TetherCameraInfo, TetherCameraStatus,
    TetherTransportKind, TetherVendor,
};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceManager, IPortableDevicePropVariantCollection,
    IPortableDeviceValues, PortableDevice, PortableDeviceManager,
    PortableDevicePropVariantCollection, PortableDeviceValues, WPD_CLIENT_DESIRED_ACCESS,
    WPD_CLIENT_MAJOR_VERSION, WPD_CLIENT_MINOR_VERSION, WPD_CLIENT_NAME, WPD_CLIENT_REVISION,
    WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE, WPD_COMMAND_MTP_EXT_READ_DATA,
    WPD_COMMAND_MTP_EXT_WRITE_DATA, WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
    WPD_PROPERTY_COMMON_COMMAND_ID, WPD_PROPERTY_COMMON_HRESULT,
    WPD_PROPERTY_MTP_EXT_OPERATION_CODE, WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
    WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE, WPD_PROPERTY_MTP_EXT_RESPONSE_CODE,
    WPD_PROPERTY_MTP_EXT_RESPONSE_PARAMS, WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT,
    WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE, WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Variant::{VT_UI4, VT_UI8};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
const GENERIC_WRITE_ACCESS: u32 = 0x4000_0000;
const RPC_E_CHANGED_MODE_HR: i32 = 0x8001_0106u32 as i32;

/// RAII COM apartment guard ensuring `CoUninitialize` runs if this thread initialized COM.
pub struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    pub fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr.0 == RPC_E_CHANGED_MODE_HR {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("Failed initializing Windows COM apartment: {hr:?}"))
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

unsafe fn pwstr_to_string_and_free(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr.0, len);
    let s = String::from_utf16_lossy(slice);
    CoTaskMemFree(Some(ptr.0 as *const _));
    s
}

fn read_wpd_manager_string<F>(mut f: F) -> String
where
    F: FnMut(PWSTR, *mut u32) -> windows::core::Result<()>,
{
    let mut cch = 0u32;
    if f(PWSTR::null(), &mut cch).is_err() || cch == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; cch as usize + 1];
    if f(PWSTR(buf.as_mut_ptr()), &mut cch).is_err() {
        return String::new();
    }
    let nul_pos = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string()
}

fn is_likely_camera_wpd_entry(
    vendor: TetherVendor,
    manufacturer: &str,
    friendly_name: &str,
    description: &str,
) -> bool {
    let combined = format!(
        "{} {} {}",
        manufacturer.to_ascii_lowercase(),
        friendly_name.to_ascii_lowercase(),
        description.to_ascii_lowercase()
    );
    let excluded = [
        "portable ssd",
        "flash drive",
        "galaxy ",
        "iphone",
        "ipad",
        "pixel ",
        "scanner",
        "printer",
        "walkman",
    ];
    if excluded.iter().any(|kw| combined.contains(kw)) {
        return false;
    }

    if vendor != TetherVendor::GenericPtp {
        return true;
    }

    let camera_hints = [
        "camera",
        "ptp",
        "mtp",
        "eos",
        "ilce",
        "zv-",
        "dsc",
        "powershot",
        "lumix",
        "om-",
        "olympus",
        "leica",
        "hasselblad",
        "pentax",
        "ricoh",
        "sigma",
    ];
    camera_hints.iter().any(|kw| combined.contains(kw))
}

/// Checks if known vendor tethering software is currently running and likely holding the USB PTP port.
fn detect_competing_tether_app(vendor: TetherVendor) -> Option<String> {
    let targets: &[(&str, &str)] = match vendor {
        TetherVendor::Sony => &[
            ("Remote.exe", "Sony Imaging Edge Remote"),
            ("RemoteCli.exe", "Sony Remote CLI"),
        ],
        TetherVendor::Canon => &[
            ("EOS Utility.exe", "Canon EOS Utility"),
            ("EOSUC.exe", "Canon EOS Utility"),
        ],
        TetherVendor::Nikon => &[
            ("NXTether.exe", "Nikon NX Tether"),
            ("CameraControlPro2.exe", "Nikon Camera Control Pro"),
        ],
        _ => &[],
    };
    if targets.is_empty() {
        return None;
    }

    let out = Command::new("tasklist.exe")
        .args(["/NH", "/FO", "CSV"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
    for (exe, friendly) in targets {
        if text.contains(&exe.to_ascii_lowercase()) {
            return Some((*friendly).to_string());
        }
    }
    None
}

/// Detects cameras plugged in via USB Mass Storage (`MSC` / `USBSTOR`) mode instead of `PC Remote` / `PTP` mode.
fn detect_usb_mass_storage_cameras(
    already_found_vendors: &HashSet<TetherVendor>,
) -> Vec<TetherCameraInfo> {
    let ps_cmd = "Get-PnpDevice -Class DiskDrive -Status OK -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -match 'USBSTOR' } | Select-Object FriendlyName, InstanceId | ConvertTo-Json -Compress";
    let Ok(out) = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let raw = String::from_utf8_lossy(&out.stdout);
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

    let mut warnings = Vec::new();
    for obj in items {
        let name = obj["FriendlyName"].as_str().unwrap_or("").trim();
        let inst = obj["InstanceId"].as_str().unwrap_or("").trim();
        let lower = format!("{} {}", name.to_ascii_lowercase(), inst.to_ascii_lowercase());
        let is_cam_msc = (lower.contains("sony")
            && (lower.contains("dsc") || lower.contains("ilce") || lower.contains("cam")))
            || lower.contains("canon")
            || lower.contains("nikon")
            || lower.contains("fujifilm")
            || lower.contains("lumix");
        if !is_cam_msc {
            continue;
        }
        let vendor = detect_vendor_from_strings("", name, inst);
        if already_found_vendors.contains(&vendor) {
            continue;
        }
        let hint = match vendor {
            TetherVendor::Sony => "Camera is in USB Mass Storage mode. On the camera menu, set USB Connection Mode to 'PC Remote' (or Network → PC Remote Function → ON).".to_string(),
            _ => "Camera is in USB Mass Storage mode. Switch the camera's USB menu to 'PTP / MTP' or 'PC Tether / PC Control'.".to_string(),
        };
        warnings.push(TetherCameraInfo {
            id: format!("msc::{inst}"),
            model: name.replace("USB Device", "").trim().to_string(),
            manufacturer: vendor.display_name().to_string(),
            vendor,
            transport: TetherTransportKind::MassStorageWarning,
            connection_label: "USB Mass Storage (Switch Mode)".to_string(),
            status: TetherCameraStatus::MassStorageMode { hint },
            supports_live_view: false,
            supports_remote_shutter: false,
        });
    }
    warnings
}

/// Enumerates connected Windows WPD / PTP cameras without opening a PTP session (preventing camera LCD flicker during 2s polling).
pub fn enumerate_wpd_cameras(
    active_connected_id: Option<&str>,
) -> Result<Vec<TetherCameraInfo>, String> {
    let _com = ComApartmentGuard::init()?;

    let mgr: IPortableDeviceManager = unsafe {
        CoCreateInstance(&PortableDeviceManager, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("Failed creating Windows PortableDeviceManager: {e}"))?
    };

    let _ = unsafe { mgr.RefreshDeviceList() };

    let mut count = 0u32;
    unsafe {
        let _ = mgr.GetDevices(std::ptr::null_mut(), &mut count);
    }

    let mut cameras = Vec::new();
    let mut found_vendors = HashSet::new();

    if count > 0 {
        let mut raw_ids = vec![PWSTR::null(); count as usize];
        let fetch_res = unsafe { mgr.GetDevices(raw_ids.as_mut_ptr(), &mut count) };
        if fetch_res.is_ok() {
            let device_ids: Vec<String> = raw_ids
                .into_iter()
                .take(count as usize)
                .map(|pw| unsafe { pwstr_to_string_and_free(pw) })
                .filter(|s| !s.is_empty())
                .collect();

            for dev_id in device_ids {
                let id_hstr = HSTRING::from(&dev_id);
                let id_pcwstr = PCWSTR(id_hstr.as_ptr());

                let friendly = read_wpd_manager_string(|buf, cch| unsafe {
                    mgr.GetDeviceFriendlyName(id_pcwstr, buf, cch)
                });
                let desc = read_wpd_manager_string(|buf, cch| unsafe {
                    mgr.GetDeviceDescription(id_pcwstr, buf, cch)
                });
                let manufacturer = read_wpd_manager_string(|buf, cch| unsafe {
                    mgr.GetDeviceManufacturer(id_pcwstr, buf, cch)
                });

                let vendor = detect_vendor_from_strings(
                    &manufacturer,
                    if !desc.is_empty() { &desc } else { &friendly },
                    &dev_id,
                );

                if !is_likely_camera_wpd_entry(vendor, &manufacturer, &friendly, &desc) {
                    continue;
                }

                let model = if !desc.is_empty()
                    && !desc.eq_ignore_ascii_case("mtp usb device")
                    && !desc.eq_ignore_ascii_case("usb ptp camera")
                {
                    desc
                } else if !friendly.is_empty() {
                    friendly
                } else {
                    format!("{} USB Camera", vendor.display_name())
                };

                let clean_mfg = if manufacturer.is_empty() {
                    vendor.display_name().to_string()
                } else {
                    manufacturer
                };

                let is_our_active = active_connected_id
                    .map(|act| act.eq_ignore_ascii_case(&dev_id))
                    .unwrap_or(false);

                let status = if is_our_active {
                    TetherCameraStatus::Ready
                } else if let Some(competing) = detect_competing_tether_app(vendor) {
                    TetherCameraStatus::Busy {
                        hint: format!("Busy — close {competing} before connecting"),
                    }
                } else {
                    TetherCameraStatus::Ready
                };

                found_vendors.insert(vendor);
                cameras.push(TetherCameraInfo {
                    id: dev_id,
                    model,
                    manufacturer: clean_mfg,
                    vendor,
                    transport: TetherTransportKind::WindowsWpdPtp,
                    connection_label: "USB PTP Tether".to_string(),
                    status,
                    supports_live_view: vendor.supports_wpd_live_view(),
                    supports_remote_shutter: true,
                });
            }
        }
    }

    cameras.extend(detect_usb_mass_storage_cameras(&found_vendors));

    Ok(cameras)
}

/// Active raw MTP/PTP transport over Windows Portable Devices (`IPortableDevice`).
/// Created and used exclusively on the dedicated USB tether worker thread.
pub struct WpdPtpTransport {
    _com: ComApartmentGuard,
    device: IPortableDevice,
    scratch_read_buf: Vec<u8>,
    closed: bool,
}

unsafe impl Send for WpdPtpTransport {}

impl WpdPtpTransport {
    pub fn open(device_id: &str) -> Result<Self, String> {
        let com = ComApartmentGuard::init()?;

        let device: IPortableDevice = unsafe {
            CoCreateInstance(&PortableDevice, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Failed creating IPortableDevice: {e}"))?
        };

        let client_info: IPortableDeviceValues = unsafe {
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Failed creating IPortableDeviceValues: {e}"))?
        };

        unsafe {
            let name = HSTRING::from("ChromaBridge");
            let _ = client_info.SetStringValue(&WPD_CLIENT_NAME, &name);
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 1);
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 0);
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0);
            let _ = client_info.SetUnsignedIntegerValue(
                &WPD_CLIENT_DESIRED_ACCESS,
                GENERIC_READ_ACCESS | GENERIC_WRITE_ACCESS,
            );
        }

        let dev_hstr = HSTRING::from(device_id);
        if let Err(err) = unsafe { device.Open(&dev_hstr, &client_info) } {
            let code = err.code().0 as u32;
            if matches!(code, 0x8007_00AA | 0x8007_0020 | 0x802A_0005 | 0x8007_0005) {
                return Err(
                    "Camera is busy or locked by another application. Close Sony Imaging Edge, Canon EOS Utility, Nikon NX Tether, or Windows Photos and click Retry."
                        .to_string(),
                );
            }
            return Err(format!(
                "Failed opening USB PTP session on camera (0x{code:08X}): {err}"
            ));
        }

        Ok(Self {
            _com: com,
            device,
            scratch_read_buf: vec![0u8; 262_144],
            closed: false,
        })
    }

    fn build_params_collection(
        params: &[u32],
    ) -> Result<IPortableDevicePropVariantCollection, String> {
        let coll: IPortableDevicePropVariantCollection = unsafe {
            CoCreateInstance(
                &PortableDevicePropVariantCollection,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .map_err(|e| format!("Failed creating PropVariantCollection: {e}"))?
        };

        for &val in params {
            let mut pv = PROPVARIANT::default();
            unsafe {
                (*pv.Anonymous.Anonymous).vt = VT_UI4;
                (*pv.Anonymous.Anonymous).Anonymous.ulVal = val;
                coll.Add(&pv as *const PROPVARIANT)
                    .map_err(|e| format!("Failed adding PTP operation parameter: {e}"))?;
            }
        }
        Ok(coll)
    }

    fn extract_response_params(values: &IPortableDeviceValues) -> Vec<u32> {
        let Ok(coll) = (unsafe {
            values.GetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_PARAMS)
        }) else {
            return Vec::new();
        };

        let mut count = 0u32;
        if unsafe { coll.GetCount(&mut count as *mut u32 as *const u32) }.is_err() {
            return Vec::new();
        }

        let mut out = Vec::with_capacity(count.min(8) as usize);
        for i in 0..count.min(16) {
            let mut pv = PROPVARIANT::default();
            if unsafe { coll.GetAt(i, &mut pv as *mut PROPVARIANT as *const PROPVARIANT) }.is_ok()
            {
                unsafe {
                    let vt = (*pv.Anonymous.Anonymous).vt;
                    if vt == VT_UI4 {
                        out.push((*pv.Anonymous.Anonymous).Anonymous.ulVal);
                    } else if vt == VT_UI8 {
                        out.push((*pv.Anonymous.Anonymous).Anonymous.uhVal as u32);
                    }
                }
            }
        }
        out
    }

    fn common_hresult_code(values: &IPortableDeviceValues) -> Option<u32> {
        if let Ok(hr) = unsafe { values.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT) } {
            if hr.is_err() {
                return Some(hr.0 as u32);
            }
        }
        None
    }

    fn check_common_hresult(values: &IPortableDeviceValues, context: &str) -> Result<(), String> {
        if let Some(code) = Self::common_hresult_code(values) {
            return Err(format!(
                "USB PTP transport error during {context} (0x{code:08X})"
            ));
        }
        Ok(())
    }

    fn new_values() -> Result<IPortableDeviceValues, String> {
        unsafe {
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Failed creating IPortableDeviceValues: {e}"))
        }
    }
}

impl PtpTransport for WpdPtpTransport {
    fn cmd_no_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String> {
        let cmd = Self::new_values()?;
        let param_coll = Self::build_params_collection(params)?;

        unsafe {
            cmd.SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE.fmtid,
            )
            .map_err(|e| e.to_string())?;
            cmd.SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE.pid,
            )
            .map_err(|e| e.to_string())?;
            cmd.SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, opcode as u32)
                .map_err(|e| e.to_string())?;
            cmd.SetIPortableDevicePropVariantCollectionValue(
                &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                &param_coll,
            )
            .map_err(|e| e.to_string())?;
        }

        let res = unsafe {
            self.device
                .SendCommand(0, &cmd)
                .map_err(|e| format!("SendCommand(0x{opcode:04X}) failed: {e}"))?
        };

        // If firmware unexpectedly sent a PTP DATA container (0x8007065D ERROR_DATATYPE_MISMATCH),
        // fall back transparently to a DATA_TO_READ transaction so vendor firmware variants never fail.
        if Self::common_hresult_code(&res) == Some(0x8007_065D) {
            return self.cmd_read_data(opcode, params);
        }

        Self::check_common_hresult(&res, &format!("opcode 0x{opcode:04X}"))?;

        let resp_code = unsafe {
            res.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)
                .unwrap_or(0x2001) as u16
        };
        let resp_params = Self::extract_response_params(&res);

        Ok(PtpResponse {
            code: resp_code,
            params: resp_params,
            data: Vec::new(),
        })
    }

    fn cmd_read_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String> {
        let init_cmd = Self::new_values()?;
        let param_coll = Self::build_params_collection(params)?;
        let dummy_hdr = [0u8; 8];

        unsafe {
            init_cmd
                .SetGuidValue(
                    &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                    &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ.fmtid,
                )
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetUnsignedIntegerValue(
                    &WPD_PROPERTY_COMMON_COMMAND_ID,
                    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ.pid,
                )
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &dummy_hdr)
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, opcode as u32)
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetIPortableDevicePropVariantCollectionValue(
                    &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                    &param_coll,
                )
                .map_err(|e| e.to_string())?;
        }

        let init_res = unsafe {
            self.device
                .SendCommand(0, &init_cmd)
                .map_err(|e| format!("SendCommand(read init 0x{opcode:04X}) failed: {e}"))?
        };
        Self::check_common_hresult(&init_res, &format!("read init 0x{opcode:04X}"))?;

        let ctx_pwstr = unsafe {
            init_res
                .GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT)
                .map_err(|e| format!("Missing MTP transfer context for 0x{opcode:04X}: {e}"))?
        };
        let ctx_str = unsafe { pwstr_to_string_and_free(ctx_pwstr) };
        let ctx_hstr = HSTRING::from(&ctx_str);

        let total_size: u64 = unsafe {
            init_res
                .GetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
                .or_else(|_| {
                    init_res
                        .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
                        .map(|v| v as u64)
                })
                .unwrap_or(0)
        };

        let optimal_chunk: usize = unsafe {
            init_res
                .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE)
                .unwrap_or(262_144)
                .clamp(32_768, 1_048_576) as usize
        };

        if self.scratch_read_buf.len() < optimal_chunk {
            self.scratch_read_buf.resize(optimal_chunk, 0);
        }

        let mut data = Vec::with_capacity((total_size as usize).min(128 * 1024 * 1024));
        let mut read_err: Option<String> = None;

        while (data.len() as u64) < total_size {
            let to_read = (total_size - data.len() as u64).min(optimal_chunk as u64) as usize;
            let read_cmd = Self::new_values()?;
            unsafe {
                let _ = read_cmd.SetGuidValue(
                    &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                    &WPD_COMMAND_MTP_EXT_READ_DATA.fmtid,
                );
                let _ = read_cmd.SetUnsignedIntegerValue(
                    &WPD_PROPERTY_COMMON_COMMAND_ID,
                    WPD_COMMAND_MTP_EXT_READ_DATA.pid,
                );
                let _ =
                    read_cmd.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, &ctx_hstr);
                // Required by Windows WPD UMDF driver (`WpdMtpDr.dll`): supply caller buffer for marshaling
                let _ = read_cmd.SetBufferValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                    &self.scratch_read_buf[..to_read],
                );
                let _ = read_cmd.SetUnsignedIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
                    to_read as u32,
                );
                let _ = read_cmd.SetIPortableDevicePropVariantCollectionValue(
                    &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                    &param_coll,
                );
            }

            let chunk_res = match unsafe { self.device.SendCommand(0, &read_cmd) } {
                Ok(r) => r,
                Err(e) => {
                    read_err = Some(format!("MTP read chunk failed for 0x{opcode:04X}: {e}"));
                    break;
                }
            };

            if let Err(e) = Self::check_common_hresult(&chunk_res, "MTP read chunk") {
                read_err = Some(e);
                break;
            }

            let mut buf_ptr: *mut u8 = std::ptr::null_mut();
            let mut cb_buf: u32 = 0;
            let got_buf = unsafe {
                chunk_res.GetBufferValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                    &mut buf_ptr,
                    &mut cb_buf,
                )
            };
            if got_buf.is_err() {
                break;
            }

            let reported_read = unsafe {
                chunk_res
                    .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ)
                    .unwrap_or(cb_buf)
                    .min(cb_buf)
            };

            if !buf_ptr.is_null() && reported_read > 0 {
                let slice =
                    unsafe { std::slice::from_raw_parts(buf_ptr, reported_read as usize) };
                data.extend_from_slice(slice);
            }
            if !buf_ptr.is_null() {
                unsafe {
                    CoTaskMemFree(Some(buf_ptr as *const _));
                }
            }

            if reported_read == 0 {
                break;
            }
        }

        // Always terminate the MTP data phase so the USB pipe stays clean
        let end_cmd = Self::new_values()?;
        unsafe {
            let _ = end_cmd.SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER.fmtid,
            );
            let _ = end_cmd.SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER.pid,
            );
            let _ = end_cmd.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, &ctx_hstr);
        }

        let end_res = unsafe {
            self.device
                .SendCommand(0, &end_cmd)
                .map_err(|e| format!("MTP end read transfer failed for 0x{opcode:04X}: {e}"))?
        };
        if let Some(err) = read_err {
            return Err(err);
        }
        Self::check_common_hresult(&end_res, &format!("end read 0x{opcode:04X}"))?;

        let resp_code = unsafe {
            end_res
                .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)
                .unwrap_or(0x2001) as u16
        };
        let resp_params = Self::extract_response_params(&end_res);

        Ok(PtpResponse {
            code: resp_code,
            params: resp_params,
            data,
        })
    }

    fn cmd_write_data(
        &mut self,
        opcode: u16,
        params: &[u32],
        payload: &[u8],
    ) -> Result<PtpResponse, String> {
        let init_cmd = Self::new_values()?;
        let param_coll = Self::build_params_collection(params)?;

        unsafe {
            init_cmd
                .SetGuidValue(
                    &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                    &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE.fmtid,
                )
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetUnsignedIntegerValue(
                    &WPD_PROPERTY_COMMON_COMMAND_ID,
                    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE.pid,
                )
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, payload)
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, opcode as u32)
                .map_err(|e| e.to_string())?;
            init_cmd
                .SetIPortableDevicePropVariantCollectionValue(
                    &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                    &param_coll,
                )
                .map_err(|e| e.to_string())?;
            // CRITICAL: WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE is VT_UI8 (ULONGLONG) in WpdMtpExtensions.h!
            // Using SetUnsignedIntegerValue (VT_UI4) causes WpdMtpDr.dll to reject write commands (e.g. Sony 0x9207 shutter).
            init_cmd
                .SetUnsignedLargeIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
                    payload.len() as u64,
                )
                .map_err(|e| e.to_string())?;
        }

        let init_res = unsafe {
            self.device
                .SendCommand(0, &init_cmd)
                .map_err(|e| format!("SendCommand(write init 0x{opcode:04X}) failed: {e}"))?
        };
        Self::check_common_hresult(&init_res, &format!("write init 0x{opcode:04X}"))?;

        let ctx_pwstr = unsafe {
            init_res
                .GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT)
                .map_err(|e| format!("Missing MTP write context for 0x{opcode:04X}: {e}"))?
        };
        let ctx_str = unsafe { pwstr_to_string_and_free(ctx_pwstr) };
        let ctx_hstr = HSTRING::from(&ctx_str);

        let write_cmd = Self::new_values()?;
        unsafe {
            let _ = write_cmd.SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_COMMAND_MTP_EXT_WRITE_DATA.fmtid,
            );
            let _ = write_cmd.SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_WRITE_DATA.pid,
            );
            let _ = write_cmd.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, &ctx_hstr);
            let _ = write_cmd.SetUnsignedIntegerValue(
                &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
                payload.len() as u32,
            );
            let _ = write_cmd.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, payload);
            let _ = write_cmd.SetIPortableDevicePropVariantCollectionValue(
                &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                &param_coll,
            );
        }

        let write_res = unsafe { self.device.SendCommand(0, &write_cmd) };
        let write_check = write_res
            .map_err(|e| format!("MTP write data failed for 0x{opcode:04X}: {e}"))
            .and_then(|r| Self::check_common_hresult(&r, "MTP write data"));

        let end_cmd = Self::new_values()?;
        unsafe {
            let _ = end_cmd.SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER.fmtid,
            );
            let _ = end_cmd.SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER.pid,
            );
            let _ = end_cmd.SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, &ctx_hstr);
        }

        let end_res = unsafe {
            self.device
                .SendCommand(0, &end_cmd)
                .map_err(|e| format!("MTP end write transfer failed for 0x{opcode:04X}: {e}"))?
        };
        write_check?;
        Self::check_common_hresult(&end_res, &format!("end write 0x{opcode:04X}"))?;

        let resp_code = unsafe {
            end_res
                .GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)
                .unwrap_or(0x2001) as u16
        };
        let resp_params = Self::extract_response_params(&end_res);

        Ok(PtpResponse {
            code: resp_code,
            params: resp_params,
            data: Vec::new(),
        })
    }
}

impl Drop for WpdPtpTransport {
    fn drop(&mut self) {
        if !self.closed {
            self.closed = true;
            unsafe {
                let _ = self.device.Close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wpd_propvariant_collection_vt_ui4_roundtrip() {
        let _com = ComApartmentGuard::init().unwrap();
        let coll = WpdPtpTransport::build_params_collection(&[1, 0x012C, 0xFFFF_C002]).unwrap();
        let mut cnt = 0u32;
        unsafe { coll.GetCount(&mut cnt as *mut u32 as *const u32).unwrap() };
        assert_eq!(cnt, 3);
        assert_eq!(unsafe { coll.GetType().unwrap() }, VT_UI4.0);

        let mut pv1 = PROPVARIANT::default();
        unsafe {
            coll.GetAt(1, &mut pv1 as *mut PROPVARIANT as *const PROPVARIANT)
                .unwrap()
        };
        assert_eq!(unsafe { (*pv1.Anonymous.Anonymous).vt }, VT_UI4);
        assert_eq!(
            unsafe { (*pv1.Anonymous.Anonymous).Anonymous.ulVal },
            0x012C
        );
    }
}

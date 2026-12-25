use crate::tether::types::{
    ensure_valid_camera_filename, extract_live_view_jpeg, parse_ptp_object_info_filename_and_size,
    DownloadedPhoto, PtpTransport, TetherVendor, VendorTetherDriver, PTP_OP_GET_DEVICE_PROP_VALUE,
    PTP_OP_GET_OBJECT, PTP_OP_GET_OBJECT_INFO, PTP_OP_SET_DEVICE_PROP_VALUE,
};
use std::time::{Duration, Instant};

const SONY_OP_SDIO_CONNECT: u16 = 0x9201;
const SONY_OP_SDIO_GET_EXT_DEVICE_INFO: u16 = 0x9202;
const SONY_OP_SDIO_SET_EXT_DEVICE_PROP_VALUE: u16 = 0x9205;
const SONY_OP_SDIO_CONTROL_DEVICE: u16 = 0x9207;
const SONY_OP_SDIO_GET_ALL_EXT_DEVICE_PROP_INFO: u16 = 0x9209;

const SONY_PROP_FOCUS_FOUND: u16 = 0xD213;
const SONY_PROP_OBJECT_IN_MEMORY: u16 = 0xD215;
const SONY_PROP_SAVE_DESTINATION: u32 = 0xD222;
const SONY_PROP_PRIORITY_MODE: u32 = 0xD25A;

const SONY_CTRL_HALF_PRESS: u32 = 0xD2C1;
const SONY_CTRL_FULL_PRESS: u32 = 0xD2C2;

const SONY_HANDLE_CAPTURED_IMAGE: u32 = 0xFFFF_C001;
const SONY_HANDLE_LIVE_VIEW_FRAME: u32 = 0xFFFF_C002;

pub struct SonyTetherDriver {
    connected: bool,
    connected_at: Option<Instant>,
    shot_seq: usize,
    fast_test_delays: bool,
}

impl SonyTetherDriver {
    pub fn new() -> Self {
        Self {
            connected: false,
            connected_at: None,
            shot_seq: 0,
            fast_test_delays: false,
        }
    }

    #[cfg(test)]
    pub fn new_for_test() -> Self {
        Self {
            connected: false,
            connected_at: None,
            shot_seq: 0,
            fast_test_delays: true,
        }
    }

    fn set_save_destination(&self, transport: &mut dyn PtpTransport, dest: u16) -> bool {
        let bytes = dest.to_le_bytes();
        if let Ok(r) = transport.cmd_write_data(
            SONY_OP_SDIO_SET_EXT_DEVICE_PROP_VALUE,
            &[SONY_PROP_SAVE_DESTINATION],
            &bytes,
        ) {
            if r.is_ok() {
                return true;
            }
        }
        if let Ok(r) = transport.cmd_write_data(
            PTP_OP_SET_DEVICE_PROP_VALUE,
            &[SONY_PROP_SAVE_DESTINATION],
            &bytes,
        ) {
            if r.is_ok() {
                return true;
            }
        }
        false
    }

    /// Queries Sony's `ObjectInMemory` (`0xD215`) property via `0x9209` (`SDIOGetAllExtDevicePropInfo`)
    /// BEFORE touching `0xFFFFC001` — preventing the Sony firmware crash that occurs if `0xFFFFC001`
    /// is queried while `0xD215 < 0x8000`!
    fn query_object_in_memory_flag(transport: &mut dyn PtpTransport) -> u16 {
        if let Ok(resp) = transport.cmd_read_data(SONY_OP_SDIO_GET_ALL_EXT_DEVICE_PROP_INFO, &[]) {
            if resp.is_ok() && resp.data.len() > 8 {
                if let Some(val) = parse_sony_prop_u16_from_9209(&resp.data, SONY_PROP_OBJECT_IN_MEMORY) {
                    return val;
                }
            }
        }
        // Fallback to standard GetDevicePropValue(0xD215) if 0x9209 was empty or omitted 0xD215
        if let Ok(resp) =
            transport.cmd_read_data(PTP_OP_GET_DEVICE_PROP_VALUE, &[SONY_PROP_OBJECT_IN_MEMORY as u32])
        {
            if resp.is_ok() && resp.data.len() >= 2 {
                return u16::from_le_bytes([resp.data[0], resp.data[1]]);
            }
        }
        0
    }
}

impl Default for SonyTetherDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl VendorTetherDriver for SonyTetherDriver {
    fn initialize(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        // IMPORTANT: Sony `SDIOConnect` (`0x9201`) uses `PTP_DP_GETDATA` (DATA-IN phase), NOT `NODATA`!
        // Calling `WITHOUT_DATA_PHASE` on Windows WPD causes `0x8007065D` (`ERROR_DATATYPE_MISMATCH`).
        let p1 = transport.cmd_read_data(SONY_OP_SDIO_CONNECT, &[1, 0, 0])?;
        if !p1.is_ok() {
            return Err(format!(
                "Sony camera rejected PC Remote handshake (PTP 0x{:04X}). On the camera menu, enable PC Remote (Network/USB → PC Remote Function → ON, or USB Connection → PC Remote).",
                p1.code
            ));
        }

        let p2 = transport.cmd_read_data(SONY_OP_SDIO_CONNECT, &[2, 0, 0])?;
        if !p2.is_ok() {
            return Err(format!(
                "Sony SDIOConnect phase 2 failed (PTP 0x{:04X}).",
                p2.code
            ));
        }

        // Negotiate Extended Device Info (`0x012C` = protocol 3.00 with flag 1 on ILCE-7M3/7M4, fallback `[0x012C]` / `[0x00C8]`)
        let ext = transport.cmd_read_data(SONY_OP_SDIO_GET_EXT_DEVICE_INFO, &[0x012C, 1]);
        if ext.as_ref().map(|r| !r.is_ok()).unwrap_or(true) {
            let ext2 = transport.cmd_read_data(SONY_OP_SDIO_GET_EXT_DEVICE_INFO, &[0x012C]);
            if ext2.as_ref().map(|r| !r.is_ok()).unwrap_or(true) {
                let _ = transport.cmd_read_data(SONY_OP_SDIO_GET_EXT_DEVICE_INFO, &[0x00C8]);
            }
        }

        let p3 = transport.cmd_read_data(SONY_OP_SDIO_CONNECT, &[3, 0, 0])?;
        if !p3.is_ok() {
            return Err(format!(
                "Sony SDIOConnect phase 3 failed (PTP 0x{:04X}).",
                p3.code
            ));
        }

        // Request PC Application PriorityMode (`0xD25A` = `1i8`) so both PC shutter and camera body controls cooperate
        let _ = transport.cmd_write_data(
            SONY_OP_SDIO_SET_EXT_DEVICE_PROP_VALUE,
            &[SONY_PROP_PRIORITY_MODE],
            &[1u8],
        );

        // Drain initial device properties snapshot
        let _ = transport.cmd_read_data(SONY_OP_SDIO_GET_ALL_EXT_DEVICE_PROP_INFO, &[]);

        // Prefer PC + Camera SD Card (0x0011) for card backup; fall back to PC-only (0x0001) on older Alpha bodies
        if !self.set_save_destination(transport, 0x0011) {
            let _ = self.set_save_destination(transport, 0x0001);
        }

        self.connected = true;
        self.connected_at = Some(Instant::now());
        Ok(())
    }

    fn set_live_view(
        &mut self,
        _transport: &mut dyn PtpTransport,
        _enabled: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    fn fetch_live_view_jpeg(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Option<Vec<u8>>, String> {
        // Check GetObjectInfo(0xFFFFC002) first (like libgphoto2) so if EVF frame is temporarily busy/blanked during shutter,
        // we skip cleanly without stalling a large GetObject read.
        let Ok(info) = transport.cmd_read_data(PTP_OP_GET_OBJECT_INFO, &[SONY_HANDLE_LIVE_VIEW_FRAME]) else {
            return Ok(None);
        };
        if !info.is_ok() {
            return Ok(None);
        }

        match transport.cmd_read_data(PTP_OP_GET_OBJECT, &[SONY_HANDLE_LIVE_VIEW_FRAME]) {
            Ok(resp) if resp.is_ok() && !resp.data.is_empty() => Ok(
                extract_live_view_jpeg(&resp.data, TetherVendor::Sony).map(|s| s.to_vec()),
            ),
            _ => Ok(None),
        }
    }

    fn trigger_shutter(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        // Sony ILCE-7M3 / 7M4 / ZV-1 bodies require ~2.6s after initial SDIOConnect handshake before remote shutter is accepted
        if !self.fast_test_delays {
            if let Some(t0) = self.connected_at {
                while t0.elapsed() < Duration::from_millis(2600) {
                    let _ = transport.cmd_read_data(SONY_OP_SDIO_GET_ALL_EXT_DEVICE_PROP_INFO, &[]);
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }

        let press_down = 2u16.to_le_bytes();
        let press_up = 1u16.to_le_bytes();

        // 1. Half-press DOWN (`0xD2C1` = 2)
        let hp = transport.cmd_write_data(
            SONY_OP_SDIO_CONTROL_DEVICE,
            &[SONY_CTRL_HALF_PRESS],
            &press_down,
        )?;
        if !hp.is_ok() && !hp.is_busy() {
            return Err(format!(
                "Sony remote half-press failed (PTP 0x{:04X}). Check autofocus or lens switch.",
                hp.code
            ));
        }

        if !self.fast_test_delays {
            std::thread::sleep(Duration::from_millis(90));
        }

        // 2. Full-press DOWN (`0xD2C2` = 2)
        let fp = transport.cmd_write_data(
            SONY_OP_SDIO_CONTROL_DEVICE,
            &[SONY_CTRL_FULL_PRESS],
            &press_down,
        );

        // 3. Hold shutter pressed until AF locks (`0xD213` == 2 or 3) or exposure enters RAM (`0xD215 >= 0x8000`), up to 1100ms
        if !self.fast_test_delays && fp.as_ref().map(|r| r.is_ok() || r.is_busy()).unwrap_or(false) {
            let hold_start = Instant::now();
            while hold_start.elapsed() < Duration::from_millis(1100) {
                std::thread::sleep(Duration::from_millis(95));
                if let Ok(prop_resp) =
                    transport.cmd_read_data(SONY_OP_SDIO_GET_ALL_EXT_DEVICE_PROP_INFO, &[])
                {
                    if prop_resp.is_ok() && prop_resp.data.len() > 8 {
                        let in_mem = parse_sony_prop_u16_from_9209(
                            &prop_resp.data,
                            SONY_PROP_OBJECT_IN_MEMORY,
                        )
                        .unwrap_or(0);
                        if in_mem >= 0x8000 {
                            break;
                        }
                        let focus_found =
                            parse_sony_prop_u16_from_9209(&prop_resp.data, SONY_PROP_FOCUS_FOUND)
                                .unwrap_or(0);
                        if (focus_found == 2 || focus_found == 3)
                            && hold_start.elapsed() >= Duration::from_millis(220)
                        {
                            std::thread::sleep(Duration::from_millis(75));
                            break;
                        }
                    }
                }
            }
        }

        // 4. Always release Full-press UP (`0xD2C2` = 1) then Half-press UP (`0xD2C1` = 1)
        let _ = transport.cmd_write_data(
            SONY_OP_SDIO_CONTROL_DEVICE,
            &[SONY_CTRL_FULL_PRESS],
            &press_up,
        );
        let _ = transport.cmd_write_data(
            SONY_OP_SDIO_CONTROL_DEVICE,
            &[SONY_CTRL_HALF_PRESS],
            &press_up,
        );

        let fp_res = fp?;
        if !fp_res.is_ok() && !fp_res.is_busy() {
            return Err(format!(
                "Sony shutter release rejected (PTP 0x{:04X}). If the lens could not lock focus, switch to MF or aim at a contrasty subject.",
                fp_res.code
            ));
        }
        Ok(())
    }

    fn poll_captured_photos(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Vec<DownloadedPhoto>, String> {
        let mut out = Vec::new();

        // Drain up to 4 queued shots (e.g. RAW + JPEG pair or burst), strictly gated on `0xD215 >= 0x8000`
        for _ in 0..4 {
            let in_mem = Self::query_object_in_memory_flag(transport);
            if in_mem < 0x8000 {
                break;
            }

            let Ok(info_resp) =
                transport.cmd_read_data(PTP_OP_GET_OBJECT_INFO, &[SONY_HANDLE_CAPTURED_IMAGE])
            else {
                break;
            };
            if !info_resp.is_ok() || info_resp.data.len() < 53 {
                break;
            }

            let Some((raw_name, size, fmt)) =
                parse_ptp_object_info_filename_and_size(&info_resp.data)
            else {
                break;
            };
            if size == 0 && raw_name.is_empty() {
                break;
            }

            let obj_resp =
                transport.cmd_read_data(PTP_OP_GET_OBJECT, &[SONY_HANDLE_CAPTURED_IMAGE])?;
            if !obj_resp.is_ok() || obj_resp.data.is_empty() {
                break;
            }

            self.shot_seq += 1;
            let file_name = ensure_valid_camera_filename(
                &raw_name,
                self.shot_seq,
                &obj_resp.data,
                fmt,
                TetherVendor::Sony,
            );
            out.push(DownloadedPhoto {
                file_name,
                bytes: obj_resp.data,
            });
        }

        Ok(out)
    }

    fn shutdown(&mut self, transport: &mut dyn PtpTransport) {
        if self.connected {
            let press_up = 1u16.to_le_bytes();
            let _ = transport.cmd_write_data(
                SONY_OP_SDIO_CONTROL_DEVICE,
                &[SONY_CTRL_FULL_PRESS],
                &press_up,
            );
            let _ = transport.cmd_write_data(
                SONY_OP_SDIO_CONTROL_DEVICE,
                &[SONY_CTRL_HALF_PRESS],
                &press_up,
            );
            self.connected = false;
        }
    }
}

/// Steps past a single PTP property value of `data_type` inside a binary buffer, returning the new byte offset.
fn skip_ptp_prop_value(buf: &[u8], pos: usize, data_type: u16) -> Option<usize> {
    match data_type {
        // INT8 / UINT8
        0x0001 | 0x0002 => (pos + 1 <= buf.len()).then_some(pos + 1),
        // INT16 / UINT16
        0x0003 | 0x0004 => (pos + 2 <= buf.len()).then_some(pos + 2),
        // INT32 / UINT32
        0x0005 | 0x0006 => (pos + 4 <= buf.len()).then_some(pos + 4),
        // INT64 / UINT64
        0x0007 | 0x0008 => (pos + 8 <= buf.len()).then_some(pos + 8),
        // INT128 / UINT128
        0x0009 | 0x000A => (pos + 16 <= buf.len()).then_some(pos + 16),
        // Arrays (AINT8..AUINT64): [u32 count, elements...]
        0x4001 | 0x4002 => {
            if pos + 4 > buf.len() {
                return None;
            }
            let n = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
            let end = pos.checked_add(4)?.checked_add(n)?;
            (end <= buf.len()).then_some(end)
        }
        0x4003 | 0x4004 => {
            if pos + 4 > buf.len() {
                return None;
            }
            let n = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
            let end = pos.checked_add(4)?.checked_add(n.checked_mul(2)?)?;
            (end <= buf.len()).then_some(end)
        }
        0x4005 | 0x4006 => {
            if pos + 4 > buf.len() {
                return None;
            }
            let n = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
            let end = pos.checked_add(4)?.checked_add(n.checked_mul(4)?)?;
            (end <= buf.len()).then_some(end)
        }
        0x4007 | 0x4008 => {
            if pos + 4 > buf.len() {
                return None;
            }
            let n = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
            let end = pos.checked_add(4)?.checked_add(n.checked_mul(8)?)?;
            (end <= buf.len()).then_some(end)
        }
        // PTP String (`0xFFFF`): [u8 num_chars, u16 * num_chars]
        0xFFFF => {
            if pos >= buf.len() {
                return None;
            }
            let chars = buf[pos] as usize;
            let end = pos.checked_add(1)?.checked_add(chars.checked_mul(2)?)?;
            (end <= buf.len()).then_some(end)
        }
        _ => None,
    }
}

/// Parses Sony's `0x9209` (`SDIOGetAllExtDevicePropInfo`) dataset (`[u32 count, u32 zero, Sony_DPD...]`)
/// matching `libgphoto2`'s `ptp_unpack_Sony_DPD` layout to read `CurrentValue` of a `UINT16` property (e.g. `0xD215`).
pub fn parse_sony_prop_u16_from_9209(data: &[u8], target_prop: u16) -> Option<u16> {
    if data.len() <= 8 {
        return None;
    }
    let mut pos = 8usize;

    while pos + 6 <= data.len() {
        let prop_code = u16::from_le_bytes([data[pos], data[pos + 1]]);
        let data_type = u16::from_le_bytes([data[pos + 2], data[pos + 3]]);
        // pos + 4 = GetSet (u8), pos + 5 = IsEnabled (u8), pos + 6 = DefaultValue
        let after_default = skip_ptp_prop_value(data, pos + 6, data_type)?;

        if prop_code == target_prop {
            if (data_type == 0x0003 || data_type == 0x0004) && after_default + 2 <= data.len() {
                return Some(u16::from_le_bytes([
                    data[after_default],
                    data[after_default + 1],
                ]));
            }
            if (data_type == 0x0001 || data_type == 0x0002) && after_default < data.len() {
                return Some(data[after_default] as u16);
            }
            return None;
        }

        let mut next_pos = skip_ptp_prop_value(data, after_default, data_type)?;
        if next_pos >= data.len() {
            break;
        }

        let form_flag = data[next_pos];
        next_pos += 1;

        match form_flag {
            0x00 => {}
            // PTP_DPFF_Range: Min, Max, Step
            0x01 => {
                next_pos = skip_ptp_prop_value(data, next_pos, data_type)?;
                next_pos = skip_ptp_prop_value(data, next_pos, data_type)?;
                next_pos = skip_ptp_prop_value(data, next_pos, data_type)?;
            }
            // PTP_DPFF_Enumeration: [u16 count, SupportedValues...] (+ optional 2024 Sony secondary enum list)
            0x02 => {
                if next_pos + 2 > data.len() {
                    return None;
                }
                let count = u16::from_le_bytes([data[next_pos], data[next_pos + 1]]) as usize;
                next_pos += 2;
                for _ in 0..count {
                    next_pos = skip_ptp_prop_value(data, next_pos, data_type)?;
                }
                // Newer Sony bodies append a secondary enum list whose count < 0x0200 (whereas next PropCode is >= 0x5000 / 0xD000)
                if next_pos + 2 <= data.len() {
                    let peek_u16 = u16::from_le_bytes([data[next_pos], data[next_pos + 1]]);
                    if peek_u16 < 0x0200 {
                        next_pos += 2;
                        for _ in 0..(peek_u16 as usize) {
                            next_pos = skip_ptp_prop_value(data, next_pos, data_type)?;
                        }
                    }
                }
            }
            _ => return None,
        }

        pos = next_pos;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sony_9209_object_in_memory_d215() {
        let mut buf = Vec::new();
        // 8-byte header: [count=2, 0]
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());

        // Entry 1: Prop 0xD222 (StillImageStoreDestination), UINT16 (0x0004), GetSet=1, IsEnabled=1,
        // Default=0x0001, Current=0x0011, FormFlag=0x02 (Enum), Count=2, [0x0001, 0x0011] + secondary enum [1, 0x0011]
        buf.extend_from_slice(&0xD222u16.to_le_bytes());
        buf.extend_from_slice(&0x0004u16.to_le_bytes());
        buf.extend_from_slice(&[1u8, 1u8]);
        buf.extend_from_slice(&0x0001u16.to_le_bytes());
        buf.extend_from_slice(&0x0011u16.to_le_bytes());
        buf.push(0x02);
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&0x0001u16.to_le_bytes());
        buf.extend_from_slice(&0x0011u16.to_le_bytes());
        // Secondary Sony enum list (< 0x0200)
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&0x0011u16.to_le_bytes());

        // Entry 2: Prop 0xD215 (ObjectInMemory), UINT16 (0x0004), GetSet=0, IsEnabled=1, Default=0, Current=0x8001, FormFlag=0
        buf.extend_from_slice(&0xD215u16.to_le_bytes());
        buf.extend_from_slice(&0x0004u16.to_le_bytes());
        buf.extend_from_slice(&[0u8, 1u8]);
        buf.extend_from_slice(&0x0000u16.to_le_bytes());
        buf.extend_from_slice(&0x8001u16.to_le_bytes());
        buf.push(0x00);

        assert_eq!(
            parse_sony_prop_u16_from_9209(&buf, 0xD222),
            Some(0x0011)
        );
        assert_eq!(
            parse_sony_prop_u16_from_9209(&buf, 0xD215),
            Some(0x8001)
        );
    }
}

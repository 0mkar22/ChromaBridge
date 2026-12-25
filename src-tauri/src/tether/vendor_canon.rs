use crate::tether::types::{
    ensure_valid_camera_filename, extract_live_view_jpeg, parse_ptp_object_info_filename_and_size,
    DownloadedPhoto, PtpTransport, TetherVendor, VendorTetherDriver, PTP_OP_GET_OBJECT,
    PTP_OP_GET_OBJECT_INFO,
};
use std::time::Duration;

const CANON_OP_GET_PARTIAL_OBJECT: u16 = 0x9107;
const CANON_OP_CAPTURE_FALLBACK: u16 = 0x910F;
const CANON_OP_SET_DEVICE_PROP_VALUE_EX: u16 = 0x9110;
const CANON_OP_SET_REMOTE_MODE: u16 = 0x9114;
const CANON_OP_SET_EVENT_MODE: u16 = 0x9115;
const CANON_OP_GET_EVENT: u16 = 0x9116;
const CANON_OP_TRANSFER_COMPLETE: u16 = 0x9117;
const CANON_OP_PC_HDD_CAPACITY: u16 = 0x911A;
const CANON_OP_REMOTE_RELEASE_ON: u16 = 0x9128;
const CANON_OP_REMOTE_RELEASE_OFF: u16 = 0x9129;
const CANON_OP_GET_VIEWFINDER_DATA: u16 = 0x9153;

const CANON_PROP_SAVE_TO: u32 = 0xD11C;
const CANON_PROP_EVF_OUTPUT_DEVICE: u32 = 0xD1B0;
const CANON_PROP_EVF_MODE: u32 = 0xD1B3;

const CANON_EVT_OBJECT_ADDED_EX: u32 = 0xC181;
const CANON_EVT_REQUEST_OBJECT_TRANSFER: u32 = 0xC189;
const CANON_EVT_OBJECT_ADDED_EX2: u32 = 0xC1A5;
const CANON_EVT_REQUEST_OBJECT_TRANSFER_EX: u32 = 0xC1A7;

pub struct CanonTetherDriver {
    connected: bool,
    live_view_active: bool,
    shot_seq: usize,
    fast_test_delays: bool,
}

impl CanonTetherDriver {
    pub fn new() -> Self {
        Self {
            connected: false,
            live_view_active: false,
            shot_seq: 0,
            fast_test_delays: false,
        }
    }

    #[cfg(test)]
    pub fn new_for_test() -> Self {
        Self {
            connected: false,
            live_view_active: false,
            shot_seq: 0,
            fast_test_delays: true,
        }
    }

    fn set_eos_prop_u32(
        transport: &mut dyn PtpTransport,
        prop_code: u32,
        value: u32,
    ) -> Result<bool, String> {
        let mut payload = Vec::with_capacity(12);
        payload.extend_from_slice(&12u32.to_le_bytes());
        payload.extend_from_slice(&prop_code.to_le_bytes());
        payload.extend_from_slice(&value.to_le_bytes());
        let resp = transport.cmd_write_data(CANON_OP_SET_DEVICE_PROP_VALUE_EX, &[], &payload)?;
        Ok(resp.is_ok())
    }

    fn parse_transfer_handles_from_eos_events(event_buf: &[u8]) -> Vec<(u32, Option<u32>, Option<String>)> {
        let mut handles = Vec::new();
        let mut pos = 0usize;

        while pos.saturating_add(8) <= event_buf.len() {
            let rec_len = u32::from_le_bytes([
                event_buf[pos],
                event_buf[pos + 1],
                event_buf[pos + 2],
                event_buf[pos + 3],
            ]) as usize;
            let evt_code = u32::from_le_bytes([
                event_buf[pos + 4],
                event_buf[pos + 5],
                event_buf[pos + 6],
                event_buf[pos + 7],
            ]);

            if rec_len < 8 || pos.saturating_add(rec_len) > event_buf.len() {
                break;
            }
            if evt_code == 0 {
                break;
            }

            let body = &event_buf[pos + 8..pos + rec_len];
            if matches!(
                evt_code,
                CANON_EVT_REQUEST_OBJECT_TRANSFER | CANON_EVT_REQUEST_OBJECT_TRANSFER_EX
            ) && body.len() >= 4
            {
                let handle = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
                if handle != 0 && !handles.iter().any(|(h, _, _)| *h == handle) {
                    handles.push((handle, None, None));
                }
            } else if matches!(evt_code, CANON_EVT_OBJECT_ADDED_EX | CANON_EVT_OBJECT_ADDED_EX2)
                && body.len() >= 24
            {
                // Canon ObjectAddedEx body: [u32 handle, u32 storage_id, u16 format, u16 rsv, ..., u32 size at 20, ASCII filename at 28..]
                let handle = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
                let size_opt = if body.len() >= 24 {
                    Some(u32::from_le_bytes([body[20], body[21], body[22], body[23]]))
                } else {
                    None
                };
                let name_opt = if body.len() > 28 {
                    let ascii_slice = &body[28..];
                    let end = ascii_slice
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(ascii_slice.len());
                    let s = String::from_utf8_lossy(&ascii_slice[..end])
                        .trim()
                        .to_string();
                    if s.contains('.') {
                        Some(s)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if handle != 0 && !handles.iter().any(|(h, _, _)| *h == handle) {
                    handles.push((handle, size_opt, name_opt));
                }
            }

            pos += rec_len;
        }

        handles
    }

    fn download_eos_handle(
        &self,
        transport: &mut dyn PtpTransport,
        handle: u32,
        hinted_size: Option<u32>,
    ) -> Result<Vec<u8>, String> {
        // Primary path: standard GetObject (0x1009)
        if let Ok(resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT, &[handle]) {
            if resp.is_ok() && !resp.data.is_empty() {
                return Ok(resp.data);
            }
        }

        // Fallback path for EOS in-RAM transfer handles: chunked EOS_GetPartialObject (0x9107)
        let total = hinted_size.unwrap_or(64 * 1024 * 1024);
        let chunk = 512 * 1024u32;
        let mut out = Vec::new();
        let mut offset = 0u32;

        while offset < total {
            let ask = (total - offset).min(chunk);
            let resp =
                transport.cmd_read_data(CANON_OP_GET_PARTIAL_OBJECT, &[handle, offset, ask])?;
            if !resp.is_ok() || resp.data.is_empty() {
                break;
            }
            let got = resp.data.len() as u32;
            out.extend_from_slice(&resp.data);
            offset = offset.saturating_add(got);
            if got < ask {
                break;
            }
        }

        Ok(out)
    }
}

impl Default for CanonTetherDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl VendorTetherDriver for CanonTetherDriver {
    fn initialize(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        let rem = transport.cmd_no_data(CANON_OP_SET_REMOTE_MODE, &[1])?;
        if !rem.is_ok() {
            return Err(format!(
                "Canon EOS remote mode rejected (PTP 0x{:04X}). Close EOS Utility if running and check USB mode.",
                rem.code
            ));
        }

        let _ = transport.cmd_no_data(CANON_OP_SET_EVENT_MODE, &[1]);
        let _ = transport.cmd_read_data(CANON_OP_GET_EVENT, &[]);

        // Prefer Camera Card + Host PC (3), fallback to Host PC (2)
        if !Self::set_eos_prop_u32(transport, CANON_PROP_SAVE_TO, 3).unwrap_or(false) {
            let _ = Self::set_eos_prop_u32(transport, CANON_PROP_SAVE_TO, 2);
        }

        // Report abundant host storage capacity so Canon EOS allows host transfers
        let _ = transport.cmd_no_data(
            CANON_OP_PC_HDD_CAPACITY,
            &[0x0FFF_FFFF, 0x0000_1000, 0x0000_0001],
        );

        self.connected = true;
        Ok(())
    }

    fn set_live_view(
        &mut self,
        transport: &mut dyn PtpTransport,
        enabled: bool,
    ) -> Result<(), String> {
        if enabled {
            let _ = Self::set_eos_prop_u32(transport, CANON_PROP_EVF_MODE, 1);
            // Try Camera TFT + PC (3) first so photographer keeps on-camera EVF/LCD too; fallback to PC-only (2)
            if !Self::set_eos_prop_u32(transport, CANON_PROP_EVF_OUTPUT_DEVICE, 3).unwrap_or(false)
            {
                let _ = Self::set_eos_prop_u32(transport, CANON_PROP_EVF_OUTPUT_DEVICE, 2);
            }
            self.live_view_active = true;
        } else if self.live_view_active {
            let _ = Self::set_eos_prop_u32(transport, CANON_PROP_EVF_OUTPUT_DEVICE, 0);
            self.live_view_active = false;
        }
        Ok(())
    }

    fn fetch_live_view_jpeg(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Option<Vec<u8>>, String> {
        if !self.live_view_active {
            let _ = self.set_live_view(transport, true);
        }
        match transport.cmd_read_data(CANON_OP_GET_VIEWFINDER_DATA, &[0x0020_0000]) {
            Ok(resp) if resp.is_ok() && !resp.data.is_empty() => Ok(
                extract_live_view_jpeg(&resp.data, TetherVendor::Canon).map(|s| s.to_vec()),
            ),
            Ok(_) => Ok(None),
            Err(_) => Ok(None),
        }
    }

    fn trigger_shutter(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        let half = transport.cmd_no_data(CANON_OP_REMOTE_RELEASE_ON, &[1, 0])?;
        if half.is_ok() {
            if !self.fast_test_delays {
                std::thread::sleep(Duration::from_millis(55));
            }
            let full = transport.cmd_no_data(CANON_OP_REMOTE_RELEASE_ON, &[2, 0]);
            if !self.fast_test_delays {
                std::thread::sleep(Duration::from_millis(75));
            }
            let _ = transport.cmd_no_data(CANON_OP_REMOTE_RELEASE_OFF, &[2]);
            let _ = transport.cmd_no_data(CANON_OP_REMOTE_RELEASE_OFF, &[1]);

            let full_res = full?;
            if !full_res.is_ok() && !full_res.is_busy() {
                return Err(format!(
                    "Canon shutter release failed (PTP 0x{:04X}).",
                    full_res.code
                ));
            }
            return Ok(());
        }

        // Legacy Canon EOS fallback
        let cap = transport.cmd_no_data(CANON_OP_CAPTURE_FALLBACK, &[])?;
        if !cap.is_ok() && !cap.is_busy() {
            return Err(format!(
                "Canon remote capture failed (PTP 0x{:04X}).",
                cap.code
            ));
        }
        Ok(())
    }

    fn poll_captured_photos(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Vec<DownloadedPhoto>, String> {
        let Ok(evt_resp) = transport.cmd_read_data(CANON_OP_GET_EVENT, &[]) else {
            return Ok(Vec::new());
        };
        if !evt_resp.is_ok() || evt_resp.data.len() < 12 {
            return Ok(Vec::new());
        }

        let pending = Self::parse_transfer_handles_from_eos_events(&evt_resp.data);
        if pending.is_empty() {
            return Ok(Vec::new());
        }

        let mut downloaded = Vec::new();
        for (handle, hinted_size, hinted_name) in pending {
            let mut raw_name = hinted_name.unwrap_or_default();
            let mut fmt_code = 0u16;
            let mut obj_size = hinted_size;

            if let Ok(info_resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT_INFO, &[handle]) {
                if info_resp.is_ok() {
                    if let Some((parsed_name, parsed_sz, parsed_fmt)) =
                        parse_ptp_object_info_filename_and_size(&info_resp.data)
                    {
                        if !parsed_name.is_empty() {
                            raw_name = parsed_name;
                        }
                        if parsed_sz > 0 {
                            obj_size = Some(parsed_sz as u32);
                        }
                        fmt_code = parsed_fmt;
                    }
                }
            }

            let bytes = self.download_eos_handle(transport, handle, obj_size)?;
            let _ = transport.cmd_no_data(CANON_OP_TRANSFER_COMPLETE, &[handle]);

            if bytes.is_empty() {
                continue;
            }

            self.shot_seq += 1;
            let file_name = ensure_valid_camera_filename(
                &raw_name,
                self.shot_seq,
                &bytes,
                fmt_code,
                TetherVendor::Canon,
            );
            downloaded.push(DownloadedPhoto { file_name, bytes });
        }

        Ok(downloaded)
    }

    fn shutdown(&mut self, transport: &mut dyn PtpTransport) {
        if self.connected {
            let _ = self.set_live_view(transport, false);
            let _ = transport.cmd_no_data(CANON_OP_SET_EVENT_MODE, &[0]);
            let _ = transport.cmd_no_data(CANON_OP_SET_REMOTE_MODE, &[0]);
            self.connected = false;
        }
    }
}

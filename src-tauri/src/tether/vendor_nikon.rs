use crate::tether::types::{
    ensure_valid_camera_filename, extract_live_view_jpeg, parse_ptp_object_info_filename_and_size,
    parse_ptp_u32_array, DownloadedPhoto, PtpTransport, TetherVendor, VendorTetherDriver,
    PTP_OP_DELETE_OBJECT, PTP_OP_GET_OBJECT, PTP_OP_GET_OBJECT_HANDLES, PTP_OP_GET_OBJECT_INFO,
    PTP_OP_GET_STORAGE_IDS, PTP_OP_INITIATE_CAPTURE,
};
use std::collections::HashSet;
use std::time::Duration;

const NIKON_OP_CAPTURE: u16 = 0x90C0;
const NIKON_OP_GET_EVENT: u16 = 0x90C7;
const NIKON_OP_DEVICE_READY: u16 = 0x90C8;
const NIKON_OP_START_LIVE_VIEW: u16 = 0x9201;
const NIKON_OP_END_LIVE_VIEW: u16 = 0x9202;
const NIKON_OP_GET_LIVE_VIEW_IMAGE: u16 = 0x9203;
const NIKON_OP_INITIATE_CAPTURE_REC_IN_MEDIA: u16 = 0x9207;

const NIKON_EVT_OBJECT_ADDED_IN_SDRAM: u16 = 0xC101;
const PTP_EVT_OBJECT_ADDED: u16 = 0x4002;

pub struct NikonTetherDriver {
    live_view_active: bool,
    known_handles: HashSet<u32>,
    shot_seq: usize,
    poll_ticks: usize,
}

impl NikonTetherDriver {
    pub fn new() -> Self {
        Self {
            live_view_active: false,
            known_handles: HashSet::new(),
            shot_seq: 0,
            poll_ticks: 0,
        }
    }

    fn collect_storage_handles(transport: &mut dyn PtpTransport) -> Vec<u32> {
        let mut all = Vec::new();
        let storages = match transport.cmd_read_data(PTP_OP_GET_STORAGE_IDS, &[]) {
            Ok(r) if r.is_ok() => {
                let ids = parse_ptp_u32_array(&r.data);
                if ids.is_empty() {
                    vec![0xFFFF_FFFF]
                } else {
                    ids
                }
            }
            _ => vec![0xFFFF_FFFF],
        };

        for sid in storages {
            if let Ok(r) = transport.cmd_read_data(PTP_OP_GET_OBJECT_HANDLES, &[sid, 0, 0]) {
                if r.is_ok() {
                    all.extend(parse_ptp_u32_array(&r.data));
                }
            }
        }
        all
    }

    fn wait_device_ready(transport: &mut dyn PtpTransport, max_tries: usize) {
        for _ in 0..max_tries {
            match transport.cmd_no_data(NIKON_OP_DEVICE_READY, &[]) {
                Ok(r) if r.is_ok() => break,
                Ok(r) if r.is_busy() => std::thread::sleep(Duration::from_millis(25)),
                _ => break,
            }
        }
    }

    fn download_handle(
        &mut self,
        transport: &mut dyn PtpTransport,
        handle: u32,
        is_sdram_temp: bool,
    ) -> Result<Option<DownloadedPhoto>, String> {
        let mut raw_name = String::new();
        let mut fmt_code = 0u16;

        if let Ok(info_resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT_INFO, &[handle]) {
            if info_resp.is_ok() {
                if let Some((name, _sz, fmt)) =
                    parse_ptp_object_info_filename_and_size(&info_resp.data)
                {
                    // Skip folder/association objects (0x3001)
                    if fmt == 0x3001 {
                        return Ok(None);
                    }
                    raw_name = name;
                    fmt_code = fmt;
                }
            }
        }

        let obj_resp = transport.cmd_read_data(PTP_OP_GET_OBJECT, &[handle])?;
        if !obj_resp.is_ok() || obj_resp.data.is_empty() {
            return Ok(None);
        }

        // Free Nikon SDRAM buffer after reading if shot was buffered strictly in SDRAM
        if is_sdram_temp {
            let _ = transport.cmd_no_data(PTP_OP_DELETE_OBJECT, &[handle, 0]);
        }

        self.shot_seq += 1;
        let file_name = ensure_valid_camera_filename(
            &raw_name,
            self.shot_seq,
            &obj_resp.data,
            fmt_code,
            TetherVendor::Nikon,
        );
        Ok(Some(DownloadedPhoto {
            file_name,
            bytes: obj_resp.data,
        }))
    }
}

impl Default for NikonTetherDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl VendorTetherDriver for NikonTetherDriver {
    fn initialize(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        // Baseline existing card handles so only newly taken shots auto-import
        for h in Self::collect_storage_handles(transport) {
            self.known_handles.insert(h);
        }
        // Drain any stale Nikon event queue entries
        let _ = transport.cmd_read_data(NIKON_OP_GET_EVENT, &[]);
        Ok(())
    }

    fn set_live_view(
        &mut self,
        transport: &mut dyn PtpTransport,
        enabled: bool,
    ) -> Result<(), String> {
        if enabled && !self.live_view_active {
            let resp = transport.cmd_no_data(NIKON_OP_START_LIVE_VIEW, &[])?;
            if resp.is_ok() {
                Self::wait_device_ready(transport, 8);
                self.live_view_active = true;
            }
        } else if !enabled && self.live_view_active {
            let _ = transport.cmd_no_data(NIKON_OP_END_LIVE_VIEW, &[]);
            Self::wait_device_ready(transport, 5);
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
        match transport.cmd_read_data(NIKON_OP_GET_LIVE_VIEW_IMAGE, &[]) {
            Ok(resp) if resp.is_ok() && !resp.data.is_empty() => Ok(
                extract_live_view_jpeg(&resp.data, TetherVendor::Nikon).map(|s| s.to_vec()),
            ),
            Ok(_) => Ok(None),
            Err(_) => Ok(None),
        }
    }

    fn trigger_shutter(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        // Nikon 0x9207 captures cleanly even while Live View is active (`0xFFFFFFFF` AF + record to Card/SDRAM)
        if let Ok(r) =
            transport.cmd_no_data(NIKON_OP_INITIATE_CAPTURE_REC_IN_MEDIA, &[0xFFFF_FFFF, 0])
        {
            if r.is_ok() || r.is_busy() {
                return Ok(());
            }
        }

        if let Ok(r) = transport.cmd_no_data(NIKON_OP_CAPTURE, &[]) {
            if r.is_ok() || r.is_busy() {
                return Ok(());
            }
        }

        let r = transport.cmd_no_data(PTP_OP_INITIATE_CAPTURE, &[0, 0])?;
        if !r.is_ok() && !r.is_busy() {
            return Err(format!("Nikon shutter capture failed (PTP 0x{:04X}).", r.code));
        }
        Ok(())
    }

    fn poll_captured_photos(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Vec<DownloadedPhoto>, String> {
        let mut candidates: Vec<(u32, bool)> = Vec::new();

        // 1. Fast Nikon event queue check (`0x90C7`: `[u16 count, (u16 code, u32 param)...]`)
        if let Ok(evt) = transport.cmd_read_data(NIKON_OP_GET_EVENT, &[]) {
            if evt.is_ok() && evt.data.len() >= 2 {
                let count = u16::from_le_bytes([evt.data[0], evt.data[1]]) as usize;
                let max_items = (evt.data.len() - 2) / 6;
                for i in 0..count.min(max_items) {
                    let off = 2 + i * 6;
                    let code = u16::from_le_bytes([evt.data[off], evt.data[off + 1]]);
                    let param = u32::from_le_bytes([
                        evt.data[off + 2],
                        evt.data[off + 3],
                        evt.data[off + 4],
                        evt.data[off + 5],
                    ]);
                    if code == NIKON_EVT_OBJECT_ADDED_IN_SDRAM {
                        let handle = if param == 0 { 0xFFFF_0001 } else { param };
                        candidates.push((handle, true));
                    } else if code == PTP_EVT_OBJECT_ADDED && param != 0 {
                        if self.known_handles.insert(param) {
                            candidates.push((param, false));
                        }
                    }
                }
            }
        }

        // 2. Periodic storage handle diff fallback (every 4th poll) for physical shutter shots saved to card
        self.poll_ticks = self.poll_ticks.wrapping_add(1);
        if candidates.is_empty() && self.poll_ticks % 4 == 0 {
            for h in Self::collect_storage_handles(transport) {
                if self.known_handles.insert(h) {
                    candidates.push((h, false));
                }
            }
        }

        let mut out = Vec::new();
        for (handle, is_sdram) in candidates {
            if let Some(photo) = self.download_handle(transport, handle, is_sdram)? {
                out.push(photo);
            }
        }
        Ok(out)
    }

    fn shutdown(&mut self, transport: &mut dyn PtpTransport) {
        let _ = self.set_live_view(transport, false);
    }
}

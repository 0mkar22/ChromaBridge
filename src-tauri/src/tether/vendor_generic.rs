use crate::tether::types::{
    ensure_valid_camera_filename, parse_ptp_object_info_filename_and_size, parse_ptp_u32_array,
    DownloadedPhoto, PtpTransport, TetherVendor, VendorTetherDriver, PTP_OP_GET_OBJECT,
    PTP_OP_GET_OBJECT_HANDLES, PTP_OP_GET_OBJECT_INFO, PTP_OP_GET_STORAGE_IDS,
    PTP_OP_INITIATE_CAPTURE,
};
use std::collections::HashSet;

pub struct GenericPtpDriver {
    vendor: TetherVendor,
    known_handles: HashSet<u32>,
    shot_seq: usize,
}

impl GenericPtpDriver {
    pub fn new(vendor: TetherVendor) -> Self {
        Self {
            vendor,
            known_handles: HashSet::new(),
            shot_seq: 0,
        }
    }

    fn collect_all_handles(transport: &mut dyn PtpTransport) -> Vec<u32> {
        let mut handles = Vec::new();
        let storage_ids = match transport.cmd_read_data(PTP_OP_GET_STORAGE_IDS, &[]) {
            Ok(resp) if resp.is_ok() => {
                let parsed = parse_ptp_u32_array(&resp.data);
                if parsed.is_empty() {
                    vec![0xFFFF_FFFF]
                } else {
                    parsed
                }
            }
            _ => vec![0xFFFF_FFFF],
        };

        for sid in storage_ids {
            if let Ok(resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT_HANDLES, &[sid, 0, 0]) {
                if resp.is_ok() {
                    handles.extend(parse_ptp_u32_array(&resp.data));
                }
            }
        }
        handles
    }
}

impl VendorTetherDriver for GenericPtpDriver {
    fn initialize(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        for h in Self::collect_all_handles(transport) {
            self.known_handles.insert(h);
        }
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
        _transport: &mut dyn PtpTransport,
    ) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }

    fn trigger_shutter(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String> {
        let resp = transport.cmd_no_data(PTP_OP_INITIATE_CAPTURE, &[0, 0])?;
        if !resp.is_ok() && !resp.is_busy() {
            return Err(format!(
                "Camera did not accept standard PTP InitiateCapture (0x{:04X}). Press the physical camera shutter to auto-import.",
                resp.code
            ));
        }
        Ok(())
    }

    fn poll_captured_photos(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Vec<DownloadedPhoto>, String> {
        let current = Self::collect_all_handles(transport);
        let mut new_handles = Vec::new();
        for h in current {
            if self.known_handles.insert(h) {
                new_handles.push(h);
            }
        }
        if new_handles.is_empty() {
            return Ok(Vec::new());
        }

        let mut downloaded = Vec::new();
        for handle in new_handles {
            let mut raw_name = String::new();
            let mut fmt_code = 0u16;

            if let Ok(info_resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT_INFO, &[handle]) {
                if info_resp.is_ok() {
                    if let Some((name, _sz, fmt)) =
                        parse_ptp_object_info_filename_and_size(&info_resp.data)
                    {
                        // Ignore folder association nodes (`0x3001`)
                        if fmt == 0x3001 {
                            continue;
                        }
                        raw_name = name;
                        fmt_code = fmt;
                    }
                }
            }

            let Ok(obj_resp) = transport.cmd_read_data(PTP_OP_GET_OBJECT, &[handle]) else {
                continue;
            };
            if !obj_resp.is_ok() || obj_resp.data.is_empty() {
                continue;
            }

            self.shot_seq += 1;
            let file_name = ensure_valid_camera_filename(
                &raw_name,
                self.shot_seq,
                &obj_resp.data,
                fmt_code,
                self.vendor,
            );
            downloaded.push(DownloadedPhoto {
                file_name,
                bytes: obj_resp.data,
            });
        }

        Ok(downloaded)
    }

    fn shutdown(&mut self, _transport: &mut dyn PtpTransport) {}
}

use serde::{Deserialize, Serialize};

pub const PTP_RSP_OK: u16 = 0x2001;
pub const PTP_RSP_DEVICE_BUSY: u16 = 0x2019;

// Standard ISO 15740 PTP Operation Codes
pub const PTP_OP_GET_DEVICE_INFO: u16 = 0x1001;
pub const PTP_OP_GET_STORAGE_IDS: u16 = 0x1004;
pub const PTP_OP_GET_OBJECT_HANDLES: u16 = 0x1007;
pub const PTP_OP_GET_OBJECT_INFO: u16 = 0x1008;
pub const PTP_OP_GET_OBJECT: u16 = 0x1009;
pub const PTP_OP_DELETE_OBJECT: u16 = 0x100B;
pub const PTP_OP_INITIATE_CAPTURE: u16 = 0x100E;
pub const PTP_OP_GET_DEVICE_PROP_VALUE: u16 = 0x1015;
pub const PTP_OP_SET_DEVICE_PROP_VALUE: u16 = 0x1016;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TetherVendor {
    Sony,
    Canon,
    Nikon,
    Fujifilm,
    Panasonic,
    GenericPtp,
}

impl TetherVendor {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Sony => "Sony",
            Self::Canon => "Canon",
            Self::Nikon => "Nikon",
            Self::Fujifilm => "Fujifilm",
            Self::Panasonic => "Panasonic",
            Self::GenericPtp => "PTP Camera",
        }
    }

    pub fn supports_wpd_live_view(self) -> bool {
        matches!(self, Self::Sony | Self::Canon | Self::Nikon)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TetherTransportKind {
    WindowsWpdPtp,
    GPhoto2,
    MassStorageWarning,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TetherCameraStatus {
    Ready,
    Busy { hint: String },
    MassStorageMode { hint: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TetherCameraInfo {
    pub id: String,
    pub model: String,
    pub manufacturer: String,
    pub vendor: TetherVendor,
    pub transport: TetherTransportKind,
    pub connection_label: String,
    pub status: TetherCameraStatus,
    pub supports_live_view: bool,
    pub supports_remote_shutter: bool,
}

#[derive(Clone, Debug)]
pub struct PtpResponse {
    pub code: u16,
    pub params: Vec<u32>,
    pub data: Vec<u8>,
}

impl PtpResponse {
    pub fn is_ok(&self) -> bool {
        self.code == PTP_RSP_OK
    }

    pub fn is_busy(&self) -> bool {
        self.code == PTP_RSP_DEVICE_BUSY
    }
}

pub trait PtpTransport: Send {
    fn cmd_no_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String>;
    fn cmd_read_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String>;
    fn cmd_write_data(
        &mut self,
        opcode: u16,
        params: &[u32],
        payload: &[u8],
    ) -> Result<PtpResponse, String>;
}

#[derive(Clone, Debug)]
pub struct DownloadedPhoto {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

pub trait VendorTetherDriver: Send {
    fn initialize(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String>;
    fn set_live_view(
        &mut self,
        transport: &mut dyn PtpTransport,
        enabled: bool,
    ) -> Result<(), String>;
    fn fetch_live_view_jpeg(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Option<Vec<u8>>, String>;
    fn trigger_shutter(&mut self, transport: &mut dyn PtpTransport) -> Result<(), String>;
    fn poll_captured_photos(
        &mut self,
        transport: &mut dyn PtpTransport,
    ) -> Result<Vec<DownloadedPhoto>, String>;
    fn shutdown(&mut self, transport: &mut dyn PtpTransport);
}

/// Identifies the camera vendor from manufacturer, model string, or USB VID (`VID_054C`, `VID_04A9`, `VID_04B0`, etc.).
pub fn detect_vendor_from_strings(
    manufacturer: &str,
    model: &str,
    device_id_hint: &str,
) -> TetherVendor {
    let combined = format!(
        "{} {} {}",
        manufacturer.to_ascii_lowercase(),
        model.to_ascii_lowercase(),
        device_id_hint.to_ascii_lowercase()
    );

    if combined.contains("vid_054c")
        || combined.contains("054c:")
        || combined.contains("sony")
        || combined.contains("ilce-")
        || combined.contains("ilme-")
        || combined.contains("zv-e")
        || combined.contains("zv-1")
        || combined.contains("dsc-rx")
    {
        return TetherVendor::Sony;
    }

    if combined.contains("vid_04a9")
        || combined.contains("04a9:")
        || combined.contains("canon")
        || combined.contains("eos ")
        || combined.contains("powershot")
    {
        return TetherVendor::Canon;
    }

    if combined.contains("vid_04b0")
        || combined.contains("04b0:")
        || combined.contains("nikon")
        || combined.contains("z 6")
        || combined.contains("z 7")
        || combined.contains("z 8")
        || combined.contains("z 9")
        || combined.contains("z6")
        || combined.contains("z7")
        || combined.contains("z8")
        || combined.contains("z9")
        || combined.contains("z5")
        || combined.contains("z fc")
        || combined.contains("z f")
    {
        return TetherVendor::Nikon;
    }

    if combined.contains("vid_04cb")
        || combined.contains("04cb:")
        || combined.contains("fujifilm")
        || combined.contains("fuji ")
        || combined.contains("gfx")
        || combined.contains("x-t")
        || combined.contains("x-h")
        || combined.contains("x-s")
    {
        return TetherVendor::Fujifilm;
    }

    if combined.contains("vid_04da")
        || combined.contains("04da:")
        || combined.contains("panasonic")
        || combined.contains("lumix")
        || combined.contains("dc-s")
        || combined.contains("dc-gh")
    {
        return TetherVendor::Panasonic;
    }

    TetherVendor::GenericPtp
}

/// Locates a valid JPEG slice (`0xFF 0xD8 0xFF` .. `0xFF 0xD9`) inside an arbitrary byte slice.
fn find_jpeg_bounds(buf: &[u8]) -> Option<&[u8]> {
    if buf.len() < 4 {
        return None;
    }
    let soi = (0..buf.len().saturating_sub(2))
        .find(|&i| buf[i] == 0xFF && buf[i + 1] == 0xD8 && buf[i + 2] == 0xFF)?;

    let tail = &buf[soi..];
    // Scan from the end for EOI `0xFF 0xD9`
    let rel_eoi = (2..tail.len().saturating_sub(1))
        .rev()
        .find(|&i| tail[i] == 0xFF && tail[i + 1] == 0xD9)?;

    Some(&tail[..=rel_eoi + 1])
}

/// Strips vendor-specific PTP Live View binary headers (Sony `0xFFFFC002`, Nikon `0x9203`, Canon `0x9153` TLV)
/// and returns the clean embedded JPEG frame (`0xFF 0xD8 ... 0xFF 0xD9`).
pub fn extract_live_view_jpeg(payload: &[u8], vendor: TetherVendor) -> Option<&[u8]> {
    if payload.len() < 8 {
        return None;
    }

    match vendor {
        TetherVendor::Sony => {
            // Sony Live View object `0xFFFFC002` starts with `[u32 jpeg_offset_le, u32 jpeg_size_le]`
            let offset =
                u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
            let length =
                u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;

            if offset >= 8 && length >= 4 && offset.saturating_add(length) <= payload.len() {
                let candidate = &payload[offset..offset + length];
                if candidate.starts_with(&[0xFF, 0xD8]) {
                    return find_jpeg_bounds(candidate).or(Some(candidate));
                }
            }
            find_jpeg_bounds(payload)
        }
        TetherVendor::Canon => {
            // Canon `EOS_GetViewFinderData` (`0x9153`) emits TLV records: `[u32 rec_len_le, u32 rec_type_le, data...]`
            // Record type `0x0001` holds the EVF JPEG image; trailing records hold histogram/AF metadata.
            let mut pos = 0usize;
            while pos.saturating_add(8) <= payload.len() {
                let rec_len = u32::from_le_bytes([
                    payload[pos],
                    payload[pos + 1],
                    payload[pos + 2],
                    payload[pos + 3],
                ]) as usize;
                let rec_type = u32::from_le_bytes([
                    payload[pos + 4],
                    payload[pos + 5],
                    payload[pos + 6],
                    payload[pos + 7],
                ]);
                if rec_len < 8 || pos.saturating_add(rec_len) > payload.len() {
                    break;
                }
                let body = &payload[pos + 8..pos + rec_len];
                if (rec_type == 0x0001 || rec_type == 0x0002) && body.starts_with(&[0xFF, 0xD8]) {
                    return find_jpeg_bounds(body).or(Some(body));
                }
                pos += rec_len;
            }
            find_jpeg_bounds(payload)
        }
        TetherVendor::Nikon => {
            // Nikon `GetLiveViewImage` (`0x9203`) prepends a 64, 128, or 384-byte AF/exposure header before JPEG SOI
            for &fixed_hdr in &[384usize, 128usize, 64usize] {
                if payload.len() > fixed_hdr + 4
                    && payload[fixed_hdr] == 0xFF
                    && payload[fixed_hdr + 1] == 0xD8
                {
                    let slice = &payload[fixed_hdr..];
                    return find_jpeg_bounds(slice).or(Some(slice));
                }
            }
            find_jpeg_bounds(payload)
        }
        _ => find_jpeg_bounds(payload),
    }
}

/// Parses a standard ISO 15740 PTP `ObjectInfo` dataset to extract `(filename, compressed_size_bytes, object_format)`.
pub fn parse_ptp_object_info_filename_and_size(data: &[u8]) -> Option<(String, u64, u16)> {
    // Fixed ObjectInfo fields occupy bytes 0..52; byte 52 is the PTP String char count for `Filename`
    if data.len() < 53 {
        return None;
    }

    let object_format = u16::from_le_bytes([data[4], data[5]]);
    let compressed_size = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as u64;
    let char_count = data[52] as usize;

    if char_count == 0 {
        return Some((String::new(), compressed_size, object_format));
    }

    let byte_end = 53usize.saturating_add(char_count.saturating_mul(2));
    if data.len() < byte_end {
        return None;
    }

    let mut utf16_units = Vec::with_capacity(char_count);
    for idx in 0..char_count {
        let off = 53 + idx * 2;
        let unit = u16::from_le_bytes([data[off], data[off + 1]]);
        if unit == 0 {
            break;
        }
        utf16_units.push(unit);
    }

    let filename = String::from_utf16_lossy(&utf16_units).trim().to_string();
    Some((filename, compressed_size, object_format))
}

/// Builds a valid standard PTP `ObjectInfo` binary buffer (used by tests and mock transports).
pub fn build_ptp_object_info_bytes(
    object_format: u16,
    compressed_size: u32,
    filename: &str,
) -> Vec<u8> {
    let mut buf = vec![0u8; 52];
    buf[4..6].copy_from_slice(&object_format.to_le_bytes());
    buf[8..12].copy_from_slice(&compressed_size.to_le_bytes());

    if filename.is_empty() {
        buf.push(0);
    } else {
        let mut units: Vec<u16> = filename.encode_utf16().collect();
        units.push(0);
        let count = units.len().min(255);
        buf.push(count as u8);
        for &u in &units[..count] {
            buf.extend_from_slice(&u.to_le_bytes());
        }
    }
    // CaptureDate, ModificationDate, Keywords empty PTP strings
    buf.extend_from_slice(&[0, 0, 0]);
    buf
}

/// Infers a safe photo extension if a camera body returns an empty filename or extensionless stem.
pub fn infer_extension_from_bytes_or_format(
    bytes: &[u8],
    format_code: u16,
    vendor: TetherVendor,
) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "JPG";
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return "PNG";
    }
    // Canon CR3 ISO BMFF header (`....ftypcrx `)
    if bytes.len() >= 12 && &bytes[4..12] == b"ftypcrx " {
        return "CR3";
    }
    // TIFF-based Camera RAWs (`II*\0` or `MM\0*`)
    if bytes.starts_with(&[0x49, 0x49, 0x2A, 0x00]) || bytes.starts_with(&[0x4D, 0x4D, 0x00, 0x2A])
    {
        return match vendor {
            TetherVendor::Sony => "ARW",
            TetherVendor::Canon => "CR2",
            TetherVendor::Nikon => "NEF",
            _ => "DNG",
        };
    }

    match format_code {
        0x3801 | 0x3808 => "JPG",
        0x3807 => "PNG",
        0xB103 => "CR3",
        0xB101 => "CR2",
        _ => match vendor {
            TetherVendor::Sony => "ARW",
            TetherVendor::Canon => "CR3",
            TetherVendor::Nikon => "NEF",
            _ => "JPG",
        },
    }
}

/// Sanitizes or synthesizes a camera filename while preserving its original `.ARW`/`.CR3`/`.NEF`/`.JPG` extension.
pub fn ensure_valid_camera_filename(
    raw_name: &str,
    shot_seq: usize,
    bytes: &[u8],
    format_code: u16,
    vendor: TetherVendor,
) -> String {
    let cleaned: String = raw_name
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .collect();

    if !cleaned.is_empty() && cleaned.contains('.') && !cleaned.ends_with('.') {
        return cleaned;
    }

    let ext = infer_extension_from_bytes_or_format(bytes, format_code, vendor);
    if !cleaned.is_empty() {
        format!("{}.{ext}", cleaned.trim_end_matches('.'))
    } else {
        format!("DSC_{shot_seq:04}.{ext}")
    }
}

/// Parses a standard PTP `u32` array response (`[u32 count_le, u32 item_0, u32 item_1, ...]`).
pub fn parse_ptp_u32_array(data: &[u8]) -> Vec<u32> {
    if data.len() < 4 {
        return Vec::new();
    }
    let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let max_avail = (data.len() - 4) / 4;
    let actual = count.min(max_avail);
    let mut out = Vec::with_capacity(actual);
    for i in 0..actual {
        let off = 4 + i * 4;
        out.push(u32::from_le_bytes([
            data[off],
            data[off + 1],
            data[off + 2],
            data[off + 3],
        ]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vendor_detection() {
        assert_eq!(
            detect_vendor_from_strings("Sony Corporation", "ILCE-7M4", ""),
            TetherVendor::Sony
        );
        assert_eq!(
            detect_vendor_from_strings("", "USB Camera", "\\\\?\\usb#vid_054c&pid_0df2#"),
            TetherVendor::Sony
        );
        assert_eq!(
            detect_vendor_from_strings("Canon Inc.", "Canon EOS R6 Mark II", "VID_04A9"),
            TetherVendor::Canon
        );
        assert_eq!(
            detect_vendor_from_strings("Nikon", "Z 6_2", "VID_04B0"),
            TetherVendor::Nikon
        );
        assert_eq!(
            detect_vendor_from_strings("FUJIFILM", "X-T5", ""),
            TetherVendor::Fujifilm
        );
        assert_eq!(
            detect_vendor_from_strings("Unknown Corp", "Generic Still Camera", "VID_1234"),
            TetherVendor::GenericPtp
        );
    }

    #[test]
    fn test_extract_live_view_jpeg_sony_nikon_canon() {
        let sample_jpeg: Vec<u8> = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x11, 0x22,
            0x33, 0xFF, 0xD9,
        ];

        // 1. Sony 0xFFFFC002 payload: 8-byte [offset=128, len] + 120-byte AF metadata + JPEG + trailing pad
        let sony_offset: u32 = 128;
        let sony_len: u32 = sample_jpeg.len() as u32;
        let mut sony_payload = Vec::new();
        sony_payload.extend_from_slice(&sony_offset.to_le_bytes());
        sony_payload.extend_from_slice(&sony_len.to_le_bytes());
        sony_payload.resize(128, 0xAA);
        sony_payload.extend_from_slice(&sample_jpeg);
        sony_payload.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);

        let extracted_sony = extract_live_view_jpeg(&sony_payload, TetherVendor::Sony)
            .expect("Sony Live View JPEG should be extracted");
        assert_eq!(extracted_sony, sample_jpeg.as_slice());

        // 2. Nikon 0x9203 payload: 384-byte binary LV header + JPEG
        let mut nikon_payload = vec![0x55u8; 384];
        nikon_payload.extend_from_slice(&sample_jpeg);
        let extracted_nikon = extract_live_view_jpeg(&nikon_payload, TetherVendor::Nikon)
            .expect("Nikon 384-byte header Live View JPEG should be extracted");
        assert_eq!(extracted_nikon, sample_jpeg.as_slice());

        // 3. Canon 0x9153 EVF TLV payload: [rec_len, rec_type=1, jpeg...] + [rec_len=16, rec_type=3, metadata...]
        let mut canon_payload = Vec::new();
        let rec1_len = (8 + sample_jpeg.len()) as u32;
        canon_payload.extend_from_slice(&rec1_len.to_le_bytes());
        canon_payload.extend_from_slice(&1u32.to_le_bytes());
        canon_payload.extend_from_slice(&sample_jpeg);
        // Trailing histogram TLV record that contains random 0xFF 0xD9 bytes — parser must NOT include it!
        canon_payload.extend_from_slice(&16u32.to_le_bytes());
        canon_payload.extend_from_slice(&3u32.to_le_bytes());
        canon_payload.extend_from_slice(&[1, 2, 3, 4, 5, 6, 0xFF, 0xD9]);

        let extracted_canon = extract_live_view_jpeg(&canon_payload, TetherVendor::Canon)
            .expect("Canon TLV EVF JPEG should be extracted cleanly without trailing TLV records");
        assert_eq!(extracted_canon, sample_jpeg.as_slice());

        // 4. Truncated / non-JPEG buffer returns None cleanly
        assert!(extract_live_view_jpeg(&[0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07], TetherVendor::Sony).is_none());
    }

    #[test]
    fn test_ptp_object_info_parser_preserves_raw_and_jpeg_filenames() {
        let info_arw = build_ptp_object_info_bytes(0xB002, 48_250_112, "DSC04812.ARW");
        let (name, size, fmt) =
            parse_ptp_object_info_filename_and_size(&info_arw).expect("Should parse ARW ObjectInfo");
        assert_eq!(name, "DSC04812.ARW");
        assert_eq!(size, 48_250_112);
        assert_eq!(fmt, 0xB002);

        let info_cr3 = build_ptp_object_info_bytes(0xB103, 31_104_000, "IMG_0094.CR3");
        let (cr3_name, cr3_size, _) =
            parse_ptp_object_info_filename_and_size(&info_cr3).expect("Should parse CR3 ObjectInfo");
        assert_eq!(cr3_name, "IMG_0094.CR3");
        assert_eq!(cr3_size, 31_104_000);
    }
}

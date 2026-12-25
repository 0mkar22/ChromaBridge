use crate::tether::types::{PtpTransport, TetherVendor, PTP_OP_GET_DEVICE_PROP_VALUE};
use std::io::Read;
use std::path::Path;

/// Magic prefix (`"CBL"`) prepended to binary USB Live View frames over Tauri IPC `Channel`
/// so clockwise camera rotation (`0 | 90 | 180 | 270`) travels with each frame at zero JSON/base64 cost.
pub const LIVE_VIEW_ENVELOPE_MAGIC: [u8; 3] = [b'C', b'B', b'L'];

/// Nikon `PTP_DPC_NIKON_CameraOrientation` (`0xD10E`: `0=0°, 1=270° CW, 2=180°, 3=90° CW` / grip-up/down).
const PTP_PROP_NIKON_CAMERA_ORIENTATION: u32 = 0xD10E;

/// Packs a raw JPEG frame with a 4-byte `[b'C', b'B', b'L', rot_code]` envelope.
pub fn pack_live_view_frame_envelope(jpeg_bytes: &[u8], rotation_deg: u16) -> Vec<u8> {
    let rot_code: u8 = match rotation_deg % 360 {
        90 => 1,
        180 => 2,
        270 => 3,
        _ => 0,
    };
    let mut out = Vec::with_capacity(4 + jpeg_bytes.len());
    out.extend_from_slice(&LIVE_VIEW_ENVELOPE_MAGIC);
    out.push(rot_code);
    out.extend_from_slice(jpeg_bytes);
    out
}

/// Unpacks a `CBL`-prefixed Live View buffer into `(rotation_deg, jpeg_slice)`.
/// Falls back to `(0, buf)` if no `CBL` prefix is present.
pub fn unpack_live_view_frame_envelope(buf: &[u8]) -> (u16, &[u8]) {
    if buf.len() > 4 && buf[0..3] == LIVE_VIEW_ENVELOPE_MAGIC {
        let deg = match buf[3] {
            1 => 90,
            2 => 180,
            3 => 270,
            _ => 0,
        };
        (deg, &buf[4..])
    } else {
        (0, buf)
    }
}

/// Maps standard EXIF Orientation tag (`0x0112`, values `1..=8`) to clockwise upright rotation degrees.
#[inline]
pub fn exif_tag_to_clockwise_deg(code: u16) -> Option<u16> {
    match code {
        1 | 2 => Some(0),
        3 | 4 => Some(180),
        5 | 6 => Some(90),
        7 | 8 => Some(270),
        _ => None,
    }
}

/// Normalizes PTP or vendor orientation property integers (`0/90/180/270` or EXIF `1/3/6/8`) to clockwise degrees.
pub fn normalize_ptp_orientation_value(raw: u16) -> Option<u16> {
    match raw {
        0 => Some(0),
        90 => Some(90),
        180 => Some(180),
        270 => Some(270),
        code => exif_tag_to_clockwise_deg(code),
    }
}

/// Maps Nikon `0xD10E` (`PTP_DPC_NIKON_CameraOrientation`: `0..=3` or degree values) to clockwise upright degrees.
pub fn normalize_nikon_d10e_orientation(raw: u16) -> Option<u16> {
    match raw {
        0 => Some(0),
        // 1 = Portrait grip-up (camera rotated 90° CCW -> right side of sensor is top -> rotate 270° CW)
        1 => Some(270),
        // 2 = Portrait grip-down or upside-down depending on Z/D generation; 180° in standard Nikon MTP spec,
        // wait: in Nikon MTP spec: 0=0°, 1=270° (90° CCW), 2=90° (90° CW), 3=180°
        2 => Some(90),
        3 => Some(180),
        90 | 180 | 270 => Some(raw),
        _ => None,
    }
}

/// Pure-Rust JPEG `APP1` EXIF parser for tag `0x0112` (`Orientation`).
/// Supports both Little-Endian (`II`) and Big-Endian (`MM`) TIFF headers and stops at SOS (`0xFF 0xDA`).
pub fn parse_jpeg_exif_orientation_deg(jpeg: &[u8]) -> Option<u16> {
    if jpeg.len() < 14 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return None;
    }

    let mut pos = 2usize;
    while pos + 4 <= jpeg.len() {
        if jpeg[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos < jpeg.len() && jpeg[pos] == 0xFF {
            pos += 1;
        }
        if pos >= jpeg.len() {
            break;
        }
        let marker = jpeg[pos];
        pos += 1;

        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }

        if pos + 2 > jpeg.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([jpeg[pos], jpeg[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > jpeg.len() {
            break;
        }

        let seg_data = &jpeg[pos + 2..pos + seg_len];
        if marker == 0xE1 && seg_data.len() >= 14 && &seg_data[0..6] == b"Exif\0\0" {
            if let Some(deg) = parse_tiff_ifd0_orientation(&seg_data[6..]) {
                return Some(deg);
            }
        }

        pos += seg_len;
    }

    None
}

/// Parses EXIF/TIFF Orientation (`0x0112`) from either JPEG (`0xFF 0xD8`) or TIFF-based Camera RAW
/// (`II*\0` / `MM\0*`, e.g. Sony `.ARW`, Nikon `.NEF`, Canon `.CR2`, `.DNG`, or embedded `Exif\0\0` block).
pub fn parse_any_image_bytes_orientation_deg(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return parse_jpeg_exif_orientation_deg(bytes);
    }
    if bytes.starts_with(b"II\x2A\x00") || bytes.starts_with(b"MM\x00\x2A") {
        return parse_tiff_ifd0_orientation(bytes);
    }
    // Canon CR3 / ISO BMFF `CMT1` TIFF box fallback within first 64 KB
    let scan_len = bytes.len().min(65536);
    let head = &bytes[..scan_len];
    if let Some(pos) = head.windows(6).position(|w| w == b"Exif\0\0") {
        if let Some(deg) = parse_tiff_ifd0_orientation(&head[pos + 6..]) {
            return Some(deg);
        }
    }
    if let Some(pos) = head
        .windows(8)
        .position(|w| &w[0..4] == b"CMT1" && (&w[4..8] == b"II\x2A\x00" || &w[4..8] == b"MM\x00\x2A"))
    {
        if let Some(deg) = parse_tiff_ifd0_orientation(&head[pos + 4..]) {
            return Some(deg);
        }
    }
    None
}

/// Checks if an on-disk photo or RAW file already carries a non-zero EXIF/TIFF orientation tag
/// (so manual Live View rotation overrides don't double-rotate camera-oriented RAW/JPEGs).
pub fn file_has_non_zero_exif_orientation(path: &Path) -> bool {
    let Ok(f) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = Vec::with_capacity(65536);
    if f.take(65536).read_to_end(&mut buf).is_err() {
        return false;
    }
    matches!(
        parse_any_image_bytes_orientation_deg(&buf),
        Some(deg) if deg % 360 != 0
    )
}

fn parse_tiff_ifd0_orientation(tiff: &[u8]) -> Option<u16> {
    if tiff.len() < 8 {
        return None;
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };

    let read_u16 = |off: usize| -> Option<u16> {
        let b = tiff.get(off..off + 2)?;
        Some(if little_endian {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        })
    };

    let read_u32 = |off: usize| -> Option<u32> {
        let b = tiff.get(off..off + 4)?;
        Some(if little_endian {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        })
    };

    if read_u16(2)? != 0x002A {
        return None;
    }

    let ifd0_off = read_u32(4)? as usize;
    let entry_count = read_u16(ifd0_off)? as usize;
    let entries_start = ifd0_off.checked_add(2)?;

    for i in 0..entry_count.min(128) {
        let entry_off = entries_start.checked_add(i.checked_mul(12)?)?;
        if entry_off + 12 > tiff.len() {
            break;
        }
        let tag = read_u16(entry_off)?;
        if tag == 0x0112 {
            let field_type = read_u16(entry_off + 2)?;
            let raw_val = match field_type {
                1 => tiff[entry_off + 8] as u16,
                3 => read_u16(entry_off + 8)?,
                4 => (read_u32(entry_off + 8)? & 0xFFFF) as u16,
                _ => read_u16(entry_off + 8)?,
            };
            return exif_tag_to_clockwise_deg(raw_val);
        }
    }

    None
}

/// Detects the clockwise rotation (`0`, `90`, `180`, or `270`) required to orient a live camera frame upright:
/// 1. Checks embedded EXIF `0x0112` orientation first if present.
/// 2. On Windows 10/11, runs the OS-built-in `Windows.Media.FaceAnalysis.FaceDetector` across `[0°, 90°, 270°, 180°]`
///    on a downsampled `Gray8` thumbnail (~4–8 ms total, 100% offline, zero external models) so UVC webcams,
///    HDMI capture cards, and EVF streams without gyro tags auto-rotate upright whenever a subject is in frame.
/// Returns `None` when no EXIF tag or unambiguous upright face is detected so callers preserve the current angle smoothly.
pub fn detect_upright_frame_rotation_deg(image_bytes: &[u8]) -> Option<u16> {
    if let Some(exif_deg) = parse_jpeg_exif_orientation_deg(image_bytes) {
        return Some(exif_deg);
    }

    #[cfg(target_os = "windows")]
    {
        detect_upright_face_rotation_windows(image_bytes)
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
fn detect_upright_face_rotation_windows(image_bytes: &[u8]) -> Option<u16> {
    use image::imageops::{resize, rotate180, rotate270, rotate90, FilterType};
    use image::GrayImage;
    use std::sync::OnceLock;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::FaceAnalysis::FaceDetector;
    use windows::Storage::Streams::DataWriter;

    static DETECTOR: OnceLock<Option<FaceDetector>> = OnceLock::new();
    let detector = DETECTOR
        .get_or_init(|| {
            if !FaceDetector::IsSupported().unwrap_or(false) {
                return None;
            }
            if !FaceDetector::IsBitmapPixelFormatSupported(BitmapPixelFormat::Gray8)
                .unwrap_or(false)
            {
                return None;
            }
            FaceDetector::CreateAsync().ok()?.join().ok()
        })
        .as_ref()?;

    let dyn_img = image::load_from_memory(image_bytes).ok()?;
    let gray_full = dyn_img.to_luma8();
    let (w, h) = gray_full.dimensions();
    if w < 48 || h < 48 {
        return None;
    }

    // Downsample to <= 320px max edge for fast (~2ms per angle) WinRT SIMD face detection
    let max_edge = w.max(h);
    let base_gray: GrayImage = if max_edge > 320 {
        let scale = 320.0 / (max_edge as f32);
        let dw = ((w as f32) * scale).round().max(48.0) as u32;
        let dh = ((h as f32) * scale).round().max(48.0) as u32;
        resize(&gray_full, dw, dh, FilterType::Triangle)
    } else {
        gray_full
    };

    let score_gray = |img: &GrayImage| -> u64 {
        let (iw, ih) = img.dimensions();
        let Ok(writer) = DataWriter::new() else {
            return 0;
        };
        if writer.WriteBytes(img.as_raw()).is_err() {
            return 0;
        }
        let Ok(ibuf) = writer.DetachBuffer() else {
            return 0;
        };
        let Ok(bmp) = SoftwareBitmap::Create(BitmapPixelFormat::Gray8, iw as i32, ih as i32) else {
            return 0;
        };
        if bmp.CopyFromBuffer(&ibuf).is_err() {
            return 0;
        }
        let Ok(op) = detector.DetectFacesAsync(&bmp) else {
            return 0;
        };
        let Ok(faces) = op.join() else {
            return 0;
        };
        let count = faces.Size().unwrap_or(0);
        let mut max_area = 0u64;
        for i in 0..count {
            if let Ok(face) = faces.GetAt(i) {
                if let Ok(bounds) = face.FaceBox() {
                    let area = (bounds.Width as u64) * (bounds.Height as u64);
                    if area > max_area {
                        max_area = area;
                    }
                }
            }
        }
        let _ = bmp.Close();
        let _ = writer.Close();
        max_area
    };

    let g90 = rotate90(&base_gray);
    let g270 = rotate270(&base_gray);
    let g180 = rotate180(&base_gray);

    let candidates: [(u16, u64); 4] = [
        (0, score_gray(&base_gray)),
        (90, score_gray(&g90)),
        (270, score_gray(&g270)),
        (180, score_gray(&g180)),
    ];

    let mut best_deg = 0u16;
    let mut best_area = 0u64;
    let mut second_area = 0u64;

    for &(deg, area) in &candidates {
        if area > best_area {
            second_area = best_area;
            best_area = area;
            best_deg = deg;
        } else if area > second_area {
            second_area = area;
        }
    }

    // Require non-trivial face size (>= 24x24 px on 320px probe) and clear dominance over runner-up angle
    if best_area >= 576 && (second_area == 0 || best_area * 10 >= second_area * 13) {
        Some(best_deg)
    } else {
        None
    }
}

/// Stateful non-intrusive orientation tracker for a connected USB PTP camera:
/// 1. Checks embedded EXIF `0x0112` on every Live View JPEG first (zero extra USB traffic).
/// 2. Probes Nikon `0xD10E` (`CameraOrientation`) once and polls at ~1.5 Hz if supported.
/// 3. Falls back to throttled OS upright-face auto-detection (~1.5 Hz with 2-vote hysteresis) for bodies
///    whose EVF stream omits EXIF/PTP gyro metadata (such as Sony `0xFFFFC002`).
pub struct PtpOrientationTracker {
    vendor: TetherVendor,
    last_deg: u16,
    pending_face_deg: Option<u16>,
    nikon_prop_supported: Option<bool>,
    frames_since_poll: usize,
}

impl PtpOrientationTracker {
    pub fn new(vendor: TetherVendor) -> Self {
        Self {
            vendor,
            last_deg: 0,
            pending_face_deg: None,
            nikon_prop_supported: if vendor == TetherVendor::Nikon {
                None
            } else {
                // Only probe Nikon's 0xD10E on Nikon bodies so Sony/Canon firmware is never touched by unknown prop reads
                Some(false)
            },
            frames_since_poll: 0,
        }
    }

    /// Updates tracked camera orientation immediately when a captured full-res JPEG/RAW carries gyro EXIF `0x0112`.
    pub fn observe_captured_photo(&mut self, photo_bytes: &[u8]) -> Option<u16> {
        let _ = self.vendor;
        if let Some(deg) = parse_any_image_bytes_orientation_deg(photo_bytes) {
            self.last_deg = deg;
            self.pending_face_deg = None;
            return Some(deg);
        }
        None
    }

    pub fn detect_for_frame(
        &mut self,
        jpeg_bytes: &[u8],
        transport: Option<&mut dyn PtpTransport>,
    ) -> u16 {
        if let Some(deg) = parse_jpeg_exif_orientation_deg(jpeg_bytes) {
            self.last_deg = deg;
            self.pending_face_deg = None;
            return deg;
        }

        self.frames_since_poll = self.frames_since_poll.wrapping_add(1);
        if self.nikon_prop_supported.is_some() && self.frames_since_poll < 15 {
            return self.last_deg;
        }
        self.frames_since_poll = 0;

        if let Some(tp) = transport {
            match self.nikon_prop_supported {
                None => {
                    let mut supported = false;
                    if let Ok(resp) = tp
                        .cmd_read_data(PTP_OP_GET_DEVICE_PROP_VALUE, &[PTP_PROP_NIKON_CAMERA_ORIENTATION])
                    {
                        if resp.is_ok() && !resp.data.is_empty() && resp.data.len() <= 2 {
                            let val = if resp.data.len() == 2 {
                                u16::from_le_bytes([resp.data[0], resp.data[1]])
                            } else {
                                resp.data[0] as u16
                            };
                            if let Some(deg) = normalize_nikon_d10e_orientation(val) {
                                self.last_deg = deg;
                                supported = true;
                            }
                        }
                    }
                    self.nikon_prop_supported = Some(supported);
                    if supported {
                        return self.last_deg;
                    }
                }
                Some(true) => {
                    if let Ok(resp) = tp
                        .cmd_read_data(PTP_OP_GET_DEVICE_PROP_VALUE, &[PTP_PROP_NIKON_CAMERA_ORIENTATION])
                    {
                        if resp.is_ok() && !resp.data.is_empty() && resp.data.len() <= 2 {
                            let val = if resp.data.len() == 2 {
                                u16::from_le_bytes([resp.data[0], resp.data[1]])
                            } else {
                                resp.data[0] as u16
                            };
                            if let Some(deg) = normalize_nikon_d10e_orientation(val) {
                                self.last_deg = deg;
                                return deg;
                            }
                        }
                    }
                }
                Some(false) => {}
            }
        }

        // Fallback: OS upright-face auto-detection with 2-poll hysteresis so Live View rotates smoothly
        if let Some(face_deg) = detect_upright_frame_rotation_deg(jpeg_bytes) {
            if face_deg != self.last_deg {
                if self.pending_face_deg == Some(face_deg) {
                    self.last_deg = face_deg;
                    self.pending_face_deg = None;
                } else {
                    self.pending_face_deg = Some(face_deg);
                }
            } else {
                self.pending_face_deg = None;
            }
        }

        self.last_deg
    }
}

impl Default for PtpOrientationTracker {
    fn default() -> Self {
        Self::new(TetherVendor::GenericPtp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_exif_jpeg(orientation_code: u16, little_endian: bool) -> Vec<u8> {
        let mut tiff = Vec::new();
        if little_endian {
            tiff.extend_from_slice(b"II");
            tiff.extend_from_slice(&0x002Au16.to_le_bytes());
            tiff.extend_from_slice(&8u32.to_le_bytes());
            tiff.extend_from_slice(&1u16.to_le_bytes());
            tiff.extend_from_slice(&0x0112u16.to_le_bytes());
            tiff.extend_from_slice(&3u16.to_le_bytes());
            tiff.extend_from_slice(&1u32.to_le_bytes());
            tiff.extend_from_slice(&orientation_code.to_le_bytes());
            tiff.extend_from_slice(&0u16.to_le_bytes());
            tiff.extend_from_slice(&0u32.to_le_bytes());
        } else {
            tiff.extend_from_slice(b"MM");
            tiff.extend_from_slice(&0x002Au16.to_be_bytes());
            tiff.extend_from_slice(&8u32.to_be_bytes());
            tiff.extend_from_slice(&1u16.to_be_bytes());
            tiff.extend_from_slice(&0x0112u16.to_be_bytes());
            tiff.extend_from_slice(&3u16.to_be_bytes());
            tiff.extend_from_slice(&1u32.to_be_bytes());
            tiff.extend_from_slice(&orientation_code.to_be_bytes());
            tiff.extend_from_slice(&0u16.to_be_bytes());
            tiff.extend_from_slice(&0u32.to_be_bytes());
        }

        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let seg_len = (app1.len() + 2) as u16;

        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(&app1);
        jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x00, 0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn test_parse_jpeg_exif_orientation_little_and_big_endian() {
        assert_eq!(
            parse_jpeg_exif_orientation_deg(&build_minimal_exif_jpeg(1, true)),
            Some(0)
        );
        assert_eq!(
            parse_jpeg_exif_orientation_deg(&build_minimal_exif_jpeg(6, true)),
            Some(90)
        );
        assert_eq!(
            parse_jpeg_exif_orientation_deg(&build_minimal_exif_jpeg(3, false)),
            Some(180)
        );
        assert_eq!(
            parse_jpeg_exif_orientation_deg(&build_minimal_exif_jpeg(8, false)),
            Some(270)
        );
        assert_eq!(
            parse_jpeg_exif_orientation_deg(&[0xFF, 0xD8, 0xFF, 0xD9]),
            None
        );
    }

    #[test]
    fn test_cbl_envelope_roundtrip_and_nikon_ptp_normalization() {
        let sample = [0xFF, 0xD8, 0x11, 0x22, 0xFF, 0xD9];
        for &deg in &[0u16, 90, 180, 270] {
            let packed = pack_live_view_frame_envelope(&sample, deg);
            let (parsed_deg, slice) = unpack_live_view_frame_envelope(&packed);
            assert_eq!(parsed_deg, deg);
            assert_eq!(slice, &sample);
        }
        assert_eq!(normalize_nikon_d10e_orientation(0), Some(0));
        assert_eq!(normalize_nikon_d10e_orientation(1), Some(270));
        assert_eq!(normalize_nikon_d10e_orientation(2), Some(90));
        assert_eq!(normalize_nikon_d10e_orientation(3), Some(180));
        assert_eq!(normalize_ptp_orientation_value(270), Some(270));
        assert_eq!(normalize_ptp_orientation_value(6), Some(90));
    }

    #[test]
    fn test_winrt_face_orientation_detector_handles_arbitrary_images_cleanly() {
        // Blank / non-face image must return None cleanly without panicking or false-rotating
        let img = image::GrayImage::from_pixel(160, 120, image::Luma([128u8]));
        let mut buf = Vec::new();
        let mut cur = std::io::Cursor::new(&mut buf);
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut cur, image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(detect_upright_frame_rotation_deg(&buf), None);
    }
}

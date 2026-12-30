use crate::color_engine::RgbF32Image;
use crate::overlay_engine::{
    composite_overlays_post_lut, composite_overlays_with_qr_override, interpolate_qr_url,
    render_crisp_qr_card, OverlayConfig, PreparedOverlayCache, QrPlacementMode,
};
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};

pub const BOOTH_SHEET_WIDTH_300DPI: u32 = 1200; // 4.0 in * 300 DPI
pub const BOOTH_SHEET_HEIGHT_300DPI: u32 = 1800; // 6.0 in * 300 DPI
pub const BOOTH_STRIP_HALF_WIDTH_300DPI: u32 = 600; // 2.0 in * 300 DPI

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoBoothLayoutKind {
    #[default]
    SingleShot,
    TwoUp,
    FourUpGrid,
    #[serde(rename = "double_strip_3", alias = "double_strip3")]
    DoubleStrip3,
    DoubleStrip,
}

impl PhotoBoothLayoutKind {
    /// Number of unique camera poses required to complete a booth sequence.
    pub fn required_pose_count(self) -> usize {
        match self {
            Self::SingleShot => 1,
            Self::TwoUp => 2,
            Self::FourUpGrid => 4,
            Self::DoubleStrip3 => 3,
            Self::DoubleStrip => 4,
        }
    }

    pub fn is_double_strip(self) -> bool {
        matches!(self, Self::DoubleStrip3 | Self::DoubleStrip)
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::SingleShot => "Single Shot (4x6)",
            Self::TwoUp => "2-Up (4x6)",
            Self::FourUpGrid => "4-Up Grid (4x6)",
            Self::DoubleStrip3 => "Double Strip 3-Pose (2x6 x 2)",
            Self::DoubleStrip => "Double Strip 4-Pose (2x6 x 2)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoothSlotPlacement {
    /// 0-based pose index (`0..required_pose_count()`).
    pub pose_index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PhotoBoothSheetOptions {
    pub layout: PhotoBoothLayoutKind,
    /// Hex paper background color (`#FFFFFF` pure white or `#121212` matte black).
    pub background_hex: String,
    /// Draw subtle top/bottom center scissor guide ticks at `x = 600` on `DoubleStrip`.
    pub draw_center_cut_marks: bool,
}

impl Default for PhotoBoothSheetOptions {
    fn default() -> Self {
        Self {
            layout: PhotoBoothLayoutKind::TwoUp,
            background_hex: "#FFFFFF".to_string(),
            draw_center_cut_marks: true,
        }
    }
}

/// Computes exact `300 DPI` (`1200 x 1800`) pixel coordinates for all slot placements on a `4x6` sheet.
pub fn compute_booth_slot_placements_300dpi(
    layout: PhotoBoothLayoutKind,
) -> Vec<BoothSlotPlacement> {
    match layout {
        PhotoBoothLayoutKind::SingleShot => vec![BoothSlotPlacement {
            pose_index: 0,
            x: 0,
            y: 0,
            width: BOOTH_SHEET_WIDTH_300DPI,
            height: BOOTH_SHEET_HEIGHT_300DPI,
        }],
        PhotoBoothLayoutKind::TwoUp => {
            // 48px outer margin, 36px inter-slot gap, 144px bottom footer band:
            // 48 + 786 + 36 + 786 + 144 = 1800; 48 + 1104 + 48 = 1200
            let margin = 48u32;
            let gap = 36u32;
            let slot_w = 1104u32;
            let slot_h = 786u32;
            vec![
                BoothSlotPlacement {
                    pose_index: 0,
                    x: margin,
                    y: margin,
                    width: slot_w,
                    height: slot_h,
                },
                BoothSlotPlacement {
                    pose_index: 1,
                    x: margin,
                    y: margin + slot_h + gap,
                    width: slot_w,
                    height: slot_h,
                },
            ]
        }
        PhotoBoothLayoutKind::FourUpGrid => {
            // 48px outer margin, 28px col/row gutter, 144px bottom footer band:
            // X: 48 + 538 + 28 + 538 + 48 = 1200
            // Y: 48 + 790 + 28 + 790 + 144 = 1800
            let margin = 48u32;
            let gutter = 28u32;
            let slot_w = 538u32;
            let slot_h = 790u32;
            vec![
                BoothSlotPlacement {
                    pose_index: 0,
                    x: margin,
                    y: margin,
                    width: slot_w,
                    height: slot_h,
                },
                BoothSlotPlacement {
                    pose_index: 1,
                    x: margin + slot_w + gutter,
                    y: margin,
                    width: slot_w,
                    height: slot_h,
                },
                BoothSlotPlacement {
                    pose_index: 2,
                    x: margin,
                    y: margin + slot_h + gutter,
                    width: slot_w,
                    height: slot_h,
                },
                BoothSlotPlacement {
                    pose_index: 3,
                    x: margin + slot_w + gutter,
                    y: margin + slot_h + gutter,
                    width: slot_w,
                    height: slot_h,
                },
            ]
        }
        PhotoBoothLayoutKind::DoubleStrip3 => {
            // Two identical 3-pose 2x6 (600 x 1800) strips side-by-side on a 4x6 (1200 x 1800) sheet:
            // Within each 600px strip: 36px side padding -> 528px slot width (left x=36, right x=636)
            // Vertical: 36px top margin, 3 slots of 494px height, 2 gaps of 30px, 222px bottom footer:
            // 36 + 3*494 + 2*30 + 222 = 1800
            let inner_x = 36u32;
            let top_y = 36u32;
            let v_gap = 30u32;
            let slot_w = 528u32;
            let slot_h = 494u32;
            let mut placements = Vec::with_capacity(6);
            for pose_idx in 0..3usize {
                let y = top_y + (pose_idx as u32) * (slot_h + v_gap);
                placements.push(BoothSlotPlacement {
                    pose_index: pose_idx,
                    x: inner_x,
                    y,
                    width: slot_w,
                    height: slot_h,
                });
                placements.push(BoothSlotPlacement {
                    pose_index: pose_idx,
                    x: BOOTH_STRIP_HALF_WIDTH_300DPI + inner_x,
                    y,
                    width: slot_w,
                    height: slot_h,
                });
            }
            placements
        }
        PhotoBoothLayoutKind::DoubleStrip => {
            // Two identical 2x6 (600 x 1800) strips side-by-side on a 4x6 (1200 x 1800) sheet:
            // Within each 600px strip: 36px side padding -> 528px slot width (left x=36, right x=636)
            // Vertical: 36px top margin, 4 slots of 378px height, 3 gaps of 24px, 180px bottom footer:
            // 36 + 4*378 + 3*24 + 180 = 1800
            let inner_x = 36u32;
            let top_y = 36u32;
            let v_gap = 24u32;
            let slot_w = 528u32;
            let slot_h = 378u32;
            let mut placements = Vec::with_capacity(8);
            for pose_idx in 0..4usize {
                let y = top_y + (pose_idx as u32) * (slot_h + v_gap);
                placements.push(BoothSlotPlacement {
                    pose_index: pose_idx,
                    x: inner_x,
                    y,
                    width: slot_w,
                    height: slot_h,
                });
                placements.push(BoothSlotPlacement {
                    pose_index: pose_idx,
                    x: BOOTH_STRIP_HALF_WIDTH_300DPI + inner_x,
                    y,
                    width: slot_w,
                    height: slot_h,
                });
            }
            placements
        }
    }
}

fn parse_bg_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    [255, 255, 255]
}

/// Center-crops ("cover") an already-graded `RgbF32Image` to the exact target aspect ratio and Lanczos3-resizes it.
fn render_pose_cover_rgb8(pose: &RgbF32Image, target_w: u32, target_h: u32) -> RgbImage {
    let src_rgb = pose.to_rgb8_image();
    let sw = src_rgb.width().max(1);
    let sh = src_rgb.height().max(1);
    let target_aspect = (target_w.max(1) as f64) / (target_h.max(1) as f64);
    let src_aspect = (sw as f64) / (sh as f64);

    let (cx, cy, cw, ch) = if (src_aspect - target_aspect).abs() < 1e-4 {
        (0, 0, sw, sh)
    } else if src_aspect > target_aspect {
        let crop_w = ((sh as f64) * target_aspect).round().clamp(1.0, sw as f64) as u32;
        let offset_x = (sw - crop_w) / 2;
        (offset_x, 0, crop_w, sh)
    } else {
        let crop_h = ((sw as f64) / target_aspect).round().clamp(1.0, sh as f64) as u32;
        let offset_y = (sh - crop_h) / 2;
        (0, offset_y, sw, crop_h)
    };

    let cropped = imageops::crop_imm(&src_rgb, cx, cy, cw, ch).to_image();
    if cropped.width() == target_w && cropped.height() == target_h {
        cropped
    } else {
        imageops::resize(&cropped, target_w, target_h, FilterType::Lanczos3)
    }
}

fn draw_subtle_double_strip_cut_ticks(sheet: &mut RgbImage, bg: [u8; 3]) {
    let bg_luma = 0.299 * (bg[0] as f32) + 0.587 * (bg[1] as f32) + 0.114 * (bg[2] as f32);
    let tick_rgb = if bg_luma > 128.0 {
        Rgb([196, 196, 196])
    } else {
        Rgb([92, 92, 92])
    };
    let cx = BOOTH_STRIP_HALF_WIDTH_300DPI;
    if cx >= sheet.width() {
        return;
    }
    let h = sheet.height();
    // Subtle 20px dashed scissor ticks at the very top and bottom edges only
    for y in 0..22.min(h) {
        if (y / 3) % 2 == 0 {
            sheet.put_pixel(cx, y, tick_rgb);
        }
    }
    for y in h.saturating_sub(22)..h {
        if (y / 3) % 2 == 0 {
            sheet.put_pixel(cx, y, tick_rgb);
        }
    }
}

/// Assembles graded pose images onto a `300 DPI` (`1200 x 1800`) `4x6` composite sheet,
/// then composites any active custom PNG Booth Frame, Logo, and crisp Dynamic QR Code.
/// For `DoubleStrip` (`2x6 x 2`), automatically duplicates the QR stamp symmetrically onto both
/// `2x6` strip footers when anchor placement is used so each cut strip scans independently.
pub fn assemble_photobooth_sheet_300dpi(
    graded_poses: &[RgbF32Image],
    options: &PhotoBoothSheetOptions,
    overlay_cfg: Option<&OverlayConfig>,
    output_filename: &str,
    shot_index: usize,
) -> Result<(RgbaImage, Option<String>), String> {
    assemble_photobooth_sheet_300dpi_with_qr_override(
        graded_poses,
        options,
        overlay_cfg,
        output_filename,
        shot_index,
        None,
    )
}

pub fn assemble_photobooth_sheet_300dpi_with_qr_override(
    graded_poses: &[RgbF32Image],
    options: &PhotoBoothSheetOptions,
    overlay_cfg: Option<&OverlayConfig>,
    output_filename: &str,
    shot_index: usize,
    qr_url_override: Option<&str>,
) -> Result<(RgbaImage, Option<String>), String> {
    let required = options.layout.required_pose_count();
    if graded_poses.is_empty() {
        return Err("At least one captured pose is required to assemble a photo booth sheet.".to_string());
    }

    let bg = parse_bg_hex_rgb(&options.background_hex);
    let mut sheet_rgb = RgbImage::from_pixel(
        BOOTH_SHEET_WIDTH_300DPI,
        BOOTH_SHEET_HEIGHT_300DPI,
        Rgb(bg),
    );

    let placements = compute_booth_slot_placements_300dpi(options.layout);
    let mut resized_cache: Vec<Option<RgbImage>> = vec![None; required];

    for slot in &placements {
        let src_pose = &graded_poses[slot.pose_index.min(graded_poses.len() - 1)];
        let tile = if slot.pose_index < resized_cache.len() {
            if let Some(existing) = &resized_cache[slot.pose_index] {
                if existing.width() == slot.width && existing.height() == slot.height {
                    existing.clone()
                } else {
                    render_pose_cover_rgb8(src_pose, slot.width, slot.height)
                }
            } else {
                let rendered = render_pose_cover_rgb8(src_pose, slot.width, slot.height);
                resized_cache[slot.pose_index] = Some(rendered.clone());
                rendered
            }
        } else {
            render_pose_cover_rgb8(src_pose, slot.width, slot.height)
        };

        imageops::replace(&mut sheet_rgb, &tile, slot.x as i64, slot.y as i64);
    }

    if options.layout.is_double_strip() && options.draw_center_cut_marks {
        draw_subtle_double_strip_cut_ticks(&mut sheet_rgb, bg);
    }

    let clean_qr_override = qr_url_override.map(str::trim).filter(|s| !s.is_empty());
    let Some(ov) = overlay_cfg.filter(|c| {
        c.has_any_active_layer() || (c.enable_qr && clean_qr_override.is_some())
    }) else {
        let rgba = image::DynamicImage::ImageRgb8(sheet_rgb).to_rgba8();
        return Ok((rgba, None));
    };

    let sheet_f32 = RgbF32Image::from_dynamic_image(&image::DynamicImage::ImageRgb8(sheet_rgb));

    // Special handling for DoubleStrip (3-pose & 4-pose) + Anchor QR: composite Frame & Logo full-sheet,
    // then stamp symmetric crisp QR badges in both left [0..600] and right [600..1200] strip footers!
    let has_effective_qr =
        ov.enable_qr && (clean_qr_override.is_some() || !ov.qr_url_template.trim().is_empty());
    if options.layout.is_double_strip()
        && has_effective_qr
        && ov.qr_placement == QrPlacementMode::Anchor
    {
        let mut frame_logo_only = ov.clone();
        frame_logo_only.enable_qr = false;

        let mut canvas_rgba = if frame_logo_only.has_any_active_layer() {
            let cache = PreparedOverlayCache::prepare(frame_logo_only)?;
            let (rgba, _) =
                composite_overlays_post_lut(&sheet_f32, &cache, output_filename, shot_index)?;
            rgba
        } else {
            image::DynamicImage::ImageRgb8(sheet_f32.to_rgb8_image()).to_rgba8()
        };

        let resolved_url = match clean_qr_override {
            Some(ov_url) => ov_url.to_string(),
            None => interpolate_qr_url(&ov.qr_url_template, output_filename, shot_index, None),
        };
        let qr_px = ((BOOTH_STRIP_HALF_WIDTH_300DPI as f32)
            * (ov.qr_size_pct.clamp(12.0, 26.0) / 100.0))
            .round()
            .clamp(96.0, 148.0) as u32;
        let qr_card = render_crisp_qr_card(
            &resolved_url,
            qr_px,
            &ov.qr_fg_hex,
            &ov.qr_bg_hex,
            ov.qr_quiet_modules,
            ov.qr_rounded_card,
            ov.qr_ec_level,
        )?;

        let footer_top = placements
            .iter()
            .map(|s| s.y + s.height)
            .max()
            .unwrap_or(1620);
        let footer_h = BOOTH_SHEET_HEIGHT_300DPI.saturating_sub(footer_top);
        let qr_y = footer_top + footer_h.saturating_sub(qr_card.height()) / 2;
        let left_qr_x = (BOOTH_STRIP_HALF_WIDTH_300DPI.saturating_sub(qr_card.width())) / 2;
        let right_qr_x = BOOTH_STRIP_HALF_WIDTH_300DPI + left_qr_x;

        imageops::overlay(&mut canvas_rgba, &qr_card, left_qr_x as i64, qr_y as i64);
        imageops::overlay(&mut canvas_rgba, &qr_card, right_qr_x as i64, qr_y as i64);
        return Ok((canvas_rgba, Some(resolved_url)));
    }

    let cache = PreparedOverlayCache::prepare(ov.clone())?;
    composite_overlays_with_qr_override(
        &sheet_f32,
        &cache,
        output_filename,
        shot_index,
        clean_qr_override,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: &BoothSlotPlacement, b: &BoothSlotPlacement) -> bool {
        let ax2 = a.x + a.width;
        let ay2 = a.y + a.height;
        let bx2 = b.x + b.width;
        let by2 = b.y + b.height;
        a.x < bx2 && ax2 > b.x && a.y < by2 && ay2 > b.y
    }

    #[test]
    fn two_up_300dpi_layout_coordinates_and_bounds() {
        let slots = compute_booth_slot_placements_300dpi(PhotoBoothLayoutKind::TwoUp);
        assert_eq!(slots.len(), 2);
        assert_eq!(
            slots[0],
            BoothSlotPlacement {
                pose_index: 0,
                x: 48,
                y: 48,
                width: 1104,
                height: 786,
            }
        );
        assert_eq!(
            slots[1],
            BoothSlotPlacement {
                pose_index: 1,
                x: 48,
                y: 870,
                width: 1104,
                height: 786,
            }
        );
        assert!(!rects_overlap(&slots[0], &slots[1]));
        for s in &slots {
            assert!(s.x + s.width <= BOOTH_SHEET_WIDTH_300DPI);
            assert!(s.y + s.height <= BOOTH_SHEET_HEIGHT_300DPI);
        }
    }

    #[test]
    fn four_up_grid_300dpi_layout_coordinates_and_non_overlap() {
        let slots = compute_booth_slot_placements_300dpi(PhotoBoothLayoutKind::FourUpGrid);
        assert_eq!(slots.len(), 4);
        assert_eq!((slots[0].x, slots[0].y, slots[0].width, slots[0].height), (48, 48, 538, 790));
        assert_eq!((slots[1].x, slots[1].y, slots[1].width, slots[1].height), (614, 48, 538, 790));
        assert_eq!((slots[2].x, slots[2].y, slots[2].width, slots[2].height), (48, 866, 538, 790));
        assert_eq!((slots[3].x, slots[3].y, slots[3].width, slots[3].height), (614, 866, 538, 790));

        for i in 0..slots.len() {
            assert!(slots[i].x + slots[i].width <= BOOTH_SHEET_WIDTH_300DPI);
            assert!(slots[i].y + slots[i].height <= BOOTH_SHEET_HEIGHT_300DPI);
            for j in (i + 1)..slots.len() {
                assert!(!rects_overlap(&slots[i], &slots[j]));
            }
        }
    }

    #[test]
    fn double_strip_3_pose_2x6_center_cut_symmetry_at_300dpi() {
        let parsed: PhotoBoothLayoutKind =
            serde_json::from_str("\"double_strip_3\"").expect("deserialize double_strip_3");
        assert_eq!(parsed, PhotoBoothLayoutKind::DoubleStrip3);
        assert_eq!(
            serde_json::to_string(&PhotoBoothLayoutKind::DoubleStrip3).unwrap(),
            "\"double_strip_3\""
        );
        assert_eq!(PhotoBoothLayoutKind::DoubleStrip3.required_pose_count(), 3);
        let slots = compute_booth_slot_placements_300dpi(PhotoBoothLayoutKind::DoubleStrip3);
        assert_eq!(slots.len(), 6);

        for pose in 0..3 {
            let left = &slots[pose * 2];
            let right = &slots[pose * 2 + 1];
            assert_eq!(left.pose_index, pose);
            assert_eq!(right.pose_index, pose);
            assert_eq!(right.x, left.x + BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert_eq!(right.y, left.y);
            assert_eq!((left.width, left.height), (528, 494));
            assert!(left.x + left.width <= BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert!(right.x >= BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert!(right.x + right.width <= BOOTH_SHEET_WIDTH_300DPI);
            assert!(right.y + right.height <= BOOTH_SHEET_HEIGHT_300DPI);
        }
    }

    #[test]
    fn double_strip_2x6_center_cut_symmetry_at_300dpi() {
        let slots = compute_booth_slot_placements_300dpi(PhotoBoothLayoutKind::DoubleStrip);
        assert_eq!(slots.len(), 8);

        for pose in 0..4 {
            let left = &slots[pose * 2];
            let right = &slots[pose * 2 + 1];
            assert_eq!(left.pose_index, pose);
            assert_eq!(right.pose_index, pose);
            // Exact 600px (2.0 inch @ 300 DPI) horizontal translation so center-cutting at x=600 yields identical 2x6 strips
            assert_eq!(right.x, left.x + BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert_eq!(right.y, left.y);
            assert_eq!(right.width, left.width);
            assert_eq!(right.height, left.height);
            assert!(left.x + left.width <= BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert!(right.x >= BOOTH_STRIP_HALF_WIDTH_300DPI);
            assert!(right.x + right.width <= BOOTH_SHEET_WIDTH_300DPI);
            assert!(right.y + right.height <= BOOTH_SHEET_HEIGHT_300DPI);
        }
    }

    #[test]
    fn assemble_double_strip_produces_identical_left_and_right_pose_pixels() {
        let poses: Vec<RgbF32Image> = (0..4)
            .map(|i| {
                let v = (i as f32 + 1.0) * 0.2;
                RgbF32Image {
                    width: 64,
                    height: 48,
                    data: vec![v, 1.0 - v, 0.5].repeat(64 * 48),
                }
            })
            .collect();
        let opts = PhotoBoothSheetOptions {
            layout: PhotoBoothLayoutKind::DoubleStrip,
            background_hex: "#FFFFFF".to_string(),
            draw_center_cut_marks: false,
        };
        let (rgba, _) =
            assemble_photobooth_sheet_300dpi(&poses, &opts, None, "Booth_Test.jpg", 1).unwrap();
        assert_eq!(rgba.width(), 1200);
        assert_eq!(rgba.height(), 1800);

        // Verify center of each pose slot in left half matches right half shifted by +600px
        let slots = compute_booth_slot_placements_300dpi(PhotoBoothLayoutKind::DoubleStrip);
        for pose in 0..4 {
            let l = &slots[pose * 2];
            let cx = l.x + l.width / 2;
            let cy = l.y + l.height / 2;
            assert_eq!(rgba.get_pixel(cx, cy), rgba.get_pixel(cx + 600, cy));
        }
    }
}

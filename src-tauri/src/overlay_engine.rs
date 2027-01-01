use crate::color_engine::RgbF32Image;
use crate::state::overlay_presets_dir;
use base64::Engine as _;
use chrono::Local;
use image::imageops::{resize, FilterType};
use image::{ImageFormat, Rgba, RgbaImage};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use qrcode::{Color as QrColor, EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::Mutex;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor9 {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrPlacementMode {
    Anchor,
    CustomXy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrEcLevel {
    M,
    Q,
}

impl QrEcLevel {
    pub fn to_qrcode_ec(self) -> EcLevel {
        match self {
            QrEcLevel::M => EcLevel::M,
            QrEcLevel::Q => EcLevel::Q,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayConfig {
    pub enable_frame: bool,
    pub landscape_frame_path: Option<String>,
    pub portrait_frame_path: Option<String>,

    pub enable_logo: bool,
    pub logo_path: Option<String>,
    pub logo_anchor: Anchor9,
    /// 5%..=50% of image's shorter edge
    pub logo_scale_pct: f32,
    /// 0%..=15% of image's shorter edge
    pub logo_margin_pct: f32,
    /// 10%..=100%
    pub logo_opacity_pct: f32,

    pub enable_qr: bool,
    pub qr_url_template: String,
    pub qr_placement: QrPlacementMode,
    pub qr_anchor: Anchor9,
    /// 0%..=15% of image's shorter edge
    pub qr_margin_pct: f32,
    /// [X%, Y%] in 0..=100 box-clamped coordinates for Landscape photos
    pub qr_landscape_xy_pct: [f32; 2],
    /// [X%, Y%] in 0..=100 box-clamped coordinates for Portrait photos
    pub qr_portrait_xy_pct: [f32; 2],
    pub qr_separate_portrait_xy: bool,
    /// 6%..=22% of image's shorter edge
    pub qr_size_pct: f32,
    pub qr_fg_hex: String,
    pub qr_bg_hex: String,
    /// Minimum 2 modules quiet zone
    pub qr_quiet_modules: u32,
    pub qr_rounded_card: bool,
    pub qr_ec_level: QrEcLevel,

    /// Save an unframed, non-QR graded copy to `<Output>/Clean/`
    pub also_save_clean_copy: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enable_frame: false,
            landscape_frame_path: None,
            portrait_frame_path: None,
            enable_logo: false,
            logo_path: None,
            logo_anchor: Anchor9::BottomLeft,
            logo_scale_pct: 14.0,
            logo_margin_pct: 3.5,
            logo_opacity_pct: 92.0,
            enable_qr: false,
            qr_url_template: String::new(),
            qr_placement: QrPlacementMode::Anchor,
            qr_anchor: Anchor9::BottomRight,
            qr_margin_pct: 3.5,
            qr_landscape_xy_pct: [94.0, 92.0],
            qr_portrait_xy_pct: [92.0, 94.0],
            qr_separate_portrait_xy: false,
            qr_size_pct: 11.5,
            qr_fg_hex: "#000000".to_string(),
            qr_bg_hex: "#FFFFFF".to_string(),
            qr_quiet_modules: 2,
            qr_rounded_card: true,
            qr_ec_level: QrEcLevel::M,
            also_save_clean_copy: false,
        }
    }
}

impl OverlayConfig {
    pub fn has_any_active_layer(&self) -> bool {
        let has_frame = self.enable_frame
            && (self
                .landscape_frame_path
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
                || self
                    .portrait_frame_path
                    .as_ref()
                    .is_some_and(|s| !s.trim().is_empty()));
        let has_logo = self.enable_logo
            && self
                .logo_path
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty());
        let has_qr = self.enable_qr && !self.qr_url_template.trim().is_empty();
        has_frame || has_logo || has_qr
    }

    pub fn qr_template_is_static(&self) -> bool {
        let t = &self.qr_url_template;
        !t.contains("{filename}") && !t.contains("{stem}") && !t.contains("{index}")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayAssetPreview {
    pub path: String,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPreviewPayload {
    pub data_url: String,
    pub resolved_url: String,
    pub small_size_warning: bool,
    pub card_px: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrBooleanMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

/// Encodes a URL into a raw boolean QR matrix (`true` = dark module, `false` = light module)
/// so high-res 300-DPI canvas renderers (`EventQrCardModal`) can stamp exact integer
/// nearest-neighbor module blocks with zero anti-aliasing blur.
pub fn encode_qr_boolean_matrix(url: &str, ec_level: QrEcLevel) -> Result<QrBooleanMatrix, String> {
    let clean = url.trim();
    if clean.is_empty() {
        return Err("QR URL cannot be empty.".to_string());
    }
    let qr = QrCode::with_error_correction_level(clean.as_bytes(), ec_level.to_qrcode_ec())
        .map_err(|e| format!("Failed generating QR matrix: {e}"))?;
    let size = qr.width();
    let modules = qr
        .to_colors()
        .into_iter()
        .map(|c| c == QrColor::Dark)
        .collect();
    Ok(QrBooleanMatrix { size, modules })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPresetRecord {
    pub id: String,
    pub name: String,
    pub config: OverlayConfig,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPresetMeta {
    pub id: String,
    pub name: String,
    pub has_frame: bool,
    pub has_logo: bool,
    pub has_qr: bool,
}

/// Interpolates `{filename}`, `{stem}`, `{index}`, and `{date}` tokens for dynamic per-photo QR URLs.
/// `{filename}` and `{stem}` are URL-encoded safely while preserving safe `-`, `_`, `.` characters.
pub fn interpolate_qr_url(
    template: &str,
    file_name: &str,
    shot_index: usize,
    date_override: Option<&str>,
) -> String {
    let trimmed = template.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let path_obj = Path::new(file_name);
    let clean_name = path_obj
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file_name);
    let stem = path_obj
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(clean_name);

    let enc_filename = encode_url_segment(clean_name);
    let enc_stem = encode_url_segment(stem);
    let idx_str = format!("{:04}", shot_index.max(1));
    let date_str = date_override
        .map(|d| d.to_string())
        .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());

    trimmed
        .replace("{filename}", &enc_filename)
        .replace("{stem}", &enc_stem)
        .replace("{index}", &idx_str)
        .replace("{date}", &date_str)
}

fn encode_url_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            let mut buf = [0u8; 4];
            let slice = ch.encode_utf8(&mut buf);
            out.push_str(&utf8_percent_encode(slice, NON_ALPHANUMERIC).to_string());
        }
    }
    out
}

pub fn parse_hex_rgb(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    } else if s.len() == 3 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..1], 16),
            u8::from_str_radix(&s[1..2], 16),
            u8::from_str_radix(&s[2..3], 16),
        ) {
            return [r * 17, g * 17, b * 17];
        }
    }
    fallback
}

/// Renders a print-safe QR code card using **exact integer nearest-neighbor scaling**
/// (zero bilinear/Lanczos anti-aliasing blur) with at least `quiet_modules.max(2)` quiet zone.
pub fn render_crisp_qr_card(
    url: &str,
    target_card_px: u32,
    fg_hex: &str,
    bg_hex: &str,
    quiet_modules: u32,
    rounded_card: bool,
    ec_level: QrEcLevel,
) -> Result<RgbaImage, String> {
    if url.trim().is_empty() {
        return Err("QR URL cannot be empty.".to_string());
    }

    let qr = QrCode::with_error_correction_level(url.as_bytes(), ec_level.to_qrcode_ec())
        .map_err(|e| format!("Failed generating QR matrix: {e}"))?;

    let matrix_w = qr.width() as u32;
    let colors = qr.to_colors();
    let quiet = quiet_modules.clamp(2, 6);
    let total_modules = matrix_w + 2 * quiet;

    // Guarantee exact integer module size >= 1px so QR modules never suffer fractional blur
    let min_card = total_modules;
    let card_px = target_card_px.max(min_card);
    let module_px = (card_px / total_modules).max(1);
    let qr_draw_px = module_px * matrix_w;
    // Center the crisp integer matrix inside `card_px`, ensuring >= `quiet * module_px` margin on all 4 sides
    let offset = (card_px - qr_draw_px) / 2;

    let fg = parse_hex_rgb(fg_hex, [0, 0, 0]);
    let bg = parse_hex_rgb(bg_hex, [255, 255, 255]);
    // Subtle contrasting border color for rounded backing card
    let border_rgb = [
        ((bg[0] as u16 * 3 + fg[0] as u16) / 4) as u8,
        ((bg[1] as u16 * 3 + fg[1] as u16) / 4) as u8,
        ((bg[2] as u16 * 3 + fg[2] as u16) / 4) as u8,
    ];

    let mut card = RgbaImage::from_pixel(card_px, card_px, Rgba([bg[0], bg[1], bg[2], 255]));

    if rounded_card && card_px >= 20 {
        let radius = ((card_px as f32) * 0.075).round().clamp(3.0, 28.0);
        apply_rounded_card_mask_and_border(&mut card, radius, border_rgb);
    }

    // Stamp exact `module_px x module_px` nearest-neighbor blocks
    for my in 0..matrix_w {
        for mx in 0..matrix_w {
            if colors[(my * matrix_w + mx) as usize] == QrColor::Dark {
                let start_x = offset + mx * module_px;
                let start_y = offset + my * module_px;
                for py in start_y..(start_y + module_px) {
                    for px in start_x..(start_x + module_px) {
                        card.put_pixel(px, py, Rgba([fg[0], fg[1], fg[2], 255]));
                    }
                }
            }
        }
    }

    Ok(card)
}

fn apply_rounded_card_mask_and_border(card: &mut RgbaImage, radius: f32, border_rgb: [u8; 3]) {
    let w = card.width();
    let h = card.height();
    let r = radius;

    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let cx = if fx < r {
                r
            } else if fx > (w as f32 - r) {
                w as f32 - r
            } else {
                fx
            };
            let cy = if fy < r {
                r
            } else if fy > (h as f32 - r) {
                h as f32 - r
            } else {
                fy
            };

            let dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if dist > r + 0.5 {
                card.put_pixel(x, y, Rgba([0, 0, 0, 0]));
            } else if dist > r - 0.5 {
                let cov = ((r + 0.5 - dist).clamp(0.0, 1.0) * 255.0).round() as u8;
                card.put_pixel(x, y, Rgba([border_rgb[0], border_rgb[1], border_rgb[2], cov]));
            } else {
                let on_flat_edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                let on_curve_border = (fx != cx || fy != cy) && dist >= (r - 1.5);
                if on_flat_edge || on_curve_border {
                    let cur = card.get_pixel(x, y).0;
                    card.put_pixel(
                        x,
                        y,
                        Rgba([border_rgb[0], border_rgb[1], border_rgb[2], cur[3]]),
                    );
                }
            }
        }
    }
}

/// Computes exact `(x, y)` top-left pixel coordinates matching the frontend CSS preview layer 1:1.
pub fn compute_anchor_position(
    canvas_w: u32,
    canvas_h: u32,
    item_w: u32,
    item_h: u32,
    anchor: Anchor9,
    margin_pct: f32,
) -> (u32, u32) {
    let shorter = canvas_w.min(canvas_h) as f32;
    let margin = (shorter * (margin_pct.clamp(0.0, 20.0) / 100.0)).round() as u32;
    let max_x = canvas_w.saturating_sub(item_w);
    let max_y = canvas_h.saturating_sub(item_h);

    let x = match anchor {
        Anchor9::TopLeft | Anchor9::MiddleLeft | Anchor9::BottomLeft => margin.min(max_x),
        Anchor9::TopCenter | Anchor9::Center | Anchor9::BottomCenter => max_x / 2,
        Anchor9::TopRight | Anchor9::MiddleRight | Anchor9::BottomRight => {
            max_x.saturating_sub(margin)
        }
    };

    let y = match anchor {
        Anchor9::TopLeft | Anchor9::TopCenter | Anchor9::TopRight => margin.min(max_y),
        Anchor9::MiddleLeft | Anchor9::Center | Anchor9::MiddleRight => max_y / 2,
        Anchor9::BottomLeft | Anchor9::BottomCenter | Anchor9::BottomRight => {
            max_y.saturating_sub(margin)
        }
    };

    (x, y)
}

pub fn compute_custom_xy_position(
    canvas_w: u32,
    canvas_h: u32,
    item_w: u32,
    item_h: u32,
    xy_pct: [f32; 2],
) -> (u32, u32) {
    let max_x = canvas_w.saturating_sub(item_w) as f32;
    let max_y = canvas_h.saturating_sub(item_h) as f32;
    let x = ((xy_pct[0].clamp(0.0, 100.0) / 100.0) * max_x).round() as u32;
    let y = ((xy_pct[1].clamp(0.0, 100.0) / 100.0) * max_y).round() as u32;
    (x, y)
}

/// Thread-safe pre-decoded overlay asset & resized-buffer cache shared across Live Capture and Batch runs.
pub struct PreparedOverlayCache {
    pub config: OverlayConfig,
    landscape_frame: Option<RgbaImage>,
    portrait_frame: Option<RgbaImage>,
    logo: Option<RgbaImage>,
    resized_frames: Mutex<HashMap<(u32, u32), RgbaImage>>,
    resized_logos: Mutex<HashMap<u32, RgbaImage>>,
    static_qr_cache: Mutex<HashMap<u32, RgbaImage>>,
}

impl PreparedOverlayCache {
    pub fn prepare(config: OverlayConfig) -> Result<Self, String> {
        let landscape_frame = if config.enable_frame {
            load_optional_png(config.landscape_frame_path.as_deref())?
        } else {
            None
        };
        let portrait_frame = if config.enable_frame {
            load_optional_png(config.portrait_frame_path.as_deref())?
        } else {
            None
        };
        let logo = if config.enable_logo {
            load_optional_png(config.logo_path.as_deref())?
        } else {
            None
        };

        Ok(Self {
            config,
            landscape_frame,
            portrait_frame,
            logo,
            resized_frames: Mutex::new(HashMap::new()),
            resized_logos: Mutex::new(HashMap::new()),
            static_qr_cache: Mutex::new(HashMap::new()),
        })
    }

    fn get_scaled_frame(&self, canvas_w: u32, canvas_h: u32) -> Option<RgbaImage> {
        if !self.config.enable_frame {
            return None;
        }
        let is_landscape = canvas_w >= canvas_h;
        let src_frame = if is_landscape {
            self.landscape_frame
                .as_ref()
                .or(self.portrait_frame.as_ref())?
        } else {
            self.portrait_frame
                .as_ref()
                .or(self.landscape_frame.as_ref())?
        };

        if let Ok(guard) = self.resized_frames.lock() {
            if let Some(cached) = guard.get(&(canvas_w, canvas_h)) {
                return Some(cached.clone());
            }
        }

        let scaled = if src_frame.width() == canvas_w && src_frame.height() == canvas_h {
            src_frame.clone()
        } else {
            resize(src_frame, canvas_w, canvas_h, FilterType::Lanczos3)
        };

        if let Ok(mut guard) = self.resized_frames.lock() {
            // Bound cache to 8 distinct resolutions so mixed-aspect folders stay tiny in RAM
            if guard.len() >= 8 {
                guard.clear();
            }
            guard.insert((canvas_w, canvas_h), scaled.clone());
        }
        Some(scaled)
    }

    fn get_scaled_logo(&self, shorter_edge: u32) -> Option<RgbaImage> {
        if !self.config.enable_logo {
            return None;
        }
        let src_logo = self.logo.as_ref()?;
        let target_max = ((shorter_edge as f32)
            * (self.config.logo_scale_pct.clamp(5.0, 50.0) / 100.0))
            .round()
            .max(12.0) as u32;

        if let Ok(guard) = self.resized_logos.lock() {
            if let Some(cached) = guard.get(&target_max) {
                return Some(cached.clone());
            }
        }

        let lw = src_logo.width().max(1);
        let lh = src_logo.height().max(1);
        let (dst_w, dst_h) = if lw >= lh {
            let h = ((target_max as f32) * (lh as f32 / lw as f32)).round().max(1.0) as u32;
            (target_max, h)
        } else {
            let w = ((target_max as f32) * (lw as f32 / lh as f32)).round().max(1.0) as u32;
            (w, target_max)
        };

        let scaled = resize(src_logo, dst_w, dst_h, FilterType::Lanczos3);
        if let Ok(mut guard) = self.resized_logos.lock() {
            if guard.len() >= 8 {
                guard.clear();
            }
            guard.insert(target_max, scaled.clone());
        }
        Some(scaled)
    }

    fn get_or_render_qr(
        &self,
        shorter_edge: u32,
        file_name: &str,
        shot_index: usize,
        qr_url_override: Option<&str>,
    ) -> Result<Option<(RgbaImage, String)>, String> {
        if !self.config.enable_qr {
            return Ok(None);
        }

        let clean_override = qr_url_override
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if clean_override.is_none() && self.config.qr_url_template.trim().is_empty() {
            return Ok(None);
        }

        let resolved_url = match clean_override {
            Some(ov) => ov.to_string(),
            None => interpolate_qr_url(
                &self.config.qr_url_template,
                file_name,
                shot_index,
                None,
            ),
        };
        let target_card_px = ((shorter_edge as f32)
            * (self.config.qr_size_pct.clamp(6.0, 22.0) / 100.0))
            .round()
            .max(28.0) as u32;

        let is_static = clean_override.is_none() && self.config.qr_template_is_static();
        if is_static {
            if let Ok(guard) = self.static_qr_cache.lock() {
                if let Some(cached) = guard.get(&target_card_px) {
                    return Ok(Some((cached.clone(), resolved_url)));
                }
            }
        }

        let card = render_crisp_qr_card(
            &resolved_url,
            target_card_px,
            &self.config.qr_fg_hex,
            &self.config.qr_bg_hex,
            self.config.qr_quiet_modules,
            self.config.qr_rounded_card,
            self.config.qr_ec_level,
        )?;

        if is_static {
            if let Ok(mut guard) = self.static_qr_cache.lock() {
                guard.insert(target_card_px, card.clone());
            }
        }

        Ok(Some((card, resolved_url)))
    }
}

fn load_optional_png(path_opt: Option<&str>) -> Result<Option<RgbaImage>, String> {
    let Some(raw_path) = path_opt.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let p = Path::new(raw_path);
    if !p.exists() {
        return Err(format!("Overlay PNG '{}' does not exist.", p.display()));
    }
    let img = image::open(p)
        .map_err(|e| format!("Failed decoding overlay PNG '{}': {e}", p.display()))?;
    Ok(Some(img.to_rgba8()))
}

/// Composites overlays strictly **after** 3D LUT color grading so frame/logo brand colors
/// and QR high-contrast modules are never altered by the LUT:
/// Order: `(1) Full-Canvas PNG Frame` -> `(2) Positioned PNG Logo` -> `(3) Crisp Dynamic QR Code Stamp`.
pub fn composite_overlays_post_lut(
    graded: &RgbF32Image,
    cache: &PreparedOverlayCache,
    file_name: &str,
    shot_index: usize,
) -> Result<(RgbaImage, Option<String>), String> {
    composite_overlays_with_qr_override(graded, cache, file_name, shot_index, None)
}

/// Same post-LUT compositing order (`Frame -> Logo -> Crisp QR`), with an optional pre-claimed
/// Guest Delivery URL (`Google Drive` or `Local Wi-Fi`) overriding `qr_url_template` when `enable_qr` is active.
pub fn composite_overlays_with_qr_override(
    graded: &RgbF32Image,
    cache: &PreparedOverlayCache,
    file_name: &str,
    shot_index: usize,
    qr_url_override: Option<&str>,
) -> Result<(RgbaImage, Option<String>), String> {
    let canvas_w = graded.width;
    let canvas_h = graded.height;
    let shorter = canvas_w.min(canvas_h);

    let mut canvas = rgb_f32_to_rgba8(graded);

    // 1. Full-Canvas PNG Frame (Landscape vs Portrait matched automatically)
    if let Some(frame) = cache.get_scaled_frame(canvas_w, canvas_h) {
        alpha_blend_onto(&mut canvas, &frame, 0, 0, 1.0);
    }

    // 2. Positioned PNG Logo / Watermark
    if let Some(logo) = cache.get_scaled_logo(shorter) {
        let (lx, ly) = compute_anchor_position(
            canvas_w,
            canvas_h,
            logo.width(),
            logo.height(),
            cache.config.logo_anchor,
            cache.config.logo_margin_pct,
        );
        let opacity = (cache.config.logo_opacity_pct / 100.0).clamp(0.1, 1.0);
        alpha_blend_onto(&mut canvas, &logo, lx, ly, opacity);
    }

    // 3. Crisp Dynamic QR Code Stamp rendered LAST on top so frames never obscure scannable modules
    let mut resolved_qr_url = None;
    if let Some((qr_card, url)) =
        cache.get_or_render_qr(shorter, file_name, shot_index, qr_url_override)?
    {
        let (qx, qy) = match cache.config.qr_placement {
            QrPlacementMode::Anchor => compute_anchor_position(
                canvas_w,
                canvas_h,
                qr_card.width(),
                qr_card.height(),
                cache.config.qr_anchor,
                cache.config.qr_margin_pct,
            ),
            QrPlacementMode::CustomXy => {
                let xy = if canvas_h > canvas_w && cache.config.qr_separate_portrait_xy {
                    cache.config.qr_portrait_xy_pct
                } else {
                    cache.config.qr_landscape_xy_pct
                };
                compute_custom_xy_position(
                    canvas_w,
                    canvas_h,
                    qr_card.width(),
                    qr_card.height(),
                    xy,
                )
            }
        };
        alpha_blend_onto(&mut canvas, &qr_card, qx, qy, 1.0);
        resolved_qr_url = Some(url);
    }

    Ok((canvas, resolved_qr_url))
}

fn rgb_f32_to_rgba8(img: &RgbF32Image) -> RgbaImage {
    let mut buf = Vec::with_capacity((img.width as usize) * (img.height as usize) * 4);
    for px in img.data.chunks_exact(3) {
        buf.push((px[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        buf.push((px[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        buf.push((px[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        buf.push(255);
    }
    RgbaImage::from_raw(img.width, img.height, buf).expect("valid RgbaImage buffer")
}

/// Straight-alpha source-over compositing with optional opacity multiplier.
fn alpha_blend_onto(
    dst: &mut RgbaImage,
    src: &RgbaImage,
    offset_x: u32,
    offset_y: u32,
    opacity_scale: f32,
) {
    let dst_w = dst.width();
    let dst_h = dst.height();
    let src_w = src.width();
    let src_h = src.height();

    let max_y = src_h.min(dst_h.saturating_sub(offset_y));
    let max_x = src_w.min(dst_w.saturating_sub(offset_x));

    for sy in 0..max_y {
        for sx in 0..max_x {
            let sp = src.get_pixel(sx, sy).0;
            if sp[3] == 0 {
                continue;
            }
            let sa = ((sp[3] as f32) / 255.0) * opacity_scale;
            if sa <= 0.001 {
                continue;
            }
            if sa >= 0.999 {
                dst.put_pixel(offset_x + sx, offset_y + sy, Rgba([sp[0], sp[1], sp[2], 255]));
            } else {
                let dp = dst.get_pixel(offset_x + sx, offset_y + sy).0;
                let inv = 1.0 - sa;
                let r = ((sp[0] as f32) * sa + (dp[0] as f32) * inv + 0.5) as u8;
                let g = ((sp[1] as f32) * sa + (dp[1] as f32) * inv + 0.5) as u8;
                let b = ((sp[2] as f32) * sa + (dp[2] as f32) * inv + 0.5) as u8;
                dst.put_pixel(offset_x + sx, offset_y + sy, Rgba([r, g, b, 255]));
            }
        }
    }
}

pub fn encode_rgba_png_data_url(img: &RgbaImage) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut cursor = Cursor::new(&mut bytes);
    img.write_to(&mut cursor, ImageFormat::Png)
        .map_err(|e| format!("Failed encoding PNG preview: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:image/png;base64,{b64}"))
}

pub fn inspect_overlay_png_preview(path: &Path, max_edge: u32) -> Result<OverlayAssetPreview, String> {
    if !path.exists() {
        return Err(format!("PNG file '{}' not found.", path.display()));
    }
    let dyn_img = image::open(path)
        .map_err(|e| format!("Failed opening overlay PNG '{}': {e}", path.display()))?;
    let rgba = dyn_img.to_rgba8();
    let orig_w = rgba.width();
    let orig_h = rgba.height();
    let longest = orig_w.max(orig_h).max(1);
    let preview = if longest > max_edge {
        let scale = (max_edge as f32) / (longest as f32);
        let pw = ((orig_w as f32) * scale).round().max(1.0) as u32;
        let ph = ((orig_h as f32) * scale).round().max(1.0) as u32;
        resize(&rgba, pw, ph, FilterType::Triangle)
    } else {
        rgba
    };
    let data_url = encode_rgba_png_data_url(&preview)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("overlay.png")
        .to_string();

    Ok(OverlayAssetPreview {
        path: path.to_string_lossy().to_string(),
        file_name,
        width: orig_w,
        height: orig_h,
        data_url,
    })
}

// --- Saved Event Presets (copies PNG assets into `<app_data_dir>/overlay_presets/<id>/`) ---

pub fn save_event_overlay_preset(
    app_data_dir: &Path,
    name: &str,
    mut config: OverlayConfig,
) -> Result<OverlayPresetMeta, String> {
    let root = overlay_presets_dir(app_data_dir)?;
    let id = Uuid::new_v4().to_string();
    let preset_dir = root.join(&id);
    std::fs::create_dir_all(&preset_dir)
        .map_err(|e| format!("Failed creating preset directory: {e}"))?;

    config.landscape_frame_path = copy_asset_into_preset(
        config.landscape_frame_path.as_deref(),
        &preset_dir,
        "landscape_frame.png",
    )?;
    config.portrait_frame_path = copy_asset_into_preset(
        config.portrait_frame_path.as_deref(),
        &preset_dir,
        "portrait_frame.png",
    )?;
    config.logo_path =
        copy_asset_into_preset(config.logo_path.as_deref(), &preset_dir, "logo.png")?;

    let clean_name = if name.trim().is_empty() {
        "Event Preset".to_string()
    } else {
        name.trim().to_string()
    };

    let record = OverlayPresetRecord {
        id: id.clone(),
        name: clean_name.clone(),
        config: config.clone(),
    };
    let json = serde_json::to_string_pretty(&record)
        .map_err(|e| format!("Failed serializing overlay preset: {e}"))?;
    std::fs::write(preset_dir.join("preset.json"), json)
        .map_err(|e| format!("Failed saving preset.json: {e}"))?;

    Ok(build_preset_meta(&record))
}

fn copy_asset_into_preset(
    src_opt: Option<&str>,
    preset_dir: &Path,
    dest_name: &str,
) -> Result<Option<String>, String> {
    let Some(raw) = src_opt.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let src = Path::new(raw);
    if !src.exists() {
        return Ok(None);
    }
    let dst = preset_dir.join(dest_name);
    std::fs::copy(src, &dst)
        .map_err(|e| format!("Failed copying preset PNG '{}': {e}", src.display()))?;
    Ok(Some(dst.to_string_lossy().to_string()))
}

fn build_preset_meta(rec: &OverlayPresetRecord) -> OverlayPresetMeta {
    OverlayPresetMeta {
        id: rec.id.clone(),
        name: rec.name.clone(),
        has_frame: rec.config.enable_frame
            && (rec.config.landscape_frame_path.is_some()
                || rec.config.portrait_frame_path.is_some()),
        has_logo: rec.config.enable_logo && rec.config.logo_path.is_some(),
        has_qr: rec.config.enable_qr && !rec.config.qr_url_template.trim().is_empty(),
    }
}

pub fn list_event_overlay_presets(app_data_dir: &Path) -> Result<Vec<OverlayPresetMeta>, String> {
    let root = overlay_presets_dir(app_data_dir)?;
    let mut out = Vec::new();
    let entries = std::fs::read_dir(&root)
        .map_err(|e| format!("Failed reading overlay_presets dir: {e}"))?;
    for entry in entries.flatten() {
        let json_path = entry.path().join("preset.json");
        if json_path.exists() {
            if let Ok(raw) = std::fs::read_to_string(&json_path) {
                if let Ok(rec) = serde_json::from_str::<OverlayPresetRecord>(&raw) {
                    out.push(build_preset_meta(&rec));
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

pub fn load_event_overlay_preset(app_data_dir: &Path, id: &str) -> Result<OverlayConfig, String> {
    let clean_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let json_path = overlay_presets_dir(app_data_dir)?
        .join(&clean_id)
        .join("preset.json");
    let raw = std::fs::read_to_string(&json_path)
        .map_err(|e| format!("Overlay preset '{clean_id}' not found: {e}"))?;
    let rec: OverlayPresetRecord = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid overlay preset JSON: {e}"))?;
    Ok(rec.config)
}

pub fn delete_event_overlay_preset(app_data_dir: &Path, id: &str) -> Result<(), String> {
    let clean_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if clean_id.is_empty() {
        return Ok(());
    }
    let dir = overlay_presets_dir(app_data_dir)?.join(clean_id);
    if dir.exists() {
        std::fs::remove_dir_all(dir)
            .map_err(|e| format!("Failed deleting overlay preset directory: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_qr_url_token_interpolation() {
        let url = interpolate_qr_url(
            "https://gallery.example.com/gala/{date}/p/{stem}?file={filename}&n={index}",
            "Bride & Groom 01.JPG",
            42,
            Some("2026-12-24"),
        );
        assert_eq!(
            url,
            "https://gallery.example.com/gala/2026-12-24/p/Bride%20%26%20Groom%2001?file=Bride%20%26%20Groom%2001.JPG&n=0042"
        );
    }

    #[test]
    fn test_crisp_integer_qr_no_blur_and_quiet_zone() {
        let card = render_crisp_qr_card(
            "https://gallery.example.com/event/0042",
            220,
            "#000000",
            "#FFFFFF",
            2,
            false,
            QrEcLevel::M,
        )
        .unwrap();

        assert_eq!(card.width(), 220);
        assert_eq!(card.height(), 220);

        // Verify ZERO blurred intermediate grayscale pixels exist (every pixel is pure #000000 or pure #FFFFFF!)
        for px in card.pixels() {
            let [r, g, b, a] = px.0;
            assert_eq!(a, 255);
            assert!(
                (r == 0 && g == 0 && b == 0) || (r == 255 && g == 255 && b == 255),
                "found blurred non-binary QR pixel: {:?}",
                px.0
            );
        }

        // Verify outer quiet zone ring (at least 8px border around 220px card) is 100% pure white backing
        for i in 0..220 {
            for margin in 0..8 {
                assert_eq!(card.get_pixel(i, margin).0, [255, 255, 255, 255]);
                assert_eq!(card.get_pixel(i, 219 - margin).0, [255, 255, 255, 255]);
                assert_eq!(card.get_pixel(margin, i).0, [255, 255, 255, 255]);
                assert_eq!(card.get_pixel(219 - margin, i).0, [255, 255, 255, 255]);
            }
        }
    }

    #[test]
    fn test_landscape_portrait_frame_selection_and_qr_on_top() {
        let tmp = tempfile::tempdir().unwrap();
        let land_path = tmp.path().join("land.png");
        let port_path = tmp.path().join("port.png");

        // Landscape frame: pure red border/fill; Portrait frame: pure blue fill
        let land_png = RgbaImage::from_pixel(60, 40, Rgba([220, 20, 20, 255]));
        land_png.save(&land_path).unwrap();
        let port_png = RgbaImage::from_pixel(40, 60, Rgba([20, 40, 220, 255]));
        port_png.save(&port_path).unwrap();

        let cfg = OverlayConfig {
            enable_frame: true,
            landscape_frame_path: Some(land_path.to_string_lossy().to_string()),
            portrait_frame_path: Some(port_path.to_string_lossy().to_string()),
            enable_qr: true,
            qr_url_template: "https://example.com/{stem}".to_string(),
            qr_anchor: Anchor9::BottomRight,
            qr_margin_pct: 0.0,
            qr_size_pct: 22.0,
            qr_rounded_card: false,
            ..OverlayConfig::default()
        };

        let cache = PreparedOverlayCache::prepare(cfg).unwrap();

        // 1. Landscape image (300x200) -> picks red landscape frame, and stamps QR card on top in bottom-right!
        let land_img = RgbF32Image::new(300, 200, vec![0.5; 300 * 200 * 3]);
        let (out_land, qr_url) =
            composite_overlays_post_lut(&land_img, &cache, "shot_a.jpg", 1).unwrap();
        assert_eq!(qr_url.as_deref(), Some("https://example.com/shot_a"));
        // Top-left pixel has red landscape frame
        assert_eq!(out_land.get_pixel(5, 5).0, [220, 20, 20, 255]);
        // Bottom-right corner quiet-zone pixel has QR white backing card ON TOP of the red frame!
        assert_eq!(out_land.get_pixel(298, 198).0, [255, 255, 255, 255]);

        // 2. Portrait image (200x300) -> picks blue portrait frame!
        let port_img = RgbF32Image::new(200, 300, vec![0.5; 200 * 300 * 3]);
        let (out_port, _) =
            composite_overlays_post_lut(&port_img, &cache, "shot_b.jpg", 2).unwrap();
        assert_eq!(out_port.get_pixel(5, 5).0, [20, 40, 220, 255]);
        assert_eq!(out_port.get_pixel(198, 298).0, [255, 255, 255, 255]);
    }

    #[test]
    fn test_encode_qr_boolean_matrix_dimensions_and_finder_corners() {
        let mat = encode_qr_boolean_matrix(
            "https://drive.google.com/drive/folders/1EventAlbumXYZ",
            QrEcLevel::M,
        )
        .unwrap();
        assert!(mat.size >= 21);
        assert_eq!(mat.modules.len(), mat.size * mat.size);
        // Top-left, top-right, and bottom-left QR finder pattern outer corner modules are always dark
        assert!(mat.modules[0]);
        assert!(mat.modules[mat.size - 1]);
        assert!(mat.modules[(mat.size - 1) * mat.size]);
    }
}

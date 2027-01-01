pub mod google_drive;
pub mod local_server;

use crate::color_engine::RgbF32Image;
use crate::overlay_engine::{encode_rgba_png_data_url, render_crisp_qr_card, QrEcLevel};
use crate::session_manager::{load_session_in_dir, EventSession};
use base64::Engine as _;
use chrono::Utc;
use google_drive::{GDriveQrLinkMode, GDriveStatusSnapshot, GoogleDriveManager};
use image::codecs::jpeg::JpegEncoder;
use local_server::{LocalWifiServer, LocalWifiServerStatus, SharedWifiPhoto, DEFAULT_WIFI_PORT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const DELIVERY_CONFIG_FILENAME: &str = "delivery_config.json";
const MAX_WALL_HISTORY_ITEMS: usize = 36;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrDeliverySource {
    ManualTemplate,
    #[default]
    GoogleDrive,
    LocalWifi,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveWallConfig {
    pub event_title: String,
    pub show_logo_badge: bool,
    pub show_qr_card: bool,
    pub idle_slideshow_timeout_sec: u32,
    pub slideshow_interval_sec: u32,
}

impl Default for LiveWallConfig {
    fn default() -> Self {
        Self {
            event_title: String::new(),
            show_logo_badge: true,
            show_qr_card: true,
            idle_slideshow_timeout_sec: 20,
            slideshow_interval_sec: 6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuestDeliveryConfig {
    pub qr_source: QrDeliverySource,
    pub gdrive_auto_upload: bool,
    pub gdrive_link_mode: GDriveQrLinkMode,
    pub wifi_enabled: bool,
    pub wifi_port: u16,
    pub wifi_host_override: String,
    pub wifi_enable_gallery: bool,
    pub live_wall: LiveWallConfig,
}

impl Default for GuestDeliveryConfig {
    fn default() -> Self {
        Self {
            qr_source: QrDeliverySource::GoogleDrive,
            gdrive_auto_upload: false,
            gdrive_link_mode: GDriveQrLinkMode::FileView,
            wifi_enabled: false,
            wifi_port: DEFAULT_WIFI_PORT,
            wifi_host_override: String::new(),
            wifi_enable_gallery: true,
            live_wall: LiveWallConfig::default(),
        }
    }
}

impl GuestDeliveryConfig {
    pub fn sanitized(mut self) -> Self {
        if self.wifi_port == 0 {
            self.wifi_port = DEFAULT_WIFI_PORT;
        }
        self.wifi_host_override = self.wifi_host_override.trim().to_string();
        self.live_wall.event_title = self.live_wall.event_title.trim().to_string();
        self.live_wall.idle_slideshow_timeout_sec =
            self.live_wall.idle_slideshow_timeout_sec.clamp(10, 300);
        self.live_wall.slideshow_interval_sec =
            self.live_wall.slideshow_interval_sec.clamp(3, 60);
        self
    }

    pub fn load_from_dir(app_data_dir: &Path) -> Self {
        let p = app_data_dir.join(DELIVERY_CONFIG_FILENAME);
        std::fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str::<GuestDeliveryConfig>(&raw).ok())
            .map(GuestDeliveryConfig::sanitized)
            .unwrap_or_default()
    }

    pub fn save_to_dir(&self, app_data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("Failed creating app data directory: {e}"))?;
        let path = app_data_dir.join(DELIVERY_CONFIG_FILENAME);
        let raw = serde_json::to_string_pretty(&self.clone().sanitized())
            .map_err(|e| format!("Failed serializing delivery_config.json: {e}"))?;
        std::fs::write(path, raw).map_err(|e| format!("Failed writing delivery_config.json: {e}"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct PreparedShotDelivery {
    pub photo_id: String,
    pub claimed_drive_file_id: Option<String>,
    pub drive_folder_id: Option<String>,
    /// Passed to `composite_overlays_with_qr_override` when `qr_source` is `GoogleDrive` or `LocalWifi`.
    pub qr_url_override: Option<String>,
    /// Best available guest share URL (Google Drive or Local Wi-Fi) for the Guest Live Wall corner QR card.
    pub guest_share_url: Option<String>,
    pub fell_back_to_folder_offline: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveWallShotItem {
    pub photo_id: String,
    pub source_key: String,
    pub file_name: String,
    pub shot_index: usize,
    pub image_data_url: String,
    pub photo_url: Option<String>,
    pub qr_data_url: Option<String>,
    pub qr_url: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    pub captured_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveWallSnapshot {
    pub config: LiveWallConfig,
    pub effective_event_title: String,
    pub logo_data_url: Option<String>,
    pub latest_shot: Option<LiveWallShotItem>,
    pub slideshow_pool: Vec<LiveWallShotItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestDeliveryStatusPayload {
    pub config: GuestDeliveryConfig,
    pub gdrive: GDriveStatusSnapshot,
    pub wifi: LocalWifiServerStatus,
    pub active_event_drive_folder_id: Option<String>,
    pub active_event_drive_folder_name: Option<String>,
    pub active_event_drive_folder_url: Option<String>,
}

pub type LiveWallUpdateObserver = Arc<dyn Fn(&LiveWallShotItem) + Send + Sync>;
pub type FallbackWarningObserver = Arc<dyn Fn(&str) + Send + Sync>;

pub struct DeliveryCoordinator {
    app_data_dir: PathBuf,
    config: Mutex<GuestDeliveryConfig>,
    pub gdrive: Arc<GoogleDriveManager>,
    pub wifi: Arc<LocalWifiServer>,
    active_session_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    wall_history: Mutex<Vec<LiveWallShotItem>>,
    recent_qr_by_source: Mutex<HashMap<String, String>>,
    logo_data_url_cache: Mutex<Option<(String, String)>>,
    on_live_wall_shot: Mutex<Option<LiveWallUpdateObserver>>,
    on_fallback_warning: Mutex<Option<FallbackWarningObserver>>,
}

impl DeliveryCoordinator {
    pub fn new(
        app_data_dir: PathBuf,
        active_session_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    ) -> Arc<Self> {
        let mut initial_cfg = GuestDeliveryConfig::load_from_dir(&app_data_dir);
        // Always start Offline Local Wi-Fi server in the OFF state on fresh app launch so it never
        // auto-binds a LAN socket unprompted; operator toggles it ON explicitly for live events.
        initial_cfg.wifi_enabled = false;
        if initial_cfg.qr_source == QrDeliverySource::LocalWifi {
            initial_cfg.qr_source = QrDeliverySource::GoogleDrive;
        }
        // Heal legacy configs where `gdriveAutoUpload: true` was enabled while `qrSource` stayed `manual_template`
        if initial_cfg.gdrive_auto_upload && initial_cfg.qr_source == QrDeliverySource::ManualTemplate
        {
            initial_cfg.qr_source = QrDeliverySource::GoogleDrive;
            let _ = initial_cfg.save_to_dir(&app_data_dir);
        }
        let gdrive = GoogleDriveManager::new(app_data_dir.clone());

        let app_dir_for_rej = app_data_dir.clone();
        let wifi = LocalWifiServer::new(Arc::new(move |session_id_opt, source_key| {
            let Some(sid) = session_id_opt else {
                return false;
            };
            load_session_in_dir(&app_dir_for_rej, sid)
                .ok()
                .and_then(|sess| sess.photo_cull.get(source_key).copied())
                .map(|c| c.rejected)
                .unwrap_or(false)
        }));

        let coord = Arc::new(Self {
            app_data_dir,
            config: Mutex::new(initial_cfg),
            gdrive,
            wifi,
            active_session_resolver,
            wall_history: Mutex::new(Vec::new()),
            recent_qr_by_source: Mutex::new(HashMap::new()),
            logo_data_url_cache: Mutex::new(None),
            on_live_wall_shot: Mutex::new(None),
            on_fallback_warning: Mutex::new(None),
        });
        coord.sync_wifi_context();
        coord
    }

    pub fn set_live_wall_observer(&self, cb: LiveWallUpdateObserver) {
        if let Ok(mut g) = self.on_live_wall_shot.lock() {
            *g = Some(cb);
        }
    }

    pub fn set_fallback_warning_observer(&self, cb: FallbackWarningObserver) {
        if let Ok(mut g) = self.on_fallback_warning.lock() {
            *g = Some(cb);
        }
    }

    /// Clears the Guest Live Wall history when creating a New Event or switching Event Sessions
    /// so previous-event photos never appear on the TV/projector slideshow.
    pub fn reset_live_wall_history(&self) {
        if let Ok(mut hist) = self.wall_history.lock() {
            hist.clear();
        }
    }

    pub fn config(&self) -> GuestDeliveryConfig {
        self.config
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn load_active_session(&self) -> Option<EventSession> {
        let sid = (self.active_session_resolver)()?;
        load_session_in_dir(&self.app_data_dir, &sid).ok()
    }

    pub fn sync_wifi_context(&self) {
        let cfg = self.config();
        let sess = self.load_active_session();
        let title = if !cfg.live_wall.event_title.trim().is_empty() {
            cfg.live_wall.event_title.clone()
        } else {
            sess.as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "ChromaBridge Event Gallery".to_string())
        };
        self.wifi.set_gallery_and_event_context(
            cfg.wifi_enable_gallery,
            &title,
            sess.map(|s| s.id),
        );
    }

    pub fn update_config(self: &Arc<Self>, next: GuestDeliveryConfig) -> Result<GuestDeliveryStatusPayload, String> {
        let prev_auto_upload = self.config().gdrive_auto_upload;
        let mut clean = next.sanitized();
        // Turning ON Google Drive Auto-Upload automatically activates Per-Photo Google Drive QR links
        // unless the operator explicitly chose Offline Local Wi-Fi.
        if !prev_auto_upload
            && clean.gdrive_auto_upload
            && clean.qr_source == QrDeliverySource::ManualTemplate
        {
            clean.qr_source = QrDeliverySource::GoogleDrive;
        }

        // Start or stop the socket FIRST before persisting `wifi_enabled` so a failed bind never
        // leaves `wifi_enabled: true` stuck in `delivery_config.json`.
        if clean.wifi_enabled {
            let actual_port = self
                .wifi
                .start("0.0.0.0", clean.wifi_port, clean.wifi_enable_gallery)?;
            clean.wifi_port = actual_port;
        } else {
            self.wifi.stop();
        }

        clean.save_to_dir(&self.app_data_dir)?;
        {
            let mut g = self.config.lock().unwrap_or_else(|e| e.into_inner());
            *g = clean;
        }
        self.sync_wifi_context();
        Ok(self.status_payload())
    }

    pub fn status_payload(&self) -> GuestDeliveryStatusPayload {
        let cfg = self.config();
        let sess = self.load_active_session();
        GuestDeliveryStatusPayload {
            wifi: self.wifi.status(cfg.wifi_port, &cfg.wifi_host_override),
            gdrive: self.gdrive.snapshot(),
            config: cfg,
            active_event_drive_folder_id: sess.as_ref().and_then(|s| s.drive_folder_id.clone()),
            active_event_drive_folder_name: sess.as_ref().and_then(|s| s.drive_folder_name.clone()),
            active_event_drive_folder_url: sess.as_ref().and_then(|s| s.drive_folder_url.clone()),
        }
    }

    pub fn lookup_existing_qr_override(&self, source_key: &str) -> Option<String> {
        let key = source_key.trim();
        if key.is_empty() {
            return None;
        }
        self.recent_qr_by_source
            .lock()
            .ok()
            .and_then(|g| g.get(key).cloned())
    }

    /// Runs synchronously (< 1ms) right BEFORE overlay QR compositing so printed/saved photos receive
    /// a live Google Drive `fileId` URL or Offline Local Wi-Fi `/p/<photo_id>` URL without waiting for upload.
    pub fn prepare_for_shot(self: &Arc<Self>) -> PreparedShotDelivery {
        let photo_id = format!("p_{}", &Uuid::new_v4().simple().to_string()[..10]);
        let cfg = self.config();
        let sess = self.load_active_session();
        let folder_id = sess
            .as_ref()
            .and_then(|s| s.drive_folder_id.clone())
            .filter(|s| !s.trim().is_empty());

        let want_drive =
            cfg.qr_source == QrDeliverySource::GoogleDrive || cfg.gdrive_auto_upload;
        let mut claimed_drive_id = None;
        let mut drive_qr_url = None;
        let mut fell_back_offline = false;

        if want_drive {
            if let Some(fid) = folder_id.as_deref() {
                if let Ok(claimed) = self
                    .gdrive
                    .claim_instant_qr_target(cfg.gdrive_link_mode, fid)
                {
                    claimed_drive_id = claimed.claimed_file_id;
                    drive_qr_url = Some(claimed.qr_url);
                    fell_back_offline = claimed.fell_back_to_folder;
                }
            }
        }

        let wifi_url = if cfg.wifi_enabled || cfg.qr_source == QrDeliverySource::LocalWifi {
            Some(self.wifi.build_photo_url(
                &photo_id,
                &cfg.wifi_host_override,
                cfg.wifi_port,
            ))
        } else {
            None
        };

        let qr_url_override = match cfg.qr_source {
            QrDeliverySource::ManualTemplate => {
                // Even if legacy config said ManualTemplate, if gdrive_auto_upload is active and user has
                // no custom manual template typed, stamp the per-photo Drive URL automatically.
                if cfg.gdrive_auto_upload {
                    drive_qr_url.clone()
                } else {
                    None
                }
            }
            QrDeliverySource::GoogleDrive => drive_qr_url.clone(),
            QrDeliverySource::LocalWifi => wifi_url.clone(),
        };

        let guest_share_url = qr_url_override
            .clone()
            .or(drive_qr_url)
            .or(wifi_url);

        PreparedShotDelivery {
            photo_id,
            claimed_drive_file_id: claimed_drive_id,
            drive_folder_id: folder_id,
            qr_url_override,
            guest_share_url,
            fell_back_to_folder_offline: fell_back_offline,
        }
    }

    /// Invoked immediately AFTER a graded photo or Photo Booth sheet is written to disk:
    /// 1. Registers the photo in the Offline Local Wi-Fi Sharing Server (`/p/<photo_id>` & `/`).
    /// 2. Enqueues background Google Drive multipart upload (when enabled & folder linked).
    /// 3. Broadcasts `live-wall-update` to the Guest Live Wall window.
    pub fn finalize_saved_shot(
        self: &Arc<Self>,
        prepared: &PreparedShotDelivery,
        source_key: &str,
        saved_path: &Path,
        file_name: &str,
        shot_index: usize,
        overlay_resolved_qr_url: Option<&str>,
        overlay_logo_path: Option<&str>,
    ) {
        let cfg = self.config();
        let sess = self.load_active_session();
        let effective_title = if !cfg.live_wall.event_title.trim().is_empty() {
            cfg.live_wall.event_title.clone()
        } else {
            sess.as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "ChromaBridge Live Event".to_string())
        };

        self.wifi.set_gallery_and_event_context(
            cfg.wifi_enable_gallery,
            &effective_title,
            sess.as_ref().map(|s| s.id.clone()),
        );

        self.wifi.register_photo(SharedWifiPhoto {
            photo_id: prepared.photo_id.clone(),
            source_key: source_key.to_string(),
            file_path: saved_path.to_path_buf(),
            file_name: file_name.to_string(),
            shot_index,
            session_id: sess.as_ref().map(|s| s.id.clone()),
            event_title: effective_title,
            created_at: chrono::Local::now().format("%H:%M:%S").to_string(),
        });

        if cfg.gdrive_auto_upload || cfg.qr_source == QrDeliverySource::GoogleDrive {
            if let Some(folder_id) = prepared.drive_folder_id.as_deref() {
                let _ = self.gdrive.enqueue_upload(
                    &prepared.photo_id,
                    source_key,
                    saved_path,
                    file_name,
                    prepared.claimed_drive_file_id.clone(),
                    folder_id,
                );
            }
        }

        if let Some(logo_p) = overlay_logo_path.map(str::trim).filter(|s| !s.is_empty()) {
            self.cache_logo_if_needed(logo_p);
        }

        if prepared.fell_back_to_folder_offline {
            if let Ok(obs) = self.on_fallback_warning.lock() {
                if let Some(cb) = obs.as_ref() {
                    cb("Offline with 0 cached Google Drive IDs — QR fell back to Event Folder link.");
                }
            }
        }

        // Priority for Live Wall QR: use the exact per-photo `guest_share_url` (or stamped `overlay_resolved_qr_url`)
        let effective_qr_url = prepared
            .guest_share_url
            .clone()
            .or_else(|| {
                overlay_resolved_qr_url
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });

        if let Some(qr_u) = effective_qr_url.as_ref() {
            if let Ok(mut map) = self.recent_qr_by_source.lock() {
                if map.len() > 800 {
                    map.clear();
                }
                if !source_key.trim().is_empty() {
                    map.insert(source_key.trim().to_string(), qr_u.clone());
                }
                let saved_s = saved_path.to_string_lossy().to_string();
                map.insert(saved_s, qr_u.clone());
            }
        }

        if let Ok(wall_item) = build_live_wall_shot_item(
            &prepared.photo_id,
            source_key,
            saved_path,
            file_name,
            shot_index,
            effective_qr_url.as_deref(),
            sess.as_ref().map(|s| s.id.clone()),
        ) {
            {
                let mut hist = self.wall_history.lock().unwrap_or_else(|e| e.into_inner());
                hist.retain(|it| it.photo_id != wall_item.photo_id);
                hist.insert(0, wall_item.clone());
                hist.truncate(MAX_WALL_HISTORY_ITEMS);
            }
            if let Ok(obs) = self.on_live_wall_shot.lock() {
                if let Some(cb) = obs.as_ref() {
                    cb(&wall_item);
                }
            }
        }
    }

    fn cache_logo_if_needed(&self, logo_path: &str) {
        if let Ok(g) = self.logo_data_url_cache.lock() {
            if g.as_ref().is_some_and(|(p, _)| p == logo_path) {
                return;
            }
        }
        let p = Path::new(logo_path);
        let Ok(img) = image::open(p) else {
            return;
        };
        let thumb = img.thumbnail(320, 140).to_rgba8();
        if let Ok(url) = encode_rgba_png_data_url(&thumb) {
            if let Ok(mut g) = self.logo_data_url_cache.lock() {
                *g = Some((logo_path.to_string(), url));
            }
        }
    }

    pub fn live_wall_snapshot(&self, overlay_logo_path: Option<&str>) -> LiveWallSnapshot {
        if let Some(lp) = overlay_logo_path.map(str::trim).filter(|s| !s.is_empty()) {
            self.cache_logo_if_needed(lp);
        }
        let cfg = self.config();
        let sess = self.load_active_session();
        let effective_title = if !cfg.live_wall.event_title.trim().is_empty() {
            cfg.live_wall.event_title.clone()
        } else {
            sess.as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "ChromaBridge Live Wall".to_string())
        };

        let logo_data_url = self
            .logo_data_url_cache
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|(_, u)| u.clone()));

        let hist = self
            .wall_history
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let active_sid = sess.as_ref().map(|s| s.id.clone());
        let cull_map = sess.map(|s| s.photo_cull).unwrap_or_default();
        let session_filtered: Vec<LiveWallShotItem> = hist
            .into_iter()
            .filter(|it| match (&active_sid, &it.session_id) {
                (Some(act), Some(item_sid)) => act == item_sid,
                (Some(_), None) => false,
                (None, _) => true,
            })
            .collect();
        let latest_shot = session_filtered.first().cloned();

        // Build idle slideshow pool: prefer rated (3+ stars) non-rejected shots, falling back to non-rejected recent shots
        let non_rejected: Vec<LiveWallShotItem> = session_filtered
            .into_iter()
            .filter(|it| {
                !cull_map
                    .get(&it.source_key)
                    .map(|c| c.rejected)
                    .unwrap_or(false)
            })
            .collect();

        let rated_only: Vec<LiveWallShotItem> = non_rejected
            .iter()
            .filter(|it| {
                cull_map
                    .get(&it.source_key)
                    .map(|c| c.rating >= 3)
                    .unwrap_or(false)
            })
            .cloned()
            .collect();

        let slideshow_pool = if !rated_only.is_empty() {
            rated_only
        } else {
            non_rejected
        };

        LiveWallSnapshot {
            config: cfg.live_wall,
            effective_event_title: effective_title,
            logo_data_url,
            latest_shot,
            slideshow_pool,
        }
    }
}

fn build_live_wall_shot_item(
    photo_id: &str,
    source_key: &str,
    saved_path: &Path,
    file_name: &str,
    shot_index: usize,
    qr_url: Option<&str>,
    session_id: Option<String>,
) -> Result<LiveWallShotItem, String> {
    let dyn_img = image::open(saved_path)
        .map_err(|e| format!("Failed decoding saved shot for Live Wall: {e}"))?;
    let wall_rgb = RgbF32Image::from_dynamic_image(&dyn_img)
        .downsample_max_edge(1440)
        .to_rgb8_image();
    let mut jpeg_bytes = Vec::with_capacity(180 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 88);
    enc.encode_image(&wall_rgb)
        .map_err(|e| format!("Failed encoding Live Wall JPEG: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
    let image_data_url = format!("data:image/jpeg;base64,{b64}");

    let clean_qr = qr_url.map(str::trim).filter(|s| !s.is_empty());
    let qr_data_url = clean_qr.and_then(|u| {
        render_crisp_qr_card(u, 220, "#000000", "#FFFFFF", 2, true, QrEcLevel::M)
            .ok()
            .and_then(|card| encode_rgba_png_data_url(&card).ok())
    });

    Ok(LiveWallShotItem {
        photo_id: photo_id.to_string(),
        source_key: source_key.to_string(),
        file_name: file_name.to_string(),
        shot_index,
        image_data_url,
        photo_url: clean_qr.map(str::to_string),
        qr_data_url,
        qr_url: clean_qr.map(str::to_string),
        session_id,
        captured_at_ms: Utc::now().timestamp_millis(),
    })
}

use crate::camera_watcher::LiveWatcherHandle;
use crate::color_engine::adaptive::AiVisionRefinement;
use crate::color_engine::analyzer::ImageDiagnostics;
use crate::color_engine::live_smoother::LiveLightingSmoother;
use crate::color_engine::lut::Lut3D;
use crate::color_engine::reference_match::ReferenceStats;
use crate::color_engine::RgbF32Image;
use crate::delivery::DeliveryCoordinator;
use crate::print_queue::{PrintQueueManager, PrinterPoolConfig};
use crate::tether::TetherSessionHandle;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub gemini_api_key: String,
    pub raw_concurrency: usize,
    pub last_live_watch_dir: String,
    pub last_live_output_dir: String,
    pub last_printer_name: String,
    pub last_paper_size: String,
    pub last_camera_label: String,
    pub last_camera_resolution: String,
    pub last_tether_camera_id: String,
    pub last_event_session_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            gemini_api_key: String::new(),
            raw_concurrency: (cpus / 2).clamp(2, 8),
            last_live_watch_dir: String::new(),
            last_live_output_dir: String::new(),
            last_printer_name: String::new(),
            last_paper_size: "4x6".to_string(),
            last_camera_label: String::new(),
            last_camera_resolution: "auto".to_string(),
            last_tether_camera_id: String::new(),
            last_event_session_id: None,
        }
    }
}

impl AppSettings {
    pub fn load_from_dir(app_data_dir: &Path) -> Self {
        let path = app_data_dir.join("settings.json");
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(parsed) = serde_json::from_str::<AppSettings>(&raw) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save_to_dir(&self, app_data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("Failed creating app data directory: {e}"))?;
        let path = app_data_dir.join("settings.json");
        let raw = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing settings: {e}"))?;
        std::fs::write(path, raw).map_err(|e| format!("Failed writing settings.json: {e}"))
    }
}

#[derive(Clone)]
pub struct CachedTargetImage {
    pub source_label: String,
    pub source_path: Option<String>,
    pub source_is_raw: bool,
    pub orig_width: u32,
    pub orig_height: u32,
    pub proxy_f32: RgbF32Image,
    pub proxy_jpeg_bytes: Vec<u8>,
    pub proxy_data_url: String,
    pub diagnostics: ImageDiagnostics,
    pub target_stats: ReferenceStats,
}

#[derive(Clone)]
pub struct CachedReference {
    pub name: String,
    pub thumb_data_url: String,
    pub thumb_jpeg_bytes: Vec<u8>,
    pub stats: Arc<ReferenceStats>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedLookRecord {
    pub id: String,
    pub name: String,
    pub thumb_data_url: String,
    pub stats: ReferenceStats,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedLookMeta {
    pub id: String,
    pub name: String,
    pub thumb_data_url: String,
    pub palette: Vec<crate::color_engine::analyzer::PaletteSwatch>,
    pub luma_curve_preview: Vec<f32>,
}

pub struct AppState {
    pub active_image: Mutex<Option<CachedTargetImage>>,
    pub active_reference: Mutex<Option<CachedReference>>,
    pub custom_luts: Mutex<HashMap<String, (String, Arc<Lut3D>)>>,
    pub ai_refinement: Mutex<Option<AiVisionRefinement>>,
    pub live_smoother: Mutex<LiveLightingSmoother>,
    pub batch_cancel_flag: Mutex<Arc<AtomicBool>>,
    pub live_watcher: Mutex<Option<LiveWatcherHandle>>,
    pub tether_session: Mutex<Option<TetherSessionHandle>>,
    pub last_print_file: Mutex<Option<PathBuf>>,
    pub print_queue: Arc<PrintQueueManager>,
    pub delivery: Arc<DeliveryCoordinator>,
    pub settings: Arc<Mutex<AppSettings>>,
}

impl AppState {
    pub fn new(
        initial_settings: AppSettings,
        app_data_dir: PathBuf,
        spool_queue_dir: PathBuf,
        initial_pool: PrinterPoolConfig,
    ) -> Self {
        let settings = Arc::new(Mutex::new(initial_settings));
        let settings_for_queue = Arc::clone(&settings);
        let settings_for_delivery = Arc::clone(&settings);
        let print_queue = PrintQueueManager::new(
            app_data_dir.clone(),
            spool_queue_dir,
            initial_pool,
            Arc::new(move || {
                settings_for_queue
                    .lock()
                    .ok()
                    .and_then(|s| s.last_event_session_id.clone())
            }),
        );
        let delivery = DeliveryCoordinator::new(
            app_data_dir,
            Arc::new(move || {
                settings_for_delivery
                    .lock()
                    .ok()
                    .and_then(|s| s.last_event_session_id.clone())
            }),
        );
        Self {
            active_image: Mutex::new(None),
            active_reference: Mutex::new(None),
            custom_luts: Mutex::new(HashMap::new()),
            ai_refinement: Mutex::new(None),
            live_smoother: Mutex::new(LiveLightingSmoother::default()),
            batch_cancel_flag: Mutex::new(Arc::new(AtomicBool::new(false))),
            live_watcher: Mutex::new(None),
            tether_session: Mutex::new(None),
            last_print_file: Mutex::new(None),
            print_queue,
            delivery,
            settings,
        }
    }
}

pub fn saved_looks_dir(app_data_dir: &Path) -> Result<PathBuf, String> {
    let dir = app_data_dir.join("saved_looks");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating saved_looks directory: {e}"))?;
    Ok(dir)
}

pub fn overlay_presets_dir(app_data_dir: &Path) -> Result<PathBuf, String> {
    let dir = app_data_dir.join("overlay_presets");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating overlay_presets directory: {e}"))?;
    Ok(dir)
}

pub fn temp_print_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("chromabridge_print_spool");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating print spool directory: {e}"))?;
    Ok(dir)
}

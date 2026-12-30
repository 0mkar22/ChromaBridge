pub mod gphoto2_bridge;
pub mod orientation;
pub mod types;
pub mod vendor_canon;
pub mod vendor_generic;
pub mod vendor_nikon;
pub mod vendor_sony;

#[cfg(target_os = "windows")]
pub mod wpd_ptp;

use crate::camera_watcher::{
    grade_composite_and_save_photo_with_qr_override, CameraPhotoDetectedEvent,
    CameraPhotoLoadedEvent, CameraPhotoPrintedEvent, CameraPhotoSavedEvent,
    LiveCaptureDynamicSettings, LiveProcessingBehavior,
};
use crate::color_engine::adaptive::build_adaptive_proposals;
use crate::color_engine::analyzer::analyze_image;
use crate::color_engine::raw_decoder::{decode_any_image_f32, is_raw_path};
use crate::color_engine::reference_match::compute_reference_stats;
use crate::commands::{encode_rgb8_jpeg_data_url, LoadedImagePayload};
use crate::overlay_engine::PreparedOverlayCache;
use crate::state::{AppState, CachedTargetImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager};
use orientation::{
    file_has_non_zero_exif_orientation, pack_live_view_frame_envelope,
    parse_jpeg_exif_orientation_deg, PtpOrientationTracker,
};
use types::{
    DownloadedPhoto, PtpTransport, TetherCameraInfo, TetherTransportKind, TetherVendor,
    VendorTetherDriver,
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectTetherRequest {
    pub camera_id: String,
    pub camera_model: String,
    pub vendor: TetherVendor,
    pub transport: TetherTransportKind,
    pub output_dir: String,
    pub settings: LiveCaptureDynamicSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TetherSessionStatus {
    pub connected: bool,
    pub camera_id: Option<String>,
    pub camera_model: Option<String>,
    pub vendor: Option<TetherVendor>,
    pub output_dir: Option<String>,
    pub live_view_streaming: bool,
    pub supports_live_view: bool,
    pub shots_captured: usize,
}

impl Default for TetherSessionStatus {
    fn default() -> Self {
        Self {
            connected: false,
            camera_id: None,
            camera_model: None,
            vendor: None,
            output_dir: None,
            live_view_streaming: false,
            supports_live_view: false,
            shots_captured: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TetherSessionErrorEvent {
    pub message: String,
    pub disconnected: bool,
}

pub enum TetherWorkerCommand {
    StartLiveView(Channel<InvokeResponseBody>),
    StopLiveView,
    TriggerShutter(mpsc::Sender<Result<(), String>>),
    Disconnect(mpsc::Sender<()>),
}

pub struct TetherSessionHandle {
    pub camera_id: String,
    pub camera_model: String,
    pub vendor: TetherVendor,
    pub output_dir: PathBuf,
    pub supports_live_view: bool,
    pub connected_flag: Arc<AtomicBool>,
    pub live_view_flag: Arc<AtomicBool>,
    pub stop_flag: Arc<AtomicBool>,
    pub shot_counter: Arc<AtomicUsize>,
    pub dynamic_settings: Arc<Mutex<LiveCaptureDynamicSettings>>,
    pub cmd_tx: mpsc::Sender<TetherWorkerCommand>,
}

impl TetherSessionHandle {
    pub fn status(&self) -> TetherSessionStatus {
        let connected =
            self.connected_flag.load(Ordering::Relaxed) && !self.stop_flag.load(Ordering::Relaxed);
        TetherSessionStatus {
            connected,
            camera_id: if connected {
                Some(self.camera_id.clone())
            } else {
                None
            },
            camera_model: if connected {
                Some(self.camera_model.clone())
            } else {
                None
            },
            vendor: if connected { Some(self.vendor) } else { None },
            output_dir: if connected {
                Some(self.output_dir.to_string_lossy().to_string())
            } else {
                None
            },
            live_view_streaming: connected && self.live_view_flag.load(Ordering::Relaxed),
            supports_live_view: self.supports_live_view,
            shots_captured: self.shot_counter.load(Ordering::Relaxed),
        }
    }

    pub fn shutdown_blocking(&self) {
        if !self.stop_flag.swap(true, Ordering::SeqCst) {
            let (ack_tx, ack_rx) = mpsc::channel();
            if self
                .cmd_tx
                .send(TetherWorkerCommand::Disconnect(ack_tx))
                .is_ok()
            {
                let _ = ack_rx.recv_timeout(Duration::from_millis(1600));
            }
        }
    }
}

impl Drop for TetherSessionHandle {
    fn drop(&mut self) {
        self.shutdown_blocking();
    }
}

pub fn create_vendor_driver(vendor: TetherVendor) -> Box<dyn VendorTetherDriver> {
    match vendor {
        TetherVendor::Sony => Box::new(vendor_sony::SonyTetherDriver::new()),
        TetherVendor::Canon => Box::new(vendor_canon::CanonTetherDriver::new()),
        TetherVendor::Nikon => Box::new(vendor_nikon::NikonTetherDriver::new()),
        other => Box::new(vendor_generic::GenericPtpDriver::new(other)),
    }
}

/// Lists all connected USB PTP / Tether cameras across OS backends.
pub fn list_available_tether_cameras(
    active_connected_id: Option<&str>,
) -> Result<Vec<TetherCameraInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        return wpd_ptp::enumerate_wpd_cameras(active_connected_id);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = active_connected_id;
        Ok(gphoto2_bridge::enumerate_gphoto2_cameras())
    }
}

struct QueuedUsbPhotoJob {
    shot_index: usize,
    intake_path: PathBuf,
    file_name: String,
    output_dir: PathBuf,
    settings: LiveCaptureDynamicSettings,
}

fn usb_intake_root_dir() -> Result<PathBuf, String> {
    let root = std::env::temp_dir().join("chromabridge_usb_intake");
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("Failed creating USB intake buffer directory: {e}"))?;
    Ok(root)
}

fn persist_downloaded_photo_to_intake(
    photo: DownloadedPhoto,
    shot_index: usize,
) -> Result<(PathBuf, String), String> {
    let root = usb_intake_root_dir()?;
    let shot_dir = root.join(format!(
        "shot_{shot_index:04}_{}",
        &Uuid::new_v4().to_string()[..8]
    ));
    std::fs::create_dir_all(&shot_dir)
        .map_err(|e| format!("Failed creating shot intake folder: {e}"))?;

    let safe_name: String = photo
        .file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_name = if safe_name.trim().is_empty() {
        format!("DSC_{shot_index:04}.JPG")
    } else {
        safe_name
    };

    let full_path = shot_dir.join(&final_name);
    std::fs::write(&full_path, &photo.bytes)
        .map_err(|e| format!("Failed writing USB intake photo '{}': {e}", final_name))?;
    Ok((full_path, final_name))
}

/// Spawns a companion processor thread that decodes RAW/JPEG in `f32`, updates preview + Filmstrip,
/// applies the 33x33x33 3D LUT + Post-LUT Frame/Logo/QR overlays, writes to Output Folder, and runs Auto-Print
/// without blocking the 25 FPS USB Live View stream!
fn spawn_intake_grade_processor(
    app: AppHandle,
    initial_overlay: PreparedOverlayCache,
) -> Result<mpsc::Sender<QueuedUsbPhotoJob>, String> {
    let (tx, rx) = mpsc::channel::<QueuedUsbPhotoJob>();

    std::thread::Builder::new()
        .name("chromabridge-tether-processor".to_string())
        .spawn(move || {
            let mut overlay_cache = initial_overlay;

            while let Ok(job) = rx.recv() {
                let path = job.intake_path;
                let file_name = job.file_name;
                let shot_idx = job.shot_index;
                let mut dyn_cfg = job.settings;

                let has_exif_rot = file_has_non_zero_exif_orientation(&path);
                let mut full_f32 = match decode_any_image_f32(&path) {
                    Ok(img) => img,
                    Err(e) => {
                        let _ = app.emit(
                            "camera-watcher-error",
                            serde_json::json!({ "message": format!("Failed decoding USB shot '{}': {e}", file_name) }),
                        );
                        continue;
                    }
                };
                if !has_exif_rot && dyn_cfg.manual_rotation_deg % 360 != 0 {
                    full_f32 = full_f32.rotate_cw(dyn_cfg.manual_rotation_deg);
                }
                // Clear manual rotation before passing pre-rotated `Some(full_f32)` to `grade_composite_and_save_photo`
                dyn_cfg.manual_rotation_deg = 0;

                let is_raw = is_raw_path(&path);
                let orig_w = full_f32.width;
                let orig_h = full_f32.height;

                let proxy_f32 = full_f32.downsample_max_edge(1600);
                let proxy_rgb8 = proxy_f32.to_rgb8_image();
                let Ok((proxy_jpeg, proxy_url)) = encode_rgb8_jpeg_data_url(&proxy_rgb8, 91) else {
                    continue;
                };
                let thumb_rgb8 = proxy_f32.downsample_max_edge(220).to_rgb8_image();
                let thumb_url = encode_rgb8_jpeg_data_url(&thumb_rgb8, 82)
                    .map(|(_, u)| u)
                    .unwrap_or_else(|_| proxy_url.clone());

                let diagnostics = analyze_image(&proxy_f32);
                let target_stats = compute_reference_stats(&proxy_f32);
                let proposals = build_adaptive_proposals(&diagnostics, None);

                let app_state = app.state::<AppState>();
                if let Ok(mut guard) = app_state.active_image.lock() {
                    *guard = Some(CachedTargetImage {
                        source_label: file_name.clone(),
                        source_path: Some(path.to_string_lossy().to_string()),
                        source_is_raw: is_raw,
                        orig_width: orig_w,
                        orig_height: orig_h,
                        proxy_f32,
                        proxy_jpeg_bytes: proxy_jpeg,
                        proxy_data_url: proxy_url.clone(),
                        diagnostics: diagnostics.clone(),
                        target_stats,
                    });
                }

                let loaded_payload = LoadedImagePayload {
                    source_label: file_name.clone(),
                    source_path: Some(path.to_string_lossy().to_string()),
                    source_is_raw: is_raw,
                    orig_width: orig_w,
                    orig_height: orig_h,
                    proxy_width: proxy_rgb8.width(),
                    proxy_height: proxy_rgb8.height(),
                    proxy_data_url: proxy_url,
                    diagnostics,
                    proposals,
                    warnings: Vec::new(),
                };

                let auto_save = dyn_cfg.behavior == LiveProcessingBehavior::AutoGradeAndSave;

                let _ = app.emit(
                    "camera-photo-loaded",
                    CameraPhotoLoadedEvent {
                        shot_index: shot_idx,
                        source_path: path.to_string_lossy().to_string(),
                        file_name: file_name.clone(),
                        is_raw,
                        thumb_data_url: thumb_url,
                        image_payload: loaded_payload,
                        auto_save_queued: auto_save,
                    },
                );

                if !auto_save {
                    continue;
                }

                if overlay_cache.config.landscape_frame_path != dyn_cfg.overlay.landscape_frame_path
                    || overlay_cache.config.portrait_frame_path
                        != dyn_cfg.overlay.portrait_frame_path
                    || overlay_cache.config.logo_path != dyn_cfg.overlay.logo_path
                {
                    if let Ok(rebuilt) = PreparedOverlayCache::prepare(dyn_cfg.overlay.clone()) {
                        overlay_cache = rebuilt;
                    }
                } else {
                    overlay_cache.config = dyn_cfg.overlay.clone();
                }

                let ref_stats_arc = app_state
                    .active_reference
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

                let custom_lut_arc = match &dyn_cfg.grade {
                    crate::commands::GradeSpec::CustomLut { lut_id, .. } => app
                        .path()
                        .app_data_dir()
                        .ok()
                        .and_then(|dir| {
                            crate::preset_manager::resolve_custom_lut_cached(
                                lut_id, &dir, &app_state,
                            )
                            .ok()
                        })
                        .map(|(_, lut)| lut),
                    _ => None,
                };

                let prepared_delivery = app_state.delivery.prepare_for_shot();

                match grade_composite_and_save_photo_with_qr_override(
                    &path,
                    &job.output_dir,
                    shot_idx,
                    &dyn_cfg,
                    ref_stats_arc.as_deref(),
                    custom_lut_arc.as_deref(),
                    &overlay_cache,
                    Some(full_f32),
                    prepared_delivery.qr_url_override.as_deref(),
                ) {
                    Ok((saved_path, clean_path, resolved_qr_url)) => {
                        let saved_str = saved_path.to_string_lossy().to_string();
                        let src_key = path.to_string_lossy().to_string();
                        app_state.delivery.finalize_saved_shot(
                            &prepared_delivery,
                            &src_key,
                            &saved_path,
                            &file_name,
                            shot_idx,
                            resolved_qr_url.as_deref(),
                            dyn_cfg.overlay.logo_path.as_deref(),
                        );
                        let _ = app.emit(
                            "camera-photo-saved",
                            CameraPhotoSavedEvent {
                                shot_index: shot_idx,
                                source_path: src_key,
                                saved_path: saved_str.clone(),
                                clean_path: clean_path.map(|p| p.to_string_lossy().to_string()),
                                resolved_qr_url,
                            },
                        );

                        if dyn_cfg.auto_print && !dyn_cfg.suppress_individual_auto_print {
                            if let Some(print_cfg) = dyn_cfg.print_config.as_ref() {
                                if app_state.print_queue.can_route_job(print_cfg) {
                                    let p_res = app_state.print_queue.enqueue_source_image_file(
                                        &saved_path,
                                        &file_name,
                                        print_cfg,
                                    );
                                    let assigned_printer = p_res
                                        .as_ref()
                                        .map(|j| j.target_printer.clone())
                                        .unwrap_or_else(|_| print_cfg.printer_name.clone());
                                    let _ = app.emit(
                                        "camera-photo-printed",
                                        CameraPhotoPrintedEvent {
                                            shot_index: shot_idx,
                                            saved_path: saved_str,
                                            printer_name: assigned_printer,
                                            success: p_res.is_ok(),
                                            error: p_res.err(),
                                        },
                                    );
                                }
                            }
                        }
                    }
                    Err(err) => {
                        let _ = app.emit(
                            "camera-watcher-error",
                            serde_json::json!({ "message": format!("Failed grading/saving '{}': {err}", file_name) }),
                        );
                    }
                }
            }
        })
        .map_err(|e| format!("Failed spawning USB photo processor thread: {e}"))?;

    Ok(tx)
}

pub fn connect_and_spawn_tether_session(
    req: ConnectTetherRequest,
    app: AppHandle,
) -> Result<TetherSessionHandle, String> {
    if req.output_dir.trim().is_empty() {
        return Err(
            "Step 1 required: Select a Save / Output Folder before connecting the camera."
                .to_string(),
        );
    }
    if req.transport == TetherTransportKind::MassStorageWarning {
        return Err(
            "This camera is currently in USB Mass Storage mode. Switch the camera's USB menu to 'PC Remote' (Sony) or 'PTP / MTP' and click Refresh."
                .to_string(),
        );
    }

    let output_dir = PathBuf::from(req.output_dir.trim());
    std::fs::create_dir_all(&output_dir).map_err(|e| {
        format!(
            "Failed creating Output Folder '{}': {e}",
            output_dir.display()
        )
    })?;

    let initial_overlay = PreparedOverlayCache::prepare(req.settings.overlay.clone())?;
    let supports_live_view = match req.transport {
        TetherTransportKind::WindowsWpdPtp => req.vendor.supports_wpd_live_view(),
        TetherTransportKind::GPhoto2 => true,
        TetherTransportKind::MassStorageWarning => false,
    };

    let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
    let (cmd_tx, cmd_rx) = mpsc::channel::<TetherWorkerCommand>();

    let connected_flag = Arc::new(AtomicBool::new(false));
    let live_view_flag = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let shot_counter = Arc::new(AtomicUsize::new(0));
    let dynamic_settings = Arc::new(Mutex::new(req.settings));

    let processor_tx = spawn_intake_grade_processor(app.clone(), initial_overlay)?;

    let cam_id_thread = req.camera_id.clone();
    let cam_model_thread = req.camera_model.clone();
    let vendor = req.vendor;
    let transport_kind = req.transport;
    let out_dir_thread = output_dir.clone();

    let conn_thread = Arc::clone(&connected_flag);
    let lv_thread = Arc::clone(&live_view_flag);
    let stop_thread = Arc::clone(&stop_flag);
    let counter_thread = Arc::clone(&shot_counter);
    let settings_thread = Arc::clone(&dynamic_settings);

    std::thread::Builder::new()
        .name("chromabridge-usb-tether".to_string())
        .spawn(move || {
            match transport_kind {
                TetherTransportKind::WindowsWpdPtp => {
                    #[cfg(target_os = "windows")]
                    {
                        run_windows_wpd_worker(
                            &cam_id_thread,
                            &cam_model_thread,
                            vendor,
                            &out_dir_thread,
                            init_tx,
                            cmd_rx,
                            processor_tx,
                            app,
                            conn_thread,
                            lv_thread,
                            stop_thread,
                            counter_thread,
                            settings_thread,
                        );
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = (
                            &cam_id_thread,
                            &cam_model_thread,
                            vendor,
                            &out_dir_thread,
                            cmd_rx,
                            processor_tx,
                            app,
                            conn_thread,
                            lv_thread,
                            stop_thread,
                            counter_thread,
                            settings_thread,
                        );
                        let _ = init_tx.send(Err("Windows WPD transport is only available on Windows.".to_string()));
                    }
                }
                TetherTransportKind::GPhoto2 => {
                    run_gphoto2_worker(
                        &cam_id_thread,
                        &out_dir_thread,
                        init_tx,
                        cmd_rx,
                        processor_tx,
                        app,
                        conn_thread,
                        lv_thread,
                        stop_thread,
                        counter_thread,
                        settings_thread,
                    );
                }
                TetherTransportKind::MassStorageWarning => {
                    let _ = init_tx.send(Err("Camera is in Mass Storage mode.".to_string()));
                }
            }
        })
        .map_err(|e| format!("Failed spawning USB tether background thread: {e}"))?;

    match init_rx.recv_timeout(Duration::from_secs(12)) {
        Ok(Ok(())) => Ok(TetherSessionHandle {
            camera_id: req.camera_id,
            camera_model: req.camera_model,
            vendor: req.vendor,
            output_dir,
            supports_live_view,
            connected_flag,
            live_view_flag,
            stop_flag,
            shot_counter,
            dynamic_settings,
            cmd_tx,
        }),
        Ok(Err(err)) => Err(err),
        Err(_) => Err(
            "Timed out waiting for USB camera handshake. Check the USB cable and verify the camera is awake and unlocked."
                .to_string(),
        ),
    }
}

fn dispatch_downloaded_photos(
    photos: Vec<DownloadedPhoto>,
    output_dir: &Path,
    shot_counter: &AtomicUsize,
    dynamic_settings: &Mutex<LiveCaptureDynamicSettings>,
    processor_tx: &mpsc::Sender<QueuedUsbPhotoJob>,
    app: &AppHandle,
) {
    if photos.is_empty() {
        return;
    }

    let dyn_cfg = dynamic_settings
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|e| e.into_inner().clone());

    for photo in photos {
        let shot_idx = shot_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = app.emit(
            "camera-photo-detected",
            CameraPhotoDetectedEvent {
                path: String::new(),
                file_name: photo.file_name.clone(),
            },
        );

        match persist_downloaded_photo_to_intake(photo, shot_idx) {
            Ok((intake_path, clean_name)) => {
                let _ = processor_tx.send(QueuedUsbPhotoJob {
                    shot_index: shot_idx,
                    intake_path,
                    file_name: clean_name,
                    output_dir: output_dir.to_path_buf(),
                    settings: dyn_cfg.clone(),
                });
            }
            Err(err) => {
                let _ = app.emit(
                    "camera-watcher-error",
                    serde_json::json!({ "message": err }),
                );
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn run_windows_wpd_worker(
    camera_id: &str,
    camera_model: &str,
    vendor: TetherVendor,
    output_dir: &Path,
    init_tx: mpsc::Sender<Result<(), String>>,
    cmd_rx: mpsc::Receiver<TetherWorkerCommand>,
    processor_tx: mpsc::Sender<QueuedUsbPhotoJob>,
    app: AppHandle,
    connected_flag: Arc<AtomicBool>,
    live_view_flag: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    shot_counter: Arc<AtomicUsize>,
    dynamic_settings: Arc<Mutex<LiveCaptureDynamicSettings>>,
) {
    let mut transport = match wpd_ptp::WpdPtpTransport::open(camera_id) {
        Ok(t) => t,
        Err(e) => {
            let _ = init_tx.send(Err(e));
            return;
        }
    };

    let mut driver = create_vendor_driver(vendor);
    if let Err(e) = driver.initialize(&mut transport) {
        let _ = init_tx.send(Err(e));
        return;
    }

    connected_flag.store(true, Ordering::SeqCst);
    let _ = init_tx.send(Ok(()));

    let mut live_channel: Option<Channel<InvokeResponseBody>> = None;
    let mut last_photo_poll = Instant::now();
    let mut rapid_poll_until: Option<Instant> = None;
    let mut consecutive_errors = 0usize;
    let mut orientation_tracker = PtpOrientationTracker::new(vendor);

    while !stop_flag.load(Ordering::Relaxed) {
        // 1. Drain control commands without blocking when Live View is active
        let wait_budget = if live_channel.is_some() {
            Duration::from_millis(36)
        } else {
            Duration::from_millis(140)
        };

        let mut disconnect_ack: Option<mpsc::Sender<()>> = None;

        match cmd_rx.recv_timeout(wait_budget) {
            Ok(cmd) => {
                handle_worker_cmd(
                    cmd,
                    driver.as_mut(),
                    &mut transport,
                    &mut live_channel,
                    &live_view_flag,
                    &mut rapid_poll_until,
                    &mut disconnect_ack,
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // Drain any additional queued commands immediately
        while disconnect_ack.is_none() {
            let Ok(cmd) = cmd_rx.try_recv() else {
                break;
            };
            handle_worker_cmd(
                cmd,
                driver.as_mut(),
                &mut transport,
                &mut live_channel,
                &live_view_flag,
                &mut rapid_poll_until,
                &mut disconnect_ack,
            );
        }

        if let Some(ack) = disconnect_ack {
            stop_flag.store(true, Ordering::SeqCst);
            live_view_flag.store(false, Ordering::SeqCst);
            driver.shutdown(&mut transport);
            drop(transport);
            connected_flag.store(false, Ordering::SeqCst);
            let _ = ack.send(());
            return;
        }

        if stop_flag.load(Ordering::Relaxed) {
            break;
        }

        // 2. Poll for newly captured photos (every ~65ms right after remote shutter, ~185ms normally)
        let poll_interval = if rapid_poll_until
            .map(|until| Instant::now() < until)
            .unwrap_or(false)
        {
            Duration::from_millis(65)
        } else {
            Duration::from_millis(185)
        };

        if last_photo_poll.elapsed() >= poll_interval {
            last_photo_poll = Instant::now();
            match driver.poll_captured_photos(&mut transport) {
                Ok(photos) => {
                    consecutive_errors = 0;
                    if !photos.is_empty() {
                        rapid_poll_until = None;
                        for p in &photos {
                            if let Some(deg) = orientation_tracker.observe_captured_photo(&p.bytes) {
                                let _ = app.emit(
                                    "tether-orientation-changed",
                                    serde_json::json!({ "rotationDeg": deg }),
                                );
                            }
                        }
                        dispatch_downloaded_photos(
                            photos,
                            output_dir,
                            &shot_counter,
                            &dynamic_settings,
                            &processor_tx,
                            &app,
                        );
                        // Resume Live View on the very next tick
                        continue;
                    }
                }
                Err(err) => {
                    consecutive_errors += 1;
                    if is_fatal_disconnect_error(&err) || consecutive_errors >= 12 {
                        let _ = app.emit(
                            "tether-session-error",
                            TetherSessionErrorEvent {
                                message: format!(
                                    "{camera_model} disconnected or stopped responding over USB ({err}). Check cable/battery and reconnect."
                                ),
                                disconnected: true,
                            },
                        );
                        break;
                    }
                }
            }
        }

        // 3. Stream binary Live View JPEG frame over Tauri Channel (zero base64 overhead!)
        if let Some(chan) = live_channel.as_ref() {
            match driver.fetch_live_view_jpeg(&mut transport) {
                Ok(Some(jpeg_bytes)) => {
                    consecutive_errors = 0;
                    let rot_deg =
                        orientation_tracker.detect_for_frame(&jpeg_bytes, Some(&mut transport));
                    let packet = pack_live_view_frame_envelope(&jpeg_bytes, rot_deg);
                    if chan.send(InvokeResponseBody::Raw(packet)).is_err() {
                        live_channel = None;
                        live_view_flag.store(false, Ordering::Relaxed);
                        let _ = driver.set_live_view(&mut transport, false);
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    consecutive_errors += 1;
                    if is_fatal_disconnect_error(&err) || consecutive_errors >= 12 {
                        let _ = app.emit(
                            "tether-session-error",
                            TetherSessionErrorEvent {
                                message: format!(
                                    "{camera_model} Live View lost USB connection ({err})."
                                ),
                                disconnected: true,
                            },
                        );
                        break;
                    }
                }
            }
        }
    }

    live_view_flag.store(false, Ordering::SeqCst);
    driver.shutdown(&mut transport);
    connected_flag.store(false, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
fn handle_worker_cmd(
    cmd: TetherWorkerCommand,
    driver: &mut dyn VendorTetherDriver,
    transport: &mut dyn PtpTransport,
    live_channel: &mut Option<Channel<InvokeResponseBody>>,
    live_view_flag: &AtomicBool,
    rapid_poll_until: &mut Option<Instant>,
    disconnect_ack: &mut Option<mpsc::Sender<()>>,
) {
    match cmd {
        TetherWorkerCommand::StartLiveView(chan) => {
            let _ = driver.set_live_view(transport, true);
            *live_channel = Some(chan);
            live_view_flag.store(true, Ordering::Relaxed);
        }
        TetherWorkerCommand::StopLiveView => {
            *live_channel = None;
            live_view_flag.store(false, Ordering::Relaxed);
            let _ = driver.set_live_view(transport, false);
        }
        TetherWorkerCommand::TriggerShutter(reply_tx) => {
            let res = driver.trigger_shutter(transport);
            if res.is_ok() {
                *rapid_poll_until = Some(Instant::now() + Duration::from_millis(2800));
            }
            let _ = reply_tx.send(res);
        }
        TetherWorkerCommand::Disconnect(ack_tx) => {
            *disconnect_ack = Some(ack_tx);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_gphoto2_worker(
    camera_id: &str,
    output_dir: &Path,
    init_tx: mpsc::Sender<Result<(), String>>,
    cmd_rx: mpsc::Receiver<TetherWorkerCommand>,
    processor_tx: mpsc::Sender<QueuedUsbPhotoJob>,
    app: AppHandle,
    connected_flag: Arc<AtomicBool>,
    live_view_flag: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    shot_counter: Arc<AtomicUsize>,
    dynamic_settings: Arc<Mutex<LiveCaptureDynamicSettings>>,
) {
    if !gphoto2_bridge::is_gphoto2_available() {
        let _ = init_tx.send(Err(
            "gphoto2 CLI was not found on PATH. Install gphoto2 (e.g. `brew install gphoto2`) for USB PTP tethering on macOS/Linux."
                .to_string(),
        ));
        return;
    }

    let port = gphoto2_bridge::gphoto2_port_from_id(camera_id).to_string();
    let staging_dir = std::env::temp_dir().join(format!(
        "cb_gphoto2_stage_{}",
        &Uuid::new_v4().to_string()[..8]
    ));

    connected_flag.store(true, Ordering::SeqCst);
    let _ = init_tx.send(Ok(()));

    let mut live_channel: Option<Channel<InvokeResponseBody>> = None;
    let mut last_event_poll = Instant::now();
    let mut gphoto_orientation_deg = 0u16;

    while !stop_flag.load(Ordering::Relaxed) {
        let wait_budget = if live_channel.is_some() {
            Duration::from_millis(55)
        } else {
            Duration::from_millis(160)
        };

        match cmd_rx.recv_timeout(wait_budget) {
            Ok(TetherWorkerCommand::StartLiveView(chan)) => {
                live_channel = Some(chan);
                live_view_flag.store(true, Ordering::Relaxed);
            }
            Ok(TetherWorkerCommand::StopLiveView) => {
                live_channel = None;
                live_view_flag.store(false, Ordering::Relaxed);
            }
            Ok(TetherWorkerCommand::TriggerShutter(reply_tx)) => {
                match gphoto2_bridge::gphoto2_trigger_and_download(&port, &staging_dir) {
                    Ok(photos) => {
                        let _ = reply_tx.send(Ok(()));
                        for p in &photos {
                            if let Some(deg) =
                                orientation::parse_any_image_bytes_orientation_deg(&p.bytes)
                            {
                                gphoto_orientation_deg = deg;
                                let _ = app.emit(
                                    "tether-orientation-changed",
                                    serde_json::json!({ "rotationDeg": deg }),
                                );
                            }
                        }
                        dispatch_downloaded_photos(
                            photos,
                            output_dir,
                            &shot_counter,
                            &dynamic_settings,
                            &processor_tx,
                            &app,
                        );
                    }
                    Err(e) => {
                        let _ = reply_tx.send(Err(e));
                    }
                }
            }
            Ok(TetherWorkerCommand::Disconnect(ack_tx)) => {
                stop_flag.store(true, Ordering::SeqCst);
                live_view_flag.store(false, Ordering::SeqCst);
                connected_flag.store(false, Ordering::SeqCst);
                let _ = std::fs::remove_dir_all(&staging_dir);
                let _ = ack_tx.send(());
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if last_event_poll.elapsed() >= Duration::from_millis(300) {
            last_event_poll = Instant::now();
            if let Ok(photos) = gphoto2_bridge::gphoto2_poll_camera_events(&port, &staging_dir) {
                if !photos.is_empty() {
                    for p in &photos {
                        if let Some(deg) =
                            orientation::parse_any_image_bytes_orientation_deg(&p.bytes)
                        {
                            gphoto_orientation_deg = deg;
                            let _ = app.emit(
                                "tether-orientation-changed",
                                serde_json::json!({ "rotationDeg": deg }),
                            );
                        }
                    }
                    dispatch_downloaded_photos(
                        photos,
                        output_dir,
                        &shot_counter,
                        &dynamic_settings,
                        &processor_tx,
                        &app,
                    );
                }
            }
        }

        if let Some(chan) = live_channel.as_ref() {
            if let Ok(Some(jpeg)) = gphoto2_bridge::gphoto2_capture_preview_jpeg(&port) {
                if let Some(deg) = parse_jpeg_exif_orientation_deg(&jpeg) {
                    gphoto_orientation_deg = deg;
                }
                let packet = pack_live_view_frame_envelope(&jpeg, gphoto_orientation_deg);
                if chan.send(InvokeResponseBody::Raw(packet)).is_err() {
                    live_channel = None;
                    live_view_flag.store(false, Ordering::Relaxed);
                }
            }
        }
    }

    live_view_flag.store(false, Ordering::SeqCst);
    connected_flag.store(false, Ordering::SeqCst);
    let _ = std::fs::remove_dir_all(&staging_dir);
}

#[cfg(target_os = "windows")]
fn is_fatal_disconnect_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("0x8007048f") // ERROR_DEVICE_NOT_CONNECTED
        || lower.contains("0x8007001f") // ERROR_GEN_FAILURE (USB cable pulled)
        || lower.contains("0x802a0002") // E_WPD_DEVICE_IS_HUNG
        || lower.contains("0x800706ba") // RPC server unavailable
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tether::types::{build_ptp_object_info_bytes, PtpResponse, PTP_RSP_OK};
    use std::collections::VecDeque;

    struct MockPtpTransport {
        calls: Vec<(u16, Vec<u32>)>,
        sony_shot_queued: bool,
        canon_shot_queued: bool,
        nikon_lv_on: bool,
    }

    impl MockPtpTransport {
        fn new() -> Self {
            Self {
                calls: Vec::new(),
                sony_shot_queued: false,
                canon_shot_queued: false,
                nikon_lv_on: false,
            }
        }

        fn sample_jpeg() -> Vec<u8> {
            vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x12, 0x34, 0xFF, 0xD9]
        }
    }

    impl PtpTransport for MockPtpTransport {
        fn cmd_no_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String> {
            self.calls.push((opcode, params.to_vec()));
            if opcode == 0x9128 && params.first() == Some(&2) {
                self.canon_shot_queued = true;
            }
            if opcode == 0x9201 && params.is_empty() {
                self.nikon_lv_on = true;
            }
            if opcode == 0x9202 && params.is_empty() {
                self.nikon_lv_on = false;
            }
            Ok(PtpResponse {
                code: PTP_RSP_OK,
                params: Vec::new(),
                data: Vec::new(),
            })
        }

        fn cmd_read_data(&mut self, opcode: u16, params: &[u32]) -> Result<PtpResponse, String> {
            self.calls.push((opcode, params.to_vec()));
            let jpeg = Self::sample_jpeg();

            // Sony SDIOGetAllExtDevicePropInfo (0x9209): report 0xD215 = 0x8001 when shot is queued, 0x0000 otherwise
            if opcode == 0x9209 {
                let d215_val: u16 = if self.sony_shot_queued { 0x8001 } else { 0x0000 };
                let mut prop_buf = Vec::new();
                prop_buf.extend_from_slice(&1u32.to_le_bytes());
                prop_buf.extend_from_slice(&0u32.to_le_bytes());
                prop_buf.extend_from_slice(&0xD215u16.to_le_bytes());
                prop_buf.extend_from_slice(&0x0004u16.to_le_bytes());
                prop_buf.extend_from_slice(&[0u8, 1u8]);
                prop_buf.extend_from_slice(&0u16.to_le_bytes());
                prop_buf.extend_from_slice(&d215_val.to_le_bytes());
                prop_buf.push(0u8);
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: prop_buf,
                });
            }

            // Sony Live View handle 0xFFFFC002 ObjectInfo & GetObject
            if opcode == 0x1008 && params == [0xFFFF_C002] {
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: build_ptp_object_info_bytes(0x3801, jpeg.len() as u32, "LV.JPG"),
                });
            }
            if opcode == 0x1009 && params == [0xFFFF_C002] {
                let mut payload = Vec::new();
                payload.extend_from_slice(&32u32.to_le_bytes());
                payload.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
                payload.resize(32, 0);
                payload.extend_from_slice(&jpeg);
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: payload,
                });
            }

            // Sony Captured Photo ObjectInfo & GetObject on 0xFFFFC001
            if opcode == 0x1008 && params == [0xFFFF_C001] {
                if self.sony_shot_queued {
                    return Ok(PtpResponse {
                        code: PTP_RSP_OK,
                        params: Vec::new(),
                        data: build_ptp_object_info_bytes(0xB002, 1024, "DSC09999.ARW"),
                    });
                } else {
                    return Ok(PtpResponse {
                        code: 0x2009,
                        params: Vec::new(),
                        data: Vec::new(),
                    });
                }
            }
            if opcode == 0x1009 && params == [0xFFFF_C001] && self.sony_shot_queued {
                self.sony_shot_queued = false;
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: vec![0x49, 0x49, 0x2A, 0x00, 1, 2, 3, 4],
                });
            }

            // Canon GetEvent 0x9116
            if opcode == 0x9116 {
                if self.canon_shot_queued {
                    self.canon_shot_queued = false;
                    let mut evt = Vec::new();
                    evt.extend_from_slice(&12u32.to_le_bytes());
                    evt.extend_from_slice(&0xC189u32.to_le_bytes());
                    evt.extend_from_slice(&0x0031_0001u32.to_le_bytes());
                    return Ok(PtpResponse {
                        code: PTP_RSP_OK,
                        params: Vec::new(),
                        data: evt,
                    });
                }
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: vec![8, 0, 0, 0, 0, 0, 0, 0],
                });
            }

            if opcode == 0x1008 && params == [0x0031_0001] {
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: build_ptp_object_info_bytes(0xB103, 2048, "IMG_0777.CR3"),
                });
            }
            if opcode == 0x1009 && params == [0x0031_0001] {
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: b"\x00\x00\x00\x18ftypcrx mock_cr3_data".to_vec(),
                });
            }

            // Nikon Live View 0x9203
            if opcode == 0x9203 {
                let mut buf = vec![0u8; 128];
                buf.extend_from_slice(&jpeg);
                return Ok(PtpResponse {
                    code: PTP_RSP_OK,
                    params: Vec::new(),
                    data: buf,
                });
            }

            Ok(PtpResponse {
                code: PTP_RSP_OK,
                params: Vec::new(),
                data: Vec::new(),
            })
        }

        fn cmd_write_data(
            &mut self,
            opcode: u16,
            params: &[u32],
            payload: &[u8],
        ) -> Result<PtpResponse, String> {
            self.calls.push((opcode, params.to_vec()));
            // Sony full-press down queues a captured shot in RAM
            if opcode == 0x9207 && params == [0xD2C2] && payload == [2, 0] {
                self.sony_shot_queued = true;
            }
            Ok(PtpResponse {
                code: PTP_RSP_OK,
                params: Vec::new(),
                data: Vec::new(),
            })
        }
    }

    #[test]
    fn test_sony_driver_handshake_live_view_shutter_and_raw_download() {
        let _ = VecDeque::<u8>::new();
        let mut mock = MockPtpTransport::new();
        let mut sony = vendor_sony::SonyTetherDriver::new_for_test();

        sony.initialize(&mut mock).expect("Sony handshake should succeed");
        let lv = sony
            .fetch_live_view_jpeg(&mut mock)
            .expect("LV fetch ok")
            .expect("Should return stripped JPEG");
        assert_eq!(lv, MockPtpTransport::sample_jpeg());

        sony.trigger_shutter(&mut mock)
            .expect("Sony remote shutter should succeed");
        let shots = sony
            .poll_captured_photos(&mut mock)
            .expect("Sony photo poll should succeed");
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].file_name, "DSC09999.ARW");
        assert!(shots[0].bytes.starts_with(&[0x49, 0x49, 0x2A, 0x00]));

        sony.shutdown(&mut mock);
    }

    #[test]
    fn test_canon_and_nikon_drivers_mock_protocol_flow() {
        let mut mock = MockPtpTransport::new();
        let mut canon = vendor_canon::CanonTetherDriver::new_for_test();

        canon.initialize(&mut mock).expect("Canon init ok");
        canon.set_live_view(&mut mock, true).expect("Canon EVF on");
        canon
            .trigger_shutter(&mut mock)
            .expect("Canon remote shutter ok");
        let shots = canon.poll_captured_photos(&mut mock).expect("Canon event transfer ok");
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].file_name, "IMG_0777.CR3");
        // Verify EOS_TransferComplete (0x9117) was issued
        assert!(mock.calls.iter().any(|(op, p)| *op == 0x9117 && p == &[0x0031_0001]));
        canon.shutdown(&mut mock);

        // Nikon Live View start -> frame strip -> clean EndLiveView shutdown
        let mut nikon_mock = MockPtpTransport::new();
        let mut nikon = vendor_nikon::NikonTetherDriver::new();
        nikon.initialize(&mut nikon_mock).expect("Nikon init ok");
        nikon
            .set_live_view(&mut nikon_mock, true)
            .expect("Nikon StartLiveView ok");
        assert!(nikon_mock.nikon_lv_on);
        let nk_lv = nikon
            .fetch_live_view_jpeg(&mut nikon_mock)
            .unwrap()
            .expect("Nikon 128b header stripped");
        assert_eq!(nk_lv, MockPtpTransport::sample_jpeg());
        nikon.shutdown(&mut nikon_mock);
        assert!(!nikon_mock.nikon_lv_on);
    }
}

use crate::color_engine::adaptive::{build_adaptive_proposals, generate_adaptive_base_lut};
use crate::color_engine::analyzer::analyze_image;
use crate::color_engine::raw_decoder::{decode_any_image_f32, is_raw_path, is_supported_image_path};
use crate::color_engine::reference_match::{
    compute_reference_stats, generate_reference_match_base_lut, ReferenceStats,
};
use crate::color_engine::sharpen::apply_luminance_unsharp_mask_f32;
use crate::color_engine::{FineTuneParams, RgbF32Image};
use crate::commands::{encode_rgb8_jpeg_data_url, GradeSpec, LoadedImagePayload};
use crate::overlay_engine::{
    composite_overlays_with_qr_override, OverlayConfig, PreparedOverlayCache,
};
use crate::print_manager::{
    flatten_rgba8_to_opaque_white_rgb8, save_rgb8_jpeg_with_srgb_icc, PrintJobConfig,
};
use crate::state::{AppState, CachedTargetImage};
use image::{ImageFormat, RgbaImage};
use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, DebounceEventResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveProcessingBehavior {
    AutoGradeAndSave,
    PreviewFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveExportFormat {
    Jpeg,
    Png,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCaptureDynamicSettings {
    pub grade: GradeSpec,
    pub fine_tune: FineTuneParams,
    pub overlay: OverlayConfig,
    pub behavior: LiveProcessingBehavior,
    pub export_format: LiveExportFormat,
    pub jpeg_quality: u8,
    pub auto_print: bool,
    pub print_config: Option<PrintJobConfig>,
    #[serde(default)]
    pub manual_rotation_deg: u16,
    #[serde(default)]
    pub suppress_individual_auto_print: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCaptureStartRequest {
    pub watch_dir: String,
    pub output_dir: String,
    pub settings: LiveCaptureDynamicSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCaptureStatus {
    pub running: bool,
    pub paused: bool,
    pub watch_dir: Option<String>,
    pub output_dir: Option<String>,
    pub shots_captured: usize,
}

pub struct LiveWatcherHandle {
    pub watch_dir: PathBuf,
    pub output_dir: PathBuf,
    pub stop_flag: Arc<AtomicBool>,
    pub paused_flag: Arc<AtomicBool>,
    pub shot_counter: Arc<AtomicUsize>,
    pub dynamic_settings: Arc<Mutex<LiveCaptureDynamicSettings>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPhotoDetectedEvent {
    pub path: String,
    pub file_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPhotoLoadedEvent {
    pub shot_index: usize,
    pub source_path: String,
    pub file_name: String,
    pub is_raw: bool,
    pub thumb_data_url: String,
    pub image_payload: LoadedImagePayload,
    pub auto_save_queued: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPhotoSavedEvent {
    pub shot_index: usize,
    pub source_path: String,
    pub saved_path: String,
    pub clean_path: Option<String>,
    pub resolved_qr_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPhotoPrintedEvent {
    pub shot_index: usize,
    pub saved_path: String,
    pub printer_name: String,
    pub success: bool,
    pub error: Option<String>,
}

/// Scans mounted removable drives / volumes for camera `DCIM` folders.
pub fn detect_dcim_folders() -> Vec<String> {
    let mut found = Vec::new();

    #[cfg(target_os = "windows")]
    {
        for letter in b'D'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            let dcim = root.join("DCIM");
            if dcim.is_dir() {
                found.push(dcim.to_string_lossy().to_string());
                if let Ok(entries) = std::fs::read_dir(&dcim) {
                    for e in entries.flatten() {
                        let sub = e.path();
                        if sub.is_dir() {
                            found.push(sub.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let volumes = Path::new("/Volumes");
        if let Ok(vols) = std::fs::read_dir(volumes) {
            for v in vols.flatten() {
                let dcim = v.path().join("DCIM");
                if dcim.is_dir() {
                    found.push(dcim.to_string_lossy().to_string());
                    if let Ok(entries) = std::fs::read_dir(&dcim) {
                        for e in entries.flatten() {
                            let sub = e.path();
                            if sub.is_dir() {
                                found.push(sub.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    found
}

/// Filters out hidden, macOS resource-fork (`._*`), Office/tether temporary (`.tmp`, `.part`, `.crdownload`, `~$*`),
/// and non-image files.
pub fn is_valid_incoming_photo_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.starts_with("._") || name.starts_with("~$") {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tmp")
        || lower.ends_with(".part")
        || lower.ends_with(".crdownload")
        || lower.ends_with(".download")
    {
        return false;
    }
    is_supported_image_path(path)
}

/// Polls `path` until its byte length is `> 0`, it can be opened for reading (write lock released),
/// and its byte length remains unchanged for `required_stable_checks` consecutive intervals.
pub fn wait_for_stable_file(
    path: &Path,
    stop_flag: &AtomicBool,
    poll_interval: Duration,
    required_stable_checks: usize,
    timeout: Duration,
) -> Result<(), String> {
    let started = Instant::now();
    let mut last_size: Option<u64> = None;
    let mut stable_count = 0usize;

    while started.elapsed() < timeout {
        if stop_flag.load(Ordering::Relaxed) {
            return Err("Live Capture stopped.".to_string());
        }

        if let Ok(meta) = std::fs::metadata(path) {
            let len = meta.len();
            if len > 0 && File::open(path).is_ok() {
                if last_size == Some(len) {
                    stable_count += 1;
                    if stable_count >= required_stable_checks {
                        return Ok(());
                    }
                } else {
                    last_size = Some(len);
                    stable_count = 1;
                }
            } else {
                stable_count = 0;
            }
        }

        std::thread::sleep(poll_interval);
    }

    Err(format!(
        "Timed out waiting for camera transfer to finish writing '{}'.",
        path.display()
    ))
}

/// Generates a non-overwriting output path:
/// Preserves `<output_dir>/<stem>.<ext>` if unused; otherwise `<stem>_graded.<ext>`, `<stem>_graded_2.<ext>`, ...
pub fn resolve_unique_output_path(output_dir: &Path, original_stem: &str, ext: &str) -> PathBuf {
    let clean_ext = ext.trim_start_matches('.');
    let clean_stem = if original_stem.trim().is_empty() {
        "photo"
    } else {
        original_stem.trim()
    };

    let primary = output_dir.join(format!("{clean_stem}.{clean_ext}"));
    if !primary.exists() {
        return primary;
    }

    let first_graded = output_dir.join(format!("{clean_stem}_graded.{clean_ext}"));
    if !first_graded.exists() {
        return first_graded;
    }

    for n in 2..100_000 {
        let candidate = output_dir.join(format!("{clean_stem}_graded_{n}.{clean_ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }

    output_dir.join(format!(
        "{clean_stem}_{}.{clean_ext}",
        uuid::Uuid::new_v4()
    ))
}

pub fn save_rgba8_to_disk(
    img: &RgbaImage,
    dst_path: &Path,
    format: LiveExportFormat,
    jpeg_quality: u8,
) -> Result<(), String> {
    if let Some(parent) = dst_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating output directory '{}': {e}", parent.display()))?;
    }

    match format {
        LiveExportFormat::Jpeg => {
            let rgb8 = flatten_rgba8_to_opaque_white_rgb8(img);
            save_rgb8_jpeg_with_srgb_icc(&rgb8, dst_path, jpeg_quality.clamp(70, 100))
        }
        LiveExportFormat::Png => img
            .save_with_format(dst_path, ImageFormat::Png)
            .map_err(|e| format!("Failed encoding PNG '{}': {e}", dst_path.display())),
    }
}

pub fn save_rgb_f32_clean_copy(
    graded_f32: &RgbF32Image,
    output_dir: &Path,
    original_stem: &str,
    format: LiveExportFormat,
    jpeg_quality: u8,
) -> Result<PathBuf, String> {
    let clean_dir = output_dir.join("Clean");
    std::fs::create_dir_all(&clean_dir)
        .map_err(|e| format!("Failed creating Clean archive folder: {e}"))?;
    let ext = match format {
        LiveExportFormat::Jpeg => "jpg",
        LiveExportFormat::Png => "png",
    };
    let clean_path = resolve_unique_output_path(&clean_dir, original_stem, ext);
    match format {
        LiveExportFormat::Jpeg => {
            let rgb8 = graded_f32.to_rgb8_image();
            save_rgb8_jpeg_with_srgb_icc(&rgb8, &clean_path, jpeg_quality.clamp(70, 100))?;
        }
        LiveExportFormat::Png => {
            graded_f32
                .to_rgb8_image()
                .save_with_format(&clean_path, ImageFormat::Png)
                .map_err(|e| format!("Failed encoding clean PNG: {e}"))?;
        }
    }
    Ok(clean_path)
}

/// Applies the active Live Capture grade (`33x33x33` LUT + Fine-Tune + Skin Smoothing + Luminance USM) to a single `RgbF32Image`.
pub fn grade_single_photo_f32(
    mut img: RgbF32Image,
    dyn_cfg: &LiveCaptureDynamicSettings,
    active_ref_stats: Option<&ReferenceStats>,
    active_custom_lut: Option<&crate::color_engine::lut::Lut3D>,
) -> RgbF32Image {
    let base_lut = match &dyn_cfg.grade {
        GradeSpec::Adaptive {
            style,
            skin_protection,
        } => {
            let diag = analyze_image(&img);
            generate_adaptive_base_lut(33, *style, *skin_protection, &diag, None)
        }
        GradeSpec::Reference {
            color_match,
            tone_match,
            skin_protection,
        } => {
            if let Some(r_stats) = active_ref_stats {
                let t_stats = compute_reference_stats(&img);
                generate_reference_match_base_lut(
                    33,
                    &t_stats,
                    r_stats,
                    *color_match,
                    *tone_match,
                    *skin_protection,
                )
            } else {
                crate::color_engine::lut::Lut3D::identity(33)
            }
        }
        GradeSpec::CustomLut {
            skin_protection, ..
        } => {
            if let Some(c_lut) = active_custom_lut {
                crate::color_engine::lut_parser::resample_lut_with_skin_protection(
                    c_lut,
                    33,
                    *skin_protection,
                )
            } else {
                crate::color_engine::lut::Lut3D::identity(33)
            }
        }
    };

    let full_lut = base_lut.bake_with_fine_tune(&dyn_cfg.fine_tune, true);
    full_lut.apply_in_place_f32(&mut img);
    crate::color_engine::skin_smooth::apply_skin_smoothing_f32(
        &mut img,
        dyn_cfg.fine_tune.skin_smoothing,
        dyn_cfg.fine_tune.intensity,
    );
    apply_luminance_unsharp_mask_f32(
        &mut img,
        dyn_cfg.fine_tune.sharpness,
        dyn_cfg.fine_tune.intensity,
    );
    img
}

/// Grades, composites overlays (Frame -> Logo -> Crisp QR) post-LUT, and writes final output + optional Clean copy.
pub fn grade_composite_and_save_photo(
    src_path: &Path,
    output_dir: &Path,
    shot_index: usize,
    dyn_cfg: &LiveCaptureDynamicSettings,
    active_ref_stats: Option<&ReferenceStats>,
    active_custom_lut: Option<&crate::color_engine::lut::Lut3D>,
    overlay_cache: &PreparedOverlayCache,
    decoded_override: Option<RgbF32Image>,
) -> Result<(PathBuf, Option<PathBuf>, Option<String>), String> {
    grade_composite_and_save_photo_with_qr_override(
        src_path,
        output_dir,
        shot_index,
        dyn_cfg,
        active_ref_stats,
        active_custom_lut,
        overlay_cache,
        decoded_override,
        None,
    )
}

/// Grades, composites overlays (Frame -> Logo -> Crisp QR with optional instant Google Drive / Local Wi-Fi URL override),
/// and writes final output + optional Clean archive copy.
#[allow(clippy::too_many_arguments)]
pub fn grade_composite_and_save_photo_with_qr_override(
    src_path: &Path,
    output_dir: &Path,
    shot_index: usize,
    dyn_cfg: &LiveCaptureDynamicSettings,
    active_ref_stats: Option<&ReferenceStats>,
    active_custom_lut: Option<&crate::color_engine::lut::Lut3D>,
    overlay_cache: &PreparedOverlayCache,
    decoded_override: Option<RgbF32Image>,
    qr_url_override: Option<&str>,
) -> Result<(PathBuf, Option<PathBuf>, Option<String>), String> {
    let has_exif_rot = decoded_override.is_none()
        && crate::tether::orientation::file_has_non_zero_exif_orientation(src_path);
    let mut img = match decoded_override {
        Some(existing) => existing,
        None => decode_any_image_f32(src_path)?,
    };
    if !has_exif_rot && dyn_cfg.manual_rotation_deg % 360 != 0 {
        img = img.rotate_cw(dyn_cfg.manual_rotation_deg);
    }

    let img = grade_single_photo_f32(img, dyn_cfg, active_ref_stats, active_custom_lut);

    let file_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("photo.jpg");
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("photo");
    let ext = match dyn_cfg.export_format {
        LiveExportFormat::Jpeg => "jpg",
        LiveExportFormat::Png => "png",
    };

    let clean_qr_ov = qr_url_override.map(str::trim).filter(|s| !s.is_empty());
    let has_any_overlay = dyn_cfg.overlay.has_any_active_layer()
        || (dyn_cfg.overlay.enable_qr && clean_qr_ov.is_some());

    // Optional clean graded archive copy BEFORE applying Frame/Logo/QR overlays
    let clean_path = if dyn_cfg.overlay.also_save_clean_copy && has_any_overlay {
        Some(save_rgb_f32_clean_copy(
            &img,
            output_dir,
            stem,
            dyn_cfg.export_format,
            dyn_cfg.jpeg_quality,
        )?)
    } else {
        None
    };

    // Post-LUT compositing: Frame -> Logo -> Crisp Dynamic QR
    let (composited_rgba, resolved_qr_url) = composite_overlays_with_qr_override(
        &img,
        overlay_cache,
        file_name,
        shot_index,
        clean_qr_ov,
    )?;

    let out_path = resolve_unique_output_path(output_dir, stem, ext);
    save_rgba8_to_disk(
        &composited_rgba,
        &out_path,
        dyn_cfg.export_format,
        dyn_cfg.jpeg_quality,
    )?;

    Ok((out_path, clean_path, resolved_qr_url))
}

pub fn spawn_live_camera_watcher(
    req: LiveCaptureStartRequest,
    app: AppHandle,
) -> Result<LiveWatcherHandle, String> {
    let watch_dir = PathBuf::from(req.watch_dir.trim());
    let output_dir = PathBuf::from(req.output_dir.trim());

    if req.watch_dir.trim().is_empty() || !watch_dir.is_dir() {
        return Err("Select a valid Camera Import / Hot Folder before starting Live Capture.".to_string());
    }
    if req.output_dir.trim().is_empty() {
        return Err("Select a Save / Output Folder before starting Live Capture.".to_string());
    }

    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("Failed creating Live Capture output folder '{}': {e}", output_dir.display()))?;

    let watch_canon = std::fs::canonicalize(&watch_dir).unwrap_or_else(|_| watch_dir.clone());
    let out_canon = std::fs::canonicalize(&output_dir).unwrap_or_else(|_| output_dir.clone());
    if watch_canon == out_canon {
        return Err(
            "Save / Output Folder must be different from the Camera Watch Folder so saved photos are not re-imported."
                .to_string(),
        );
    }

    // Validate overlay PNG paths upfront so user gets immediate feedback if a PNG path is broken
    let initial_cache = PreparedOverlayCache::prepare(req.settings.overlay.clone())?;

    // Baseline snapshot of existing files in watch_dir so old photos on SD card / hot folder are ignored
    let mut seen_files: HashSet<PathBuf> = HashSet::new();
    for entry in WalkDir::new(&watch_dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file() {
            let p = entry.path().to_path_buf();
            let c = std::fs::canonicalize(&p).unwrap_or(p);
            seen_files.insert(c);
        }
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    let paused_flag = Arc::new(AtomicBool::new(false));
    let shot_counter = Arc::new(AtomicUsize::new(0));
    let dynamic_settings = Arc::new(Mutex::new(req.settings));

    let stop_thread = Arc::clone(&stop_flag);
    let paused_thread = Arc::clone(&paused_flag);
    let counter_thread = Arc::clone(&shot_counter);
    let settings_thread = Arc::clone(&dynamic_settings);
    let watch_dir_thread = watch_dir.clone();
    let output_dir_thread = output_dir.clone();

    std::thread::Builder::new()
        .name("chromabridge-camera-watcher".to_string())
        .spawn(move || {
            let (tx, rx) = mpsc::channel();
            let mut debouncer = match new_debouncer(
                Duration::from_millis(250),
                move |res: DebounceEventResult| {
                    let _ = tx.send(res);
                },
            ) {
                Ok(d) => d,
                Err(e) => {
                    let _ = app.emit(
                        "camera-watcher-error",
                        serde_json::json!({ "message": format!("Failed starting file watcher: {e}") }),
                    );
                    return;
                }
            };

            if let Err(e) = debouncer
                .watcher()
                .watch(&watch_dir_thread, RecursiveMode::Recursive)
            {
                let _ = app.emit(
                    "camera-watcher-error",
                    serde_json::json!({ "message": format!("Failed watching folder '{}': {e}", watch_dir_thread.display()) }),
                );
                return;
            }

            let mut active_overlay_cache = initial_cache;

            while !stop_thread.load(Ordering::Relaxed) {
                let event_batch = match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(Ok(events)) => events,
                    Ok(Err(err)) => {
                        let _ = app.emit(
                            "camera-watcher-error",
                            serde_json::json!({ "message": format!("Watcher warning: {err:?}") }),
                        );
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };

                if paused_thread.load(Ordering::Relaxed) || stop_thread.load(Ordering::Relaxed) {
                    continue;
                }

                for ev in event_batch {
                    if stop_thread.load(Ordering::Relaxed) {
                        break;
                    }
                    let path = ev.path;
                    if !path.is_file() || !is_valid_incoming_photo_path(&path) {
                        continue;
                    }

                    // Ignore anything inside the output folder (if output is a subfolder of watch_dir)
                    let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                    if canon.starts_with(&out_canon) || seen_files.contains(&canon) {
                        continue;
                    }
                    seen_files.insert(canon);

                    let file_name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("photo.jpg")
                        .to_string();

                    let _ = app.emit(
                        "camera-photo-detected",
                        CameraPhotoDetectedEvent {
                            path: path.to_string_lossy().to_string(),
                            file_name: file_name.clone(),
                        },
                    );

                    // Wait for camera / tethering software to finish flushing bytes & release lock
                    if let Err(err) = wait_for_stable_file(
                        &path,
                        &stop_thread,
                        Duration::from_millis(100),
                        4,
                        Duration::from_secs(15),
                    ) {
                        let _ = app.emit(
                            "camera-watcher-error",
                            serde_json::json!({ "message": err }),
                        );
                        continue;
                    }

                    // Decode incoming image once in f32 precision
                    let full_f32 = match decode_any_image_f32(&path) {
                        Ok(img) => img,
                        Err(e) => {
                            let _ = app.emit(
                                "camera-watcher-error",
                                serde_json::json!({ "message": e }),
                            );
                            continue;
                        }
                    };

                    let shot_idx = counter_thread.fetch_add(1, Ordering::Relaxed) + 1;
                    let is_raw = is_raw_path(&path);
                    let orig_w = full_f32.width;
                    let orig_h = full_f32.height;

                    // Build 1600px WebGL2 preview proxy + 220px filmstrip thumbnail
                    let proxy_f32 = full_f32.downsample_max_edge(1600);
                    let proxy_rgb8 = proxy_f32.to_rgb8_image();
                    let Ok((proxy_jpeg, proxy_url)) = encode_rgb8_jpeg_data_url(&proxy_rgb8, 91)
                    else {
                        continue;
                    };
                    let thumb_rgb8 = proxy_f32.downsample_max_edge(220).to_rgb8_image();
                    let thumb_url = encode_rgb8_jpeg_data_url(&thumb_rgb8, 82)
                        .map(|(_, u)| u)
                        .unwrap_or_else(|_| proxy_url.clone());

                    let diagnostics = analyze_image(&proxy_f32);
                    let target_stats = compute_reference_stats(&proxy_f32);
                    let proposals = build_adaptive_proposals(&diagnostics, None);

                    let dyn_cfg = settings_thread
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|e| e.into_inner().clone());

                    // Update AppState.active_image so live sliders & compute_preview_lut immediately reflect this shot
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
                        // PreviewFirst mode: wait for operator to tweak & click Save in UI
                        continue;
                    }

                    // Refresh overlay cache if user modified PNG paths mid-session
                    if active_overlay_cache.config.landscape_frame_path
                        != dyn_cfg.overlay.landscape_frame_path
                        || active_overlay_cache.config.portrait_frame_path
                            != dyn_cfg.overlay.portrait_frame_path
                        || active_overlay_cache.config.logo_path != dyn_cfg.overlay.logo_path
                    {
                        if let Ok(rebuilt) =
                            PreparedOverlayCache::prepare(dyn_cfg.overlay.clone())
                        {
                            active_overlay_cache = rebuilt;
                        }
                    } else {
                        active_overlay_cache.config = dyn_cfg.overlay.clone();
                    }

                    let ref_stats_arc = app_state
                        .active_reference
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

                    let custom_lut_arc = match &dyn_cfg.grade {
                        GradeSpec::CustomLut { lut_id, .. } => app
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
                        &output_dir_thread,
                        shot_idx,
                        &dyn_cfg,
                        ref_stats_arc.as_deref(),
                        custom_lut_arc.as_deref(),
                        &active_overlay_cache,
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
                                    clean_path: clean_path
                                        .map(|p| p.to_string_lossy().to_string()),
                                    resolved_qr_url,
                                },
                            );

                            // Optional Auto-Print after saving (routed through multi-printer PrintQueueManager)
                            if dyn_cfg.auto_print && !dyn_cfg.suppress_individual_auto_print {
                                if let Some(print_cfg) = dyn_cfg.print_config.as_ref() {
                                    if app_state.print_queue.can_route_job(print_cfg) {
                                        let p_res = app_state
                                            .print_queue
                                            .enqueue_source_image_file(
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
                                serde_json::json!({ "message": format!("Failed saving '{}': {err}", file_name) }),
                            );
                        }
                    }
                }
            }
        })
        .map_err(|e| format!("Failed spawning camera watcher background thread: {e}"))?;

    Ok(LiveWatcherHandle {
        watch_dir,
        output_dir,
        stop_flag,
        paused_flag,
        shot_counter,
        dynamic_settings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_temp_and_hidden_files_rejected() {
        assert!(!is_valid_incoming_photo_path(Path::new("._IMG_0001.JPG")));
        assert!(!is_valid_incoming_photo_path(Path::new(".DS_Store")));
        assert!(!is_valid_incoming_photo_path(Path::new("IMG_0001.JPG.tmp")));
        assert!(!is_valid_incoming_photo_path(Path::new("IMG_0001.CR3.part")));
        assert!(is_valid_incoming_photo_path(Path::new("IMG_0001.CR3")));
        assert!(is_valid_incoming_photo_path(Path::new("DSC04210.JPG")));
    }

    #[test]
    fn test_resolve_unique_output_path_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = resolve_unique_output_path(dir.path(), "DSC_0100", "jpg");
        assert_eq!(p1.file_name().unwrap().to_str().unwrap(), "DSC_0100.jpg");
        std::fs::write(&p1, b"1").unwrap();

        let p2 = resolve_unique_output_path(dir.path(), "DSC_0100", "jpg");
        assert_eq!(
            p2.file_name().unwrap().to_str().unwrap(),
            "DSC_0100_graded.jpg"
        );
        std::fs::write(&p2, b"2").unwrap();

        let p3 = resolve_unique_output_path(dir.path(), "DSC_0100", "jpg");
        assert_eq!(
            p3.file_name().unwrap().to_str().unwrap(),
            "DSC_0100_graded_2.jpg"
        );
    }

    #[test]
    fn test_wait_for_stable_file_waits_for_chunked_writes() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("tethered_shot.jpg");
        let target_writer = target.clone();
        let stop = Arc::new(AtomicBool::new(false));

        let writer_handle = std::thread::spawn(move || {
            let mut f = File::create(&target_writer).unwrap();
            f.write_all(&[1u8; 1024]).unwrap();
            f.flush().unwrap();
            std::thread::sleep(Duration::from_millis(80));
            f.write_all(&[2u8; 2048]).unwrap();
            f.flush().unwrap();
        });

        let res = wait_for_stable_file(
            &target,
            &stop,
            Duration::from_millis(45),
            3,
            Duration::from_secs(3),
        );
        writer_handle.join().unwrap();
        assert!(res.is_ok());
        assert_eq!(std::fs::metadata(&target).unwrap().len(), 3072);
    }
}

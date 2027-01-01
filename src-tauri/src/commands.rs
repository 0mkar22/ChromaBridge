use crate::batch_processor::{
    execute_batch_job, scan_folder, BatchJobRequest, BatchScanRequest, BatchScanResult,
    BatchStrategy, BatchSummary,
};
use crate::camera_devices::{list_os_usb_cameras, UsbCameraDevice};
use crate::camera_watcher::{
    detect_dcim_folders as scan_dcim_folders, grade_composite_and_save_photo_with_qr_override,
    grade_single_photo_f32, resolve_unique_output_path, save_rgba8_to_disk,
    spawn_live_camera_watcher, LiveCaptureDynamicSettings, LiveCaptureStartRequest,
    LiveCaptureStatus, LiveExportFormat,
};
use crate::color_engine::adaptive::{
    build_adaptive_proposals, generate_adaptive_base_lut, query_gemini_vision, AdaptiveProposal,
    AdaptiveStyle, AiVisionRefinement,
};
use crate::color_engine::analyzer::{analyze_image, ImageDiagnostics, PaletteSwatch};
use crate::color_engine::crop::{apply_crop_and_straighten_f32, CropStraightenParams};
use crate::color_engine::live_smoother::{classify_scene_lighting, describe_exposure_status};
use crate::color_engine::lut::Lut3D;
use crate::color_engine::lut_parser::resample_lut_with_skin_protection;
use crate::color_engine::raw_decoder::{extract_fast_preview_rgb8, is_raw_path};
use crate::color_engine::reference_match::{
    compute_reference_stats, generate_reference_match_base_lut, ReferenceStats,
};
use crate::color_engine::sharpen::apply_luminance_unsharp_mask_f32;
use crate::color_engine::skin_smooth::apply_skin_smoothing_f32;
use crate::color_engine::{FineTuneParams, RgbF32Image};
use crate::delivery::google_drive::GDriveStatusSnapshot;
use crate::delivery::{GuestDeliveryConfig, GuestDeliveryStatusPayload, LiveWallSnapshot};
use crate::overlay_engine::{
    composite_overlays_with_qr_override, delete_event_overlay_preset, encode_qr_boolean_matrix,
    encode_rgba_png_data_url, inspect_overlay_png_preview, interpolate_qr_url,
    list_event_overlay_presets, load_event_overlay_preset, render_crisp_qr_card,
    save_event_overlay_preset, OverlayAssetPreview, OverlayConfig, OverlayPresetMeta,
    PreparedOverlayCache, QrBooleanMatrix, QrEcLevel, QrPreviewPayload,
};
use crate::photobooth_layout::{
    assemble_photobooth_sheet_300dpi, assemble_photobooth_sheet_300dpi_with_qr_override,
    PhotoBoothLayoutKind, PhotoBoothSheetOptions,
};
use crate::preset_manager::{
    delete_custom_lut_in_dir, delete_custom_preset_in_dir, import_custom_lut_in_dir,
    list_custom_luts_in_dir, list_custom_presets_in_dir, resolve_custom_lut_cached,
    save_custom_preset_in_dir, CustomLutMeta, CustomPreset,
};
use crate::print_calibration::{
    load_calibrations_from_dir, refill_tray_in_dir, set_tray_capacity_in_dir,
    upsert_calibration_in_dir, PrinterCalibrationProfile,
};
use crate::print_manager::{
    compute_cover_crop_rect, flatten_rgba8_to_opaque_white_rgb8, list_system_printers,
    open_printer_driver_properties_dialog, prepare_clean_print_ready_file,
    resolve_print_is_landscape, save_rgb8_jpeg_with_srgb_icc, PaperSizePreset,
    PrintExecutionReport, PrintFitMode, PrintJobConfig, PrintOrientation, PrinterInfo,
    LAST_PRINT_READY_FILENAME,
};
use crate::print_queue::{PrintQueueJob, PrintQueueSnapshot, PrinterPoolConfig};
use crate::session_manager::{
    create_session_in_dir, delete_session_in_dir, list_sessions_in_dir, load_session_in_dir,
    set_session_drive_folder_in_dir, update_session_in_dir, CreateEventSessionRequest,
    EventGradePreset, EventSession,
};
use crate::state::{
    saved_looks_dir, temp_print_dir, AppSettings, AppState, CachedReference, CachedTargetImage,
    SavedLookMeta, SavedLookRecord,
};
use crate::tether::types::TetherCameraInfo;
use crate::tether::{
    connect_and_spawn_tether_session, list_available_tether_cameras, ConnectTetherRequest,
    TetherSessionStatus, TetherWorkerCommand,
};
use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedImagePayload {
    pub source_label: String,
    pub source_path: Option<String>,
    pub source_is_raw: bool,
    pub orig_width: u32,
    pub orig_height: u32,
    pub proxy_width: u32,
    pub proxy_height: u32,
    pub proxy_data_url: String,
    pub diagnostics: ImageDiagnostics,
    pub proposals: Vec<AdaptiveProposal>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceAnalysisPayload {
    pub name: String,
    pub thumb_data_url: String,
    pub palette: Vec<PaletteSwatch>,
    pub luma_curve_preview: Vec<f32>,
    pub mean_l: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GradeSpec {
    #[serde(rename_all = "camelCase")]
    Adaptive {
        style: AdaptiveStyle,
        skin_protection: f32,
    },
    #[serde(rename_all = "camelCase")]
    Reference {
        color_match: f32,
        tone_match: f32,
        skin_protection: f32,
    },
    #[serde(rename_all = "camelCase")]
    CustomLut {
        lut_id: String,
        #[serde(default)]
        skin_protection: f32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewLutPayload {
    pub size: usize,
    pub data: Vec<f32>,
    pub grade_title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailPayload {
    pub path: String,
    pub data_url: String,
    pub orig_width: u32,
    pub orig_height: u32,
    pub is_raw: bool,
}

pub(crate) fn encode_rgb8_jpeg_data_url(
    rgb: &RgbImage,
    quality: u8,
) -> Result<(Vec<u8>, String), String> {
    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    let mut enc = JpegEncoder::new_with_quality(&mut cursor, quality);
    enc.encode_image(rgb)
        .map_err(|e| format!("Failed encoding preview JPEG: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
    let url = format!("data:image/jpeg;base64,{b64}");
    Ok((buf, url))
}

#[allow(clippy::too_many_arguments)]
fn store_loaded_target(
    rgb_preview: RgbImage,
    orig_w: u32,
    orig_h: u32,
    source_label: String,
    source_path: Option<String>,
    source_is_raw: bool,
    warnings: Vec<String>,
    state: &AppState,
) -> Result<LoadedImagePayload, String> {
    let proxy_w = rgb_preview.width();
    let proxy_h = rgb_preview.height();
    let (jpeg_bytes, data_url) = encode_rgb8_jpeg_data_url(&rgb_preview, 92)?;
    let proxy_f32 = RgbF32Image::from_dynamic_image(&DynamicImage::ImageRgb8(rgb_preview));
    let diagnostics = analyze_image(&proxy_f32);
    let target_stats = compute_reference_stats(&proxy_f32);

    // Reset previous image's AI refinement on new image load
    if let Ok(mut ai_guard) = state.ai_refinement.lock() {
        *ai_guard = None;
    }
    if let Ok(mut sm_guard) = state.live_smoother.lock() {
        sm_guard.reset();
    }

    let proposals = build_adaptive_proposals(&diagnostics, None);

    let cached = CachedTargetImage {
        source_label: source_label.clone(),
        source_path: source_path.clone(),
        source_is_raw,
        orig_width: orig_w,
        orig_height: orig_h,
        proxy_f32,
        proxy_jpeg_bytes: jpeg_bytes,
        proxy_data_url: data_url.clone(),
        diagnostics: diagnostics.clone(),
        target_stats,
    };

    if let Ok(mut guard) = state.active_image.lock() {
        *guard = Some(cached);
    }

    Ok(LoadedImagePayload {
        source_label,
        source_path,
        source_is_raw,
        orig_width: orig_w,
        orig_height: orig_h,
        proxy_width: proxy_w,
        proxy_height: proxy_h,
        proxy_data_url: data_url,
        diagnostics,
        proposals,
        warnings,
    })
}

fn build_base_lut_for_active(
    size: usize,
    grade: &GradeSpec,
    app: &AppHandle,
    state: &AppState,
) -> Result<(Lut3D, String), String> {
    if let GradeSpec::CustomLut {
        lut_id,
        skin_protection,
    } = grade
    {
        if lut_id.trim().is_empty() {
            return Ok((Lut3D::identity(size), "Custom LUT".to_string()));
        }
        let app_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
        let (name, lut_arc) = resolve_custom_lut_cached(lut_id, &app_dir, state)?;
        let resampled = resample_lut_with_skin_protection(&lut_arc, size, *skin_protection);
        return Ok((resampled, name));
    }

    let active_guard = state
        .active_image
        .lock()
        .map_err(|_| "State lock poisoned".to_string())?;

    let Some(target) = active_guard.as_ref() else {
        return Ok((Lut3D::identity(size), "Neutral".to_string()));
    };

    match grade {
        GradeSpec::Adaptive {
            style,
            skin_protection,
        } => {
            let ai_guard = state.ai_refinement.lock().ok();
            let ai_ref = ai_guard.as_ref().and_then(|g| g.as_ref());
            let lut = generate_adaptive_base_lut(
                size,
                *style,
                *skin_protection,
                &target.diagnostics,
                ai_ref,
            );
            Ok((lut, style.display_name().to_string()))
        }
        GradeSpec::Reference {
            color_match,
            tone_match,
            skin_protection,
        } => {
            let ref_guard = state
                .active_reference
                .lock()
                .map_err(|_| "Reference lock poisoned".to_string())?;
            let Some(active_ref) = ref_guard.as_ref() else {
                return Ok((Lut3D::identity(size), "Reference Match".to_string()));
            };
            let lut = generate_reference_match_base_lut(
                size,
                &target.target_stats,
                &active_ref.stats,
                *color_match,
                *tone_match,
                *skin_protection,
            );
            Ok((lut, format!("Ref - {}", active_ref.name)))
        }
        GradeSpec::CustomLut { .. } => unreachable!(),
    }
}

#[tauri::command]
pub async fn load_local_image(
    path: String,
    state: State<'_, AppState>,
) -> Result<LoadedImagePayload, String> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        return Err(format!("File '{}' does not exist.", p.display()));
    }
    let is_raw = is_raw_path(&p);
    let p_clone = p.clone();
    let (rgb, orig_w, orig_h) = tauri::async_runtime::spawn_blocking(move || {
        if is_raw {
            // For single-image grading / spot-check of RAW files, develop into f32 and downsample to 1600px proxy
            // so white balance & demosaiced tones match batch output accurately (falling back to embedded preview only if needed)
            match crate::color_engine::raw_decoder::develop_raw_f32(&p_clone) {
                Ok(f32_img) => {
                    let ow = f32_img.width;
                    let oh = f32_img.height;
                    let proxy = f32_img.downsample_max_edge(1600).to_rgb8_image();
                    Ok((proxy, ow, oh))
                }
                Err(_) => extract_fast_preview_rgb8(&p_clone, 1600),
            }
        } else {
            extract_fast_preview_rgb8(&p_clone, 1600)
        }
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))??;

    let label = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Local Image")
        .to_string();

    store_loaded_target(
        rgb,
        orig_w,
        orig_h,
        label,
        Some(p.to_string_lossy().to_string()),
        is_raw,
        Vec::new(),
        &state,
    )
}

#[tauri::command]
pub async fn load_clipboard_image(
    bytes_base64: String,
    label: String,
    state: State<'_, AppState>,
) -> Result<LoadedImagePayload, String> {
    let clean_b64 = bytes_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(bytes_base64.as_str());
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64.trim())
        .map_err(|e| format!("Invalid clipboard image base64: {e}"))?;

    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("Unsupported clipboard image format: {e}"))?;
    let orig_w = dyn_img.width();
    let orig_h = dyn_img.height();
    let f32_img = RgbF32Image::from_dynamic_image(&dyn_img).downsample_max_edge(1600);
    let rgb = f32_img.to_rgb8_image();

    store_loaded_target(
        rgb,
        orig_w,
        orig_h,
        if label.trim().is_empty() {
            "Pasted Image".to_string()
        } else {
            label
        },
        None,
        false,
        Vec::new(),
        &state,
    )
}

#[tauri::command]
pub async fn load_reference_from_path(
    path: String,
    state: State<'_, AppState>,
) -> Result<ReferenceAnalysisPayload, String> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        return Err(format!("Reference file '{}' not found.", p.display()));
    }
    let p_clone = p.clone();
    let (rgb, _, _) =
        tauri::async_runtime::spawn_blocking(move || extract_fast_preview_rgb8(&p_clone, 512))
            .await
            .map_err(|e| format!("Task join error: {e}"))??;

    let name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Reference")
        .to_string();

    store_reference_rgb8(rgb, name, &state)
}

#[tauri::command]
pub async fn load_reference_from_bytes(
    bytes_base64: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<ReferenceAnalysisPayload, String> {
    let clean_b64 = bytes_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(bytes_base64.as_str());
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64.trim())
        .map_err(|e| format!("Invalid reference image data: {e}"))?;

    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("Unsupported reference image format: {e}"))?;
    let f32_img = RgbF32Image::from_dynamic_image(&dyn_img).downsample_max_edge(512);
    let rgb = f32_img.to_rgb8_image();

    let clean_name = if name.trim().is_empty() {
        "Pasted Still".to_string()
    } else {
        name
    };
    store_reference_rgb8(rgb, clean_name, &state)
}

fn store_reference_rgb8(
    rgb: RgbImage,
    name: String,
    state: &AppState,
) -> Result<ReferenceAnalysisPayload, String> {
    let f32_img = RgbF32Image::from_dynamic_image(&DynamicImage::ImageRgb8(rgb));
    let stats = compute_reference_stats(&f32_img);
    let thumb_rgb = f32_img.downsample_max_edge(320).to_rgb8_image();
    let (thumb_bytes, thumb_url) = encode_rgb8_jpeg_data_url(&thumb_rgb, 88)?;

    let payload = ReferenceAnalysisPayload {
        name: name.clone(),
        thumb_data_url: thumb_url.clone(),
        palette: stats.palette.clone(),
        luma_curve_preview: stats.luma_curve_preview.clone(),
        mean_l: stats.mean_l,
    };

    if let Ok(mut guard) = state.active_reference.lock() {
        *guard = Some(CachedReference {
            name,
            thumb_data_url: thumb_url,
            thumb_jpeg_bytes: thumb_bytes,
            stats: Arc::new(stats),
        });
    }

    Ok(payload)
}

#[tauri::command]
pub async fn save_reference_look(
    name: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SavedLookMeta, String> {
    let active_ref = {
        let guard = state
            .active_reference
            .lock()
            .map_err(|_| "Reference state lock poisoned".to_string())?;
        guard
            .clone()
            .ok_or_else(|| "Load a reference image first before saving a look.".to_string())?
    };

    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let looks_dir = saved_looks_dir(&app_dir)?;

    let id = Uuid::new_v4().to_string();
    let clean_name = if name.trim().is_empty() {
        active_ref.name.clone()
    } else {
        name.trim().to_string()
    };

    let record = SavedLookRecord {
        id: id.clone(),
        name: clean_name.clone(),
        thumb_data_url: active_ref.thumb_data_url.clone(),
        stats: (*active_ref.stats).clone(),
    };

    let file_path = looks_dir.join(format!("{id}.json"));
    let json = serde_json::to_string(&record)
        .map_err(|e| format!("Failed serializing Saved Look: {e}"))?;
    std::fs::write(&file_path, json).map_err(|e| format!("Failed saving look file: {e}"))?;

    let _ = active_ref.thumb_jpeg_bytes;
    Ok(SavedLookMeta {
        id,
        name: clean_name,
        thumb_data_url: record.thumb_data_url,
        palette: record.stats.palette,
        luma_curve_preview: record.stats.luma_curve_preview,
    })
}

#[tauri::command]
pub async fn list_saved_looks(app: AppHandle) -> Result<Vec<SavedLookMeta>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let looks_dir = saved_looks_dir(&app_dir)?;

    let mut metas = Vec::new();
    let entries = std::fs::read_dir(&looks_dir)
        .map_err(|e| format!("Failed reading saved_looks dir: {e}"))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(rec) = serde_json::from_str::<SavedLookRecord>(&raw) {
                metas.push(SavedLookMeta {
                    id: rec.id,
                    name: rec.name,
                    thumb_data_url: rec.thumb_data_url,
                    palette: rec.stats.palette,
                    luma_curve_preview: rec.stats.luma_curve_preview,
                });
            }
        }
    }
    metas.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(metas)
}

#[tauri::command]
pub async fn select_saved_look(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ReferenceAnalysisPayload, String> {
    let rec = load_saved_look_record(&id, &app)?;
    let payload = ReferenceAnalysisPayload {
        name: rec.name.clone(),
        thumb_data_url: rec.thumb_data_url.clone(),
        palette: rec.stats.palette.clone(),
        luma_curve_preview: rec.stats.luma_curve_preview.clone(),
        mean_l: rec.stats.mean_l,
    };

    if let Ok(mut guard) = state.active_reference.lock() {
        *guard = Some(CachedReference {
            name: rec.name,
            thumb_data_url: rec.thumb_data_url,
            thumb_jpeg_bytes: Vec::new(),
            stats: Arc::new(rec.stats),
        });
    }

    Ok(payload)
}

#[tauri::command]
pub async fn delete_saved_look(id: String, app: AppHandle) -> Result<(), String> {
    let clean_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let path = saved_looks_dir(&app_dir)?.join(format!("{clean_id}.json"));
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| format!("Failed deleting saved look: {e}"))?;
    }
    Ok(())
}

fn load_saved_look_record(id: &str, app: &AppHandle) -> Result<SavedLookRecord, String> {
    let clean_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let path = saved_looks_dir(&app_dir)?.join(format!("{clean_id}.json"));
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Saved look '{clean_id}' not found: {e}"))?;
    serde_json::from_str::<SavedLookRecord>(&raw)
        .map_err(|e| format!("Corrupt saved look file: {e}"))
}

#[tauri::command]
pub async fn compute_preview_lut(
    grade: GradeSpec,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PreviewLutPayload, String> {
    let (lut, title) = build_base_lut_for_active(17, &grade, &app, &state)?;
    Ok(PreviewLutPayload {
        size: lut.size,
        data: lut.to_flat_f32(),
        grade_title: title,
    })
}

#[tauri::command]
pub async fn export_cube_lut(
    grade: GradeSpec,
    fine_tune: FineTuneParams,
    dest_path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (base_lut, title) = build_base_lut_for_active(33, &grade, &app, &state)?;
    let baked = base_lut.bake_with_fine_tune(&fine_tune, true);
    let cube_str = baked.to_cube_string(&format!("ChromaBridge - {title}"));
    let out_path = PathBuf::from(dest_path.trim());
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&out_path, cube_str)
        .map_err(|e| format!("Failed writing .cube LUT file: {e}"))?;
    Ok(out_path.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn refine_ai_vision(
    state: State<'_, AppState>,
) -> Result<(AiVisionRefinement, Vec<AdaptiveProposal>), String> {
    let api_key = {
        let guard = state
            .settings
            .lock()
            .map_err(|_| "Settings lock poisoned".to_string())?;
        guard.gemini_api_key.clone()
    };

    let (jpeg_bytes, diag) = {
        let guard = state
            .active_image
            .lock()
            .map_err(|_| "Active image lock poisoned".to_string())?;
        let target = guard
            .as_ref()
            .ok_or_else(|| "Load an image first before running AI Vision analysis.".to_string())?;
        (target.proxy_jpeg_bytes.clone(), target.diagnostics.clone())
    };

    let diag_clone = diag.clone();
    let refinement = tauri::async_runtime::spawn_blocking(move || {
        query_gemini_vision(&jpeg_bytes, &api_key, &diag_clone)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))??;

    let proposals = build_adaptive_proposals(&diag, Some(&refinement));
    if let Ok(mut ai_guard) = state.ai_refinement.lock() {
        *ai_guard = Some(refinement.clone());
    }

    Ok((refinement, proposals))
}

#[tauri::command]
pub async fn scan_batch_folder(config: BatchScanRequest) -> Result<BatchScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || scan_folder(&config))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
pub async fn extract_thumbnail(path: String, max_edge: u32) -> Result<ThumbnailPayload, String> {
    let p = PathBuf::from(path.trim());
    let is_raw = is_raw_path(&p);
    let edge = max_edge.clamp(96, 1024);
    let p_clone = p.clone();

    let (rgb, orig_w, orig_h) =
        tauri::async_runtime::spawn_blocking(move || extract_fast_preview_rgb8(&p_clone, edge))
            .await
            .map_err(|e| format!("Task join error: {e}"))??;

    let (_, data_url) = encode_rgb8_jpeg_data_url(&rgb, 82)?;
    Ok(ThumbnailPayload {
        path,
        data_url,
        orig_width: orig_w,
        orig_height: orig_h,
        is_raw,
    })
}

#[tauri::command]
pub async fn start_batch_grade(
    job: BatchJobRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BatchSummary, String> {
    // Resolve reference stats or custom .cube LUT once across the worker pool
    let ref_stats: Option<Arc<ReferenceStats>> = match &job.strategy {
        BatchStrategy::AdaptivePerImage { .. } | BatchStrategy::CustomLut { .. } => None,
        BatchStrategy::ReferenceMatch { saved_look_id, .. } => {
            if let Some(look_id) = saved_look_id.as_ref().filter(|s| !s.trim().is_empty()) {
                let rec = load_saved_look_record(look_id, &app)?;
                Some(Arc::new(rec.stats))
            } else {
                let guard = state
                    .active_reference
                    .lock()
                    .map_err(|_| "Reference lock poisoned".to_string())?;
                guard.as_ref().map(|r| Arc::clone(&r.stats))
            }
        }
    };

    let custom_lut: Option<Arc<Lut3D>> = match &job.strategy {
        BatchStrategy::CustomLut { lut_id, .. } => {
            let app_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
            let (_, lut_arc) = resolve_custom_lut_cached(lut_id, &app_dir, &state)?;
            Some(lut_arc)
        }
        _ => None,
    };

    let raw_concurrency = state
        .settings
        .lock()
        .map(|s| s.raw_concurrency)
        .unwrap_or(2);

    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut c_guard) = state.batch_cancel_flag.lock() {
        *c_guard = Arc::clone(&cancel_flag);
    }

    let app_emitter = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        execute_batch_job(
            &job,
            ref_stats,
            custom_lut,
            raw_concurrency,
            cancel_flag,
            move |progress| {
                let _ = app_emitter.emit("batch-progress", progress);
            },
        )
    })
    .await
    .map_err(|e| format!("Batch task join error: {e}"))?
}

#[tauri::command]
pub async fn cancel_batch_grade(state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(guard) = state.batch_cancel_flag.lock() {
        guard.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let guard = state
        .settings
        .lock()
        .map_err(|_| "Settings lock poisoned".to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
pub async fn update_app_settings(
    settings: AppSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    settings.save_to_dir(&app_dir)?;
    if let Ok(mut guard) = state.settings.lock() {
        *guard = settings;
    }
    Ok(())
}

/// Exports the currently loaded standalone image at full resolution (developing RAW in `f32` if source path provided,
/// or grading the loaded buffer) with optional post-LUT Frame/Logo/QR compositing and Clean dual-save.
#[tauri::command]
pub async fn export_standalone_graded_image(
    source_path: Option<String>,
    dest_path: String,
    grade: GradeSpec,
    fine_tune: FineTuneParams,
    overlay: Option<OverlayConfig>,
    crop: Option<CropStraightenParams>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (base_lut, _) = build_base_lut_for_active(33, &grade, &app, &state)?;
    let full_lut = base_lut.bake_with_fine_tune(&fine_tune, true);

    let (fallback_proxy, label_name) = {
        let guard = state
            .active_image
            .lock()
            .map_err(|_| "State lock poisoned".to_string())?;
        (
            guard.as_ref().map(|t| t.proxy_f32.clone()),
            guard
                .as_ref()
                .map(|t| t.source_label.clone())
                .unwrap_or_else(|| "photo.jpg".to_string()),
        )
    };

    let out = PathBuf::from(dest_path.trim());
    let delivery = Arc::clone(&state.delivery);
    tauri::async_runtime::spawn_blocking(move || {
        let mut img = if let Some(sp) = source_path
            .as_ref()
            .map(|s| Path::new(s.trim()))
            .filter(|p| p.exists())
        {
            crate::color_engine::raw_decoder::decode_any_image_f32(sp)?
        } else {
            fallback_proxy.ok_or_else(|| "No active image loaded to export.".to_string())?
        };

        if let Some(crop_cfg) = crop.as_ref().filter(|c| !c.is_identity()) {
            img = apply_crop_and_straighten_f32(&img, crop_cfg);
        }

        full_lut.apply_in_place_f32(&mut img);
        apply_skin_smoothing_f32(&mut img, fine_tune.skin_smoothing, fine_tune.intensity);
        apply_luminance_unsharp_mask_f32(&mut img, fine_tune.sharpness, fine_tune.intensity);
        let ext = out
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("jpg")
            .to_ascii_lowercase();

        let prepared_delivery = delivery.prepare_for_shot();
        let logo_for_wall = overlay.as_ref().and_then(|c| c.logo_path.clone());
        let src_key = source_path.as_deref().unwrap_or(&label_name).to_string();

        if let Some(ov_cfg) = overlay.filter(|c| {
            c.has_any_active_layer()
                || (c.enable_qr && prepared_delivery.qr_url_override.is_some())
        }) {
            if ov_cfg.also_save_clean_copy {
                if let Some(parent) = out.parent() {
                    let stem = out
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("photo");
                    let clean_fmt = if ext == "png" {
                        LiveExportFormat::Png
                    } else {
                        LiveExportFormat::Jpeg
                    };
                    let _ = crate::camera_watcher::save_rgb_f32_clean_copy(
                        &img, parent, stem, clean_fmt, 95,
                    );
                }
            }

            let cache = PreparedOverlayCache::prepare(ov_cfg)?;
            let (rgba, qr_u) = composite_overlays_with_qr_override(
                &img,
                &cache,
                &label_name,
                1,
                prepared_delivery.qr_url_override.as_deref(),
            )?;
            match ext.as_str() {
                "png" => rgba
                    .save_with_format(&out, image::ImageFormat::Png)
                    .map_err(|e| format!("Failed saving PNG: {e}"))?,
                _ => {
                    let rgb8 = flatten_rgba8_to_opaque_white_rgb8(&rgba);
                    save_rgb8_jpeg_with_srgb_icc(&rgb8, &out, 95)?;
                }
            }
            delivery.finalize_saved_shot(
                &prepared_delivery,
                &src_key,
                &out,
                &label_name,
                1,
                qr_u.as_deref(),
                logo_for_wall.as_deref(),
            );
            return Ok(out.to_string_lossy().to_string());
        }

        match ext.as_str() {
            "png" => img
                .to_rgb8_image()
                .save_with_format(&out, image::ImageFormat::Png)
                .map_err(|e| format!("Failed saving PNG: {e}"))?,
            "tif" | "tiff" => img
                .to_rgb16_image()
                .save_with_format(&out, image::ImageFormat::Tiff)
                .map_err(|e| format!("Failed saving 16-bit TIFF: {e}"))?,
            _ => {
                let rgb8 = img.to_rgb8_image();
                save_rgb8_jpeg_with_srgb_icc(&rgb8, &out, 95)?;
            }
        }
        Ok(out.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Export task join error: {e}"))?
}

// --- Feature 1: Live Camera Auto-Import IPC Commands ---

#[tauri::command]
pub async fn detect_dcim_folders() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(scan_dcim_folders)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn start_live_capture(
    config: LiveCaptureStartRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LiveCaptureStatus, String> {
    // Stop any previous watcher cleanly first
    if let Ok(mut guard) = state.live_watcher.lock() {
        if let Some(prev) = guard.take() {
            prev.stop_flag.store(true, Ordering::Relaxed);
        }
    }

    let watch_dir_str = config.watch_dir.clone();
    let output_dir_str = config.output_dir.clone();
    let handle = spawn_live_camera_watcher(config, app.clone())?;

    // Persist last-used watch & output directories in AppSettings
    if let Ok(mut s_guard) = state.settings.lock() {
        s_guard.last_live_watch_dir = watch_dir_str.clone();
        s_guard.last_live_output_dir = output_dir_str.clone();
        if let Ok(app_dir) = app.path().app_data_dir() {
            let _ = s_guard.save_to_dir(&app_dir);
        }
    }

    if let Ok(mut guard) = state.live_watcher.lock() {
        *guard = Some(handle);
    }

    Ok(LiveCaptureStatus {
        running: true,
        paused: false,
        watch_dir: Some(watch_dir_str),
        output_dir: Some(output_dir_str),
        shots_captured: 0,
    })
}

#[tauri::command]
pub async fn update_live_capture_settings(
    settings: LiveCaptureDynamicSettings,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if let Ok(guard) = state.live_watcher.lock() {
        if let Some(handle) = guard.as_ref() {
            if let Ok(mut dyn_guard) = handle.dynamic_settings.lock() {
                *dyn_guard = settings.clone();
            }
        }
    }
    if let Ok(t_guard) = state.tether_session.lock() {
        if let Some(t_handle) = t_guard.as_ref() {
            if let Ok(mut dyn_guard) = t_handle.dynamic_settings.lock() {
                *dyn_guard = settings;
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_live_capture(
    paused: bool,
    state: State<'_, AppState>,
) -> Result<LiveCaptureStatus, String> {
    let guard = state
        .live_watcher
        .lock()
        .map_err(|_| "Live watcher lock poisoned".to_string())?;
    if let Some(handle) = guard.as_ref() {
        handle.paused_flag.store(paused, Ordering::Relaxed);
        return Ok(LiveCaptureStatus {
            running: !handle.stop_flag.load(Ordering::Relaxed),
            paused,
            watch_dir: Some(handle.watch_dir.to_string_lossy().to_string()),
            output_dir: Some(handle.output_dir.to_string_lossy().to_string()),
            shots_captured: handle.shot_counter.load(Ordering::Relaxed),
        });
    }
    Ok(LiveCaptureStatus {
        running: false,
        paused: false,
        watch_dir: None,
        output_dir: None,
        shots_captured: 0,
    })
}

#[tauri::command]
pub async fn stop_live_capture(state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut guard) = state.live_watcher.lock() {
        if let Some(prev) = guard.take() {
            prev.stop_flag.store(true, Ordering::Relaxed);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_live_capture_status(
    state: State<'_, AppState>,
) -> Result<LiveCaptureStatus, String> {
    let guard = state
        .live_watcher
        .lock()
        .map_err(|_| "Live watcher lock poisoned".to_string())?;
    if let Some(handle) = guard.as_ref() {
        let running = !handle.stop_flag.load(Ordering::Relaxed);
        if running {
            return Ok(LiveCaptureStatus {
                running: true,
                paused: handle.paused_flag.load(Ordering::Relaxed),
                watch_dir: Some(handle.watch_dir.to_string_lossy().to_string()),
                output_dir: Some(handle.output_dir.to_string_lossy().to_string()),
                shots_captured: handle.shot_counter.load(Ordering::Relaxed),
            });
        }
    }
    Ok(LiveCaptureStatus {
        running: false,
        paused: false,
        watch_dir: None,
        output_dir: None,
        shots_captured: 0,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLivePhotoRequest {
    pub source_path: String,
    pub output_dir: String,
    pub shot_index: usize,
    pub settings: LiveCaptureDynamicSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLivePhotoResult {
    pub saved_path: String,
    pub clean_path: Option<String>,
    pub resolved_qr_url: Option<String>,
    pub printed: bool,
}

#[tauri::command]
pub async fn save_live_photo(
    request: SaveLivePhotoRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SaveLivePhotoResult, String> {
    let ref_stats = state
        .active_reference
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

    let custom_lut = match &request.settings.grade {
        GradeSpec::CustomLut { lut_id, .. } => app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| resolve_custom_lut_cached(lut_id, &dir, &state).ok())
            .map(|(_, l)| l),
        _ => None,
    };

    let print_queue = Arc::clone(&state.print_queue);
    let delivery = Arc::clone(&state.delivery);

    tauri::async_runtime::spawn_blocking(move || {
        let src_key = request.source_path.trim().to_string();
        let src = PathBuf::from(&src_key);
        let out_dir = PathBuf::from(request.output_dir.trim());
        let cache = PreparedOverlayCache::prepare(request.settings.overlay.clone())?;
        let prepared_delivery = delivery.prepare_for_shot();

        let (saved_path, clean_path, resolved_qr_url) =
            grade_composite_and_save_photo_with_qr_override(
                &src,
                &out_dir,
                request.shot_index,
                &request.settings,
                ref_stats.as_deref(),
                custom_lut.as_deref(),
                &cache,
                None,
                prepared_delivery.qr_url_override.as_deref(),
            )?;

        let file_name = saved_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("live_photo.jpg")
            .to_string();
        delivery.finalize_saved_shot(
            &prepared_delivery,
            &src_key,
            &saved_path,
            &file_name,
            request.shot_index,
            resolved_qr_url.as_deref(),
            request.settings.overlay.logo_path.as_deref(),
        );

        let mut printed = false;
        if request.settings.auto_print && !request.settings.suppress_individual_auto_print {
            if let Some(print_cfg) = request.settings.print_config.as_ref() {
                if print_queue.can_route_job(print_cfg) {
                    let label = saved_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("live_photo.jpg");
                    print_queue.enqueue_source_image_file(&saved_path, label, print_cfg)?;
                    printed = true;
                }
            }
        }

        Ok(SaveLivePhotoResult {
            saved_path: saved_path.to_string_lossy().to_string(),
            clean_path: clean_path.map(|p| p.to_string_lossy().to_string()),
            resolved_qr_url,
            printed,
        })
    })
    .await
    .map_err(|e| format!("Save live photo join error: {e}"))?
}

// --- Feature 2: Overlay, PNG Frame, Logo & Crisp QR Preview / Presets Commands ---

#[tauri::command]
pub async fn load_overlay_asset_preview(path: String) -> Result<OverlayAssetPreview, String> {
    let p = PathBuf::from(path.trim());
    tauri::async_runtime::spawn_blocking(move || inspect_overlay_png_preview(&p, 640))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPreviewRequest {
    pub url_template: String,
    pub sample_file_name: String,
    pub shot_index: usize,
    pub size_pct: f32,
    pub fg_hex: String,
    pub bg_hex: String,
    pub quiet_modules: u32,
    pub rounded_card: bool,
    pub ec_level: crate::overlay_engine::QrEcLevel,
}

#[tauri::command]
pub async fn generate_qr_preview(req: QrPreviewRequest) -> Result<QrPreviewPayload, String> {
    let resolved_url = interpolate_qr_url(
        &req.url_template,
        &req.sample_file_name,
        req.shot_index.max(1),
        None,
    );
    if resolved_url.is_empty() {
        return Err("Enter a gallery URL or template to preview QR code.".to_string());
    }
    let card_px = 240u32;
    let card = render_crisp_qr_card(
        &resolved_url,
        card_px,
        &req.fg_hex,
        &req.bg_hex,
        req.quiet_modules,
        req.rounded_card,
        req.ec_level,
    )?;
    let data_url = encode_rgba_png_data_url(&card)?;
    Ok(QrPreviewPayload {
        data_url,
        resolved_url,
        small_size_warning: req.size_pct < 9.0,
        card_px: card.width(),
    })
}

#[tauri::command]
pub async fn generate_qr_matrix(
    url: String,
    ec_level: Option<QrEcLevel>,
) -> Result<QrBooleanMatrix, String> {
    encode_qr_boolean_matrix(&url, ec_level.unwrap_or(QrEcLevel::M))
}

fn decode_opaque_white_rgb8_from_png_base64(png_base64: &str) -> Result<RgbImage, String> {
    let clean_b64 = png_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(png_base64)
        .trim();
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64)
        .map_err(|e| format!("Invalid QR card PNG base64: {e}"))?;
    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("Failed decoding QR card PNG bytes: {e}"))?;
    Ok(flatten_rgba8_to_opaque_white_rgb8(&dyn_img.to_rgba8()))
}

/// Saves a rendered 300-DPI Event QR Card as an opaque 24-bit sRGB PNG without applying any photo color grade.
#[tauri::command]
pub async fn save_raw_png_card(png_base64: String, dest_path: String) -> Result<String, String> {
    let dest = PathBuf::from(dest_path.trim());
    if dest.as_os_str().is_empty() {
        return Err("Destination file path cannot be empty.".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let rgb8 = decode_opaque_white_rgb8_from_png_base64(&png_base64)?;
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "Failed creating destination folder '{}': {e}",
                        parent.display()
                    )
                })?;
            }
        }
        DynamicImage::ImageRgb8(rgb8)
            .save_with_format(&dest, image::ImageFormat::Png)
            .map_err(|e| format!("Failed saving 300-DPI Event QR Card PNG: {e}"))?;
        Ok(dest.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Save QR card task join error: {e}"))?
}

/// Sends a rendered 300-DPI Event QR Card directly to the print queue as an opaque 24-bit sRGB image
/// with embedded `sRGB IEC61966-2.1` ICC profile, bypassing per-photo 3D LUT / color grading.
#[tauri::command]
pub async fn print_raw_png_card(
    png_base64: String,
    label: String,
    print_job: PrintJobConfig,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintQueueJob, String> {
    persist_printer_selection_settings(&print_job, &app, &state);
    let spool_dir = temp_print_dir()?;
    let print_job_clone = print_job.clone();
    let ready_path = tauri::async_runtime::spawn_blocking(move || -> Result<PathBuf, String> {
        let rgb8 = decode_opaque_white_rgb8_from_png_base64(&png_base64)?;
        let token = &Uuid::new_v4().to_string()[..10];
        let raw_png = spool_dir.join(format!("cb_qrcard_src_{token}.png"));
        let ready_jpg = spool_dir.join(format!("cb_qrcard_ready_{token}.jpg"));
        DynamicImage::ImageRgb8(rgb8)
            .save_with_format(&raw_png, image::ImageFormat::Png)
            .map_err(|e| format!("Failed spooling QR card PNG: {e}"))?;
        prepare_clean_print_ready_file(&raw_png, &print_job_clone, &ready_jpg)?;
        let _ = std::fs::remove_file(&raw_png);
        Ok(ready_jpg)
    })
    .await
    .map_err(|e| format!("Print QR card spool join error: {e}"))??;

    let clean_label = if label.trim().is_empty() {
        "Event Gallery QR Card".to_string()
    } else {
        label.trim().to_string()
    };
    state
        .print_queue
        .enqueue_ready_file(&ready_path, &clean_label, &print_job)
}

#[tauri::command]
pub async fn save_overlay_preset(
    name: String,
    config: OverlayConfig,
    app: AppHandle,
) -> Result<OverlayPresetMeta, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    save_event_overlay_preset(&app_dir, &name, config)
}

#[tauri::command]
pub async fn list_overlay_presets(app: AppHandle) -> Result<Vec<OverlayPresetMeta>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    list_event_overlay_presets(&app_dir)
}

#[tauri::command]
pub async fn load_overlay_preset(id: String, app: AppHandle) -> Result<OverlayConfig, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    load_event_overlay_preset(&app_dir, &id)
}

#[tauri::command]
pub async fn delete_overlay_preset(id: String, app: AppHandle) -> Result<(), String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    delete_event_overlay_preset(&app_dir, &id)
}

// --- Feature 3: Cross-Platform Direct Silent Printing Commands ---

#[tauri::command]
pub async fn list_printers() -> Result<Vec<PrinterInfo>, String> {
    tauri::async_runtime::spawn_blocking(list_system_printers)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintImageRequest {
    /// Optional fallback pre-rendered file path (used ONLY if `source_path` and active canvas proxy are absent).
    pub already_rendered_path: Option<String>,
    /// Ungraded original file path (RAW/JPEG/PNG or ungraded snapshot) to grade 1:1 with active screen settings.
    pub source_path: Option<String>,
    pub grade: GradeSpec,
    pub fine_tune: FineTuneParams,
    pub overlay: Option<OverlayConfig>,
    #[serde(default)]
    pub crop: Option<CropStraightenParams>,
    pub print_job: PrintJobConfig,
    #[serde(default)]
    pub rotation_deg: Option<u16>,
    #[serde(default)]
    pub shot_index: Option<usize>,
}

/// Renders the exact 1:1 WebGL2-parity ready-to-print `24bpp` sRGB JPEG (with embedded `sRGB IEC61966-2.1` ICC profile)
/// to `<temp_print_dir>/cb_last_print_ready.jpg` and records it in `state.last_print_file`.
async fn build_verified_print_ready_file(
    request: &PrintImageRequest,
    app: &AppHandle,
    state: &State<'_, AppState>,
) -> Result<PathBuf, String> {
    let (fallback_proxy, active_src_path, label_name) = {
        let guard = state
            .active_image
            .lock()
            .map_err(|_| "State lock poisoned".to_string())?;
        (
            guard.as_ref().map(|t| t.proxy_f32.clone()),
            guard.as_ref().and_then(|t| t.source_path.clone()),
            guard
                .as_ref()
                .map(|t| t.source_label.clone())
                .unwrap_or_else(|| "print_photo.jpg".to_string()),
        )
    };

    let req_src_clean = request
        .source_path
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).exists());
    let active_src_clean = active_src_path
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).exists());

    let resolved_src = req_src_clean.clone().or(active_src_clean.clone());
    let matches_active_target = match (&req_src_clean, &active_src_clean) {
        (Some(req_s), Some(act_s)) => req_s == act_s,
        (None, _) => true,
        (Some(_), None) => false,
    };

    let spool_dir = temp_print_dir()?;
    let ready_path = spool_dir.join(format!(
        "cb_ready_{}.jpg",
        &Uuid::new_v4().to_string()[..10]
    ));

    // Fallback to `already_rendered_path` ONLY when neither an ungraded `source_path` nor an active canvas proxy exists
    if resolved_src.is_none() && fallback_proxy.is_none() {
        if let Some(saved) = request
            .already_rendered_path
            .as_ref()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.exists())
        {
            let job_cfg = request.print_job.clone();
            let out_p = ready_path.clone();
            tauri::async_runtime::spawn_blocking(move || {
                prepare_clean_print_ready_file(&saved, &job_cfg, &out_p)
            })
            .await
            .map_err(|e| format!("Print spool task error: {e}"))??;
            if let Ok(mut lp) = state.last_print_file.lock() {
                *lp = Some(ready_path.clone());
            }
            return Ok(ready_path);
        }
    }

    let prebuilt_active_lut = if matches_active_target {
        Some(build_base_lut_for_active(33, &request.grade, app, state)?.0)
    } else {
        None
    };
    let custom_lut_fallback = match (&prebuilt_active_lut, &request.grade) {
        (None, GradeSpec::CustomLut { lut_id, .. }) => app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| resolve_custom_lut_cached(lut_id, &dir, state).ok())
            .map(|(_, l)| l),
        _ => None,
    };
    let ai_ref = state.ai_refinement.lock().ok().and_then(|g| g.clone());
    let active_ref_stats = state
        .active_reference
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

    let grade_clone = request.grade.clone();
    let fine_tune = request.fine_tune.clone();
    let ov_opt = request.overlay.clone();
    let crop_opt = request.crop.clone();
    let fit_mode = request.print_job.fit_mode;
    let paper_size: PaperSizePreset = request.print_job.paper_size;
    let orientation: PrintOrientation = request.print_job.orientation;
    let rotation_deg = request.rotation_deg.unwrap_or(0) % 360;
    let shot_idx = request.shot_index.unwrap_or(1).max(1);
    let out_ready = ready_path.clone();
    let delivery_for_print = Arc::clone(&state.delivery);

    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let (mut img, has_exif_rot) = if let Some(sp_str) = resolved_src.as_ref() {
            let sp = Path::new(sp_str);
            let exif_rot = crate::tether::orientation::file_has_non_zero_exif_orientation(sp);
            (
                crate::color_engine::raw_decoder::decode_any_image_f32(sp)?,
                exif_rot,
            )
        } else {
            (
                fallback_proxy
                    .ok_or_else(|| "Load an image first before printing.".to_string())?,
                false,
            )
        };

        if !has_exif_rot && rotation_deg != 0 {
            img = img.rotate_cw(rotation_deg);
        }

        if let Some(crop_cfg) = crop_opt.as_ref().filter(|c| !c.is_identity()) {
            img = apply_crop_and_straighten_f32(&img, crop_cfg);
        }

        let base_lut = match prebuilt_active_lut {
            Some(lut) => lut,
            None => match &grade_clone {
                GradeSpec::Adaptive {
                    style,
                    skin_protection,
                } => {
                    let diag = analyze_image(&img);
                    generate_adaptive_base_lut(
                        33,
                        *style,
                        *skin_protection,
                        &diag,
                        ai_ref.as_ref(),
                    )
                }
                GradeSpec::Reference {
                    color_match,
                    tone_match,
                    skin_protection,
                } => {
                    if let Some(r_stats) = active_ref_stats.as_ref() {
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
                        Lut3D::identity(33)
                    }
                }
                GradeSpec::CustomLut {
                    skin_protection, ..
                } => {
                    if let Some(c_lut) = custom_lut_fallback.as_ref() {
                        resample_lut_with_skin_protection(c_lut, 33, *skin_protection)
                    } else {
                        Lut3D::identity(33)
                    }
                }
            },
        };

        // 1:1 WebGL2 shader execution order:
        // (1) 33^3 Base LUT trilinear sample + per-pixel `apply_fine_tune_rgb`
        // (2) Post-LUT Skin-Masked Bilateral Surface Smoothing + spatial Luminance Unsharp Mask
        // (3) Aspect-preserving center-crop ("cover") for Fill / Borderless before Frame/Logo/QR
        // (4) Post-LUT PNG Frame -> Logo -> Crisp Integer QR -> Opaque White 24bpp sRGB + sRGB ICC Profile
        base_lut.apply_with_fine_tune_in_place_f32(&mut img, &fine_tune);
        apply_skin_smoothing_f32(&mut img, fine_tune.skin_smoothing, fine_tune.intensity);
        apply_luminance_unsharp_mask_f32(&mut img, fine_tune.sharpness, fine_tune.intensity);

        if fit_mode == PrintFitMode::FillBorderless {
            let (cx, cy, cw, ch) =
                compute_cover_crop_rect(img.width, img.height, paper_size, orientation);
            img = img.crop_rect(cx, cy, cw, ch);
        }

        let resolved_label = resolved_src
            .as_deref()
            .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
            .unwrap_or(&label_name)
            .to_string();

        let existing_qr = resolved_src
            .as_deref()
            .and_then(|k| delivery_for_print.lookup_existing_qr_override(k));
        let fresh_prepared = if existing_qr.is_none() {
            Some(delivery_for_print.prepare_for_shot())
        } else {
            None
        };
        let effective_qr_ov = existing_qr.as_deref().or_else(|| {
            fresh_prepared
                .as_ref()
                .and_then(|p| p.qr_url_override.as_deref())
        });

        let logo_for_wall = ov_opt.as_ref().and_then(|c| c.logo_path.clone());
        let mut out_qr_resolved = None;
        let rgb8 = if let Some(ov_cfg) = ov_opt.filter(|c| {
            c.has_any_active_layer() || (c.enable_qr && effective_qr_ov.is_some())
        }) {
            let cache = PreparedOverlayCache::prepare(ov_cfg)?;
            let (rgba, qr_u) = composite_overlays_with_qr_override(
                &img,
                &cache,
                &resolved_label,
                shot_idx,
                effective_qr_ov,
            )?;
            out_qr_resolved = qr_u;
            flatten_rgba8_to_opaque_white_rgb8(&rgba)
        } else {
            img.to_rgb8_image()
        };

        save_rgb8_jpeg_with_srgb_icc(&rgb8, &out_ready, 98)?;

        if let Some(prep) = fresh_prepared.as_ref() {
            let src_key = resolved_src.as_deref().unwrap_or(&resolved_label);
            delivery_for_print.finalize_saved_shot(
                prep,
                src_key,
                &out_ready,
                &resolved_label,
                shot_idx,
                out_qr_resolved.as_deref(),
                logo_for_wall.as_deref(),
            );
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Print render task join error: {e}"))??;

    if let Ok(mut lp) = state.last_print_file.lock() {
        *lp = Some(ready_path.clone());
    }
    if let Ok(sd) = temp_print_dir() {
        let _ = std::fs::copy(&ready_path, sd.join(LAST_PRINT_READY_FILENAME));
    }
    Ok(ready_path)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPreviewPayload {
    pub file_path: String,
    pub preview_data_url: String,
    pub width: u32,
    pub height: u32,
    pub paper_size: PaperSizePreset,
    pub paper_width_inches: f32,
    pub paper_height_inches: f32,
    pub effective_dpi: u32,
    pub orientation: String,
    pub fit_mode: PrintFitMode,
    pub borderless_requested: bool,
    pub icc_profile: String,
}

fn build_print_preview_payload_from_ready_file(
    ready_path: &Path,
    job: &PrintJobConfig,
) -> Result<PrintPreviewPayload, String> {
    let dyn_img = image::open(ready_path).map_err(|e| {
        format!(
            "Failed reading rendered print preview file '{}': {e}",
            ready_path.display()
        )
    })?;
    let w = dyn_img.width();
    let h = dyn_img.height();

    let preview_f32 = RgbF32Image::from_dynamic_image(&dyn_img).downsample_max_edge(1400);
    let (_, preview_data_url) = encode_rgb8_jpeg_data_url(&preview_f32.to_rgb8_image(), 92)?;

    let is_landscape = resolve_print_is_landscape(w, h, job.orientation);
    let (short_in, long_in) = job.paper_size.dimensions_inches_f32();
    let (paper_width_inches, paper_height_inches) = if is_landscape {
        (long_in, short_in)
    } else {
        (short_in, long_in)
    };

    let dpi_x = (w as f32) / paper_width_inches.max(0.1);
    let dpi_y = (h as f32) / paper_height_inches.max(0.1);
    let effective_dpi = if job.fit_mode == PrintFitMode::FillBorderless {
        dpi_x.min(dpi_y)
    } else {
        dpi_x.max(dpi_y)
    }
    .round()
    .max(1.0) as u32;

    Ok(PrintPreviewPayload {
        file_path: ready_path.to_string_lossy().to_string(),
        preview_data_url,
        width: w,
        height: h,
        paper_size: job.paper_size,
        paper_width_inches,
        paper_height_inches,
        effective_dpi,
        orientation: if is_landscape {
            "landscape".to_string()
        } else {
            "portrait".to_string()
        },
        fit_mode: job.fit_mode,
        borderless_requested: job.fit_mode == PrintFitMode::FillBorderless,
        icc_profile: "sRGB IEC61966-2.1".to_string(),
    })
}

fn persist_printer_selection_settings(job: &PrintJobConfig, app: &AppHandle, state: &AppState) {
    if let Ok(mut s_guard) = state.settings.lock() {
        let trimmed_printer = job.printer_name.trim().to_string();
        if !trimmed_printer.is_empty() {
            s_guard.last_printer_name = trimmed_printer;
        }
        if let Ok(paper_json) = serde_json::to_value(job.paper_size) {
            if let Some(ps_str) = paper_json.as_str() {
                s_guard.last_paper_size = ps_str.to_string();
            }
        }
        if let Ok(app_dir) = app.path().app_data_dir() {
            let _ = s_guard.save_to_dir(&app_dir);
        }
    }
}

fn resolve_print_job_label(request: &PrintImageRequest, state: &AppState) -> String {
    if let Some(src) = request
        .source_path
        .as_deref()
        .and_then(|p| Path::new(p.trim()).file_name().and_then(|n| n.to_str()))
        .filter(|s| !s.is_empty())
    {
        return src.to_string();
    }
    if let Some(saved) = request
        .already_rendered_path
        .as_deref()
        .and_then(|p| Path::new(p.trim()).file_name().and_then(|n| n.to_str()))
        .filter(|s| !s.is_empty())
    {
        return saved.to_string();
    }
    state
        .active_image
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|t| t.source_label.clone()))
        .unwrap_or_else(|| "Photo Print".to_string())
}

#[tauri::command]
pub async fn print_image(
    request: PrintImageRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintExecutionReport, String> {
    persist_printer_selection_settings(&request.print_job, &app, &state);
    let label = resolve_print_job_label(&request, &state);
    let ready_path = build_verified_print_ready_file(&request, &app, &state).await?;
    let queued = state
        .print_queue
        .enqueue_ready_file(&ready_path, &label, &request.print_job)?;
    let borderless_req = request.print_job.fit_mode == PrintFitMode::FillBorderless;
    Ok(PrintExecutionReport {
        printer_name: queued.target_printer,
        borderless_requested: borderless_req,
        borderless_applied: borderless_req,
        effective_media_size: None,
        effective_media_type: None,
        warning: None,
    })
}

#[tauri::command]
pub async fn enqueue_print_job(
    request: PrintImageRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintQueueJob, String> {
    persist_printer_selection_settings(&request.print_job, &app, &state);
    let label = resolve_print_job_label(&request, &state);
    let ready_path = build_verified_print_ready_file(&request, &app, &state).await?;
    state
        .print_queue
        .enqueue_ready_file(&ready_path, &label, &request.print_job)
}

/// Renders the exact print-ready 24-bit sRGB file (without launching any external photo viewer)
/// and returns structured metadata for the in-app `PrintPreviewModal`.
#[tauri::command]
pub async fn generate_print_preview(
    request: PrintImageRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintPreviewPayload, String> {
    let ready_path = build_verified_print_ready_file(&request, &app, &state).await?;
    let job_cfg = request.print_job.clone();
    tauri::async_runtime::spawn_blocking(move || {
        build_print_preview_payload_from_ready_file(&ready_path, &job_cfg)
    })
    .await
    .map_err(|e| format!("Print preview join error: {e}"))?
}

/// Loads the most recently generated print-ready file (`cb_last_print_ready.jpg`) into the in-app `PrintPreviewModal`.
#[tauri::command]
pub async fn get_last_print_preview(
    print_job: PrintJobConfig,
    state: State<'_, AppState>,
) -> Result<PrintPreviewPayload, String> {
    let recorded = state
        .last_print_file
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|p| p.exists());

    let resolved = match recorded {
        Some(p) => p,
        None => {
            let candidate = temp_print_dir()?.join(LAST_PRINT_READY_FILENAME);
            if candidate.exists() {
                candidate
            } else {
                return Err(
                    "No print file has been generated yet in this session. Click 'Preview Print File' first."
                        .to_string(),
                );
            }
        }
    };

    tauri::async_runtime::spawn_blocking(move || {
        build_print_preview_payload_from_ready_file(&resolved, &print_job)
    })
    .await
    .map_err(|e| format!("Last print preview join error: {e}"))?
}

/// Dispatches an already-previewed print file directly onto the production print queue without re-rendering.
#[tauri::command]
pub async fn print_existing_preview_file(
    file_path: String,
    print_job: PrintJobConfig,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintExecutionReport, String> {
    persist_printer_selection_settings(&print_job, &app, &state);
    let ready_path = PathBuf::from(file_path.trim());
    let label = state
        .active_image
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|t| t.source_label.clone()))
        .unwrap_or_else(|| "Preview Print".to_string());
    let queued = state
        .print_queue
        .enqueue_ready_file(&ready_path, &label, &print_job)?;
    let borderless_req = print_job.fit_mode == PrintFitMode::FillBorderless;
    Ok(PrintExecutionReport {
        printer_name: queued.target_printer,
        borderless_requested: borderless_req,
        borderless_applied: borderless_req,
        effective_media_size: None,
        effective_media_type: None,
        warning: None,
    })
}

#[tauri::command]
pub async fn enqueue_existing_print_file(
    file_path: String,
    label: Option<String>,
    print_job: PrintJobConfig,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrintQueueJob, String> {
    persist_printer_selection_settings(&print_job, &app, &state);
    let src_path = PathBuf::from(file_path.trim());
    let resolved_label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            src_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "Photo Print".to_string());
    state
        .print_queue
        .enqueue_source_image_file(&src_path, &resolved_label, &print_job)
}

/// Launches the selected printer's native Windows Printing Preferences / macOS Printers settings dialog.
#[tauri::command]
pub async fn open_printer_driver_properties(printer_name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        open_printer_driver_properties_dialog(&printer_name)
    })
    .await
    .map_err(|e| format!("Driver properties join error: {e}"))?
}

// --- Direct Camera Detection & Live Feed Snapshot Pipeline ---

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSceneAnalysisPayload {
    pub diagnostics: ImageDiagnostics,
    pub proposals: Vec<AdaptiveProposal>,
    pub preview_lut: PreviewLutPayload,
    pub scene_lighting: String,
    pub exposure_status: String,
}

/// Fast single-roundtrip continuous Live Cam lighting analyzer (`~256px` probe frame)
/// with deadband + EMA temporal LUT/diagnostic smoothing so real-time grading never flickers.
#[tauri::command]
pub async fn analyze_live_frame(
    bytes_base64: String,
    grade: GradeSpec,
    reset_smoothing: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LiveSceneAnalysisPayload, String> {
    let clean_b64 = bytes_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(bytes_base64.as_str())
        .trim()
        .to_string();
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(&clean_b64)
        .map_err(|e| format!("Invalid live frame probe base64: {e}"))?;

    let ai_ref = state.ai_refinement.lock().ok().and_then(|g| g.clone());
    let active_ref = state.active_reference.lock().ok().and_then(|g| g.clone());
    let custom_lut_opt = match &grade {
        GradeSpec::CustomLut { lut_id, .. } => app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| resolve_custom_lut_cached(lut_id, &dir, &state).ok()),
        _ => None,
    };
    let ai_ref_for_proposals = ai_ref.clone();

    let (probe_f32, orig_w, orig_h, raw_diag, target_stats, raw_lut, grade_title, grade_key) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            let dyn_img = image::load_from_memory(&raw_bytes)
                .map_err(|e| format!("Failed decoding live probe frame: {e}"))?;
            let ow = dyn_img.width();
            let oh = dyn_img.height();
            let probe = RgbF32Image::from_dynamic_image(&dyn_img).downsample_max_edge(256);
            let diag = analyze_image(&probe);
            let t_stats = compute_reference_stats(&probe);

            let (lut, title, key) = match &grade {
                GradeSpec::Adaptive {
                    style,
                    skin_protection,
                } => {
                    let l = generate_adaptive_base_lut(
                        17,
                        *style,
                        *skin_protection,
                        &diag,
                        ai_ref.as_ref(),
                    );
                    (
                        l,
                        style.display_name().to_string(),
                        format!("adaptive:{:?}:{:.0}", style, skin_protection),
                    )
                }
                GradeSpec::Reference {
                    color_match,
                    tone_match,
                    skin_protection,
                } => {
                    if let Some(aref) = active_ref.as_ref() {
                        let l = generate_reference_match_base_lut(
                            17,
                            &t_stats,
                            &aref.stats,
                            *color_match,
                            *tone_match,
                            *skin_protection,
                        );
                        (
                            l,
                            format!("Ref - {}", aref.name),
                            format!(
                                "ref:{}:{:.0}:{:.0}:{:.0}",
                                aref.name, color_match, tone_match, skin_protection
                            ),
                        )
                    } else {
                        (
                            Lut3D::identity(17),
                            "Reference Match".to_string(),
                            "ref:none".to_string(),
                        )
                    }
                }
                GradeSpec::CustomLut {
                    lut_id,
                    skin_protection,
                } => {
                    if let Some((name, lut_arc)) = custom_lut_opt.as_ref() {
                        let l = resample_lut_with_skin_protection(lut_arc, 17, *skin_protection);
                        (
                            l,
                            name.clone(),
                            format!("custom:{lut_id}:{:.0}", skin_protection),
                        )
                    } else {
                        (
                            Lut3D::identity(17),
                            "Custom LUT".to_string(),
                            "custom:none".to_string(),
                        )
                    }
                }
            };

            Ok((probe, ow, oh, diag, t_stats, lut, title, key))
        })
        .await
        .map_err(|e| format!("Live frame analysis join error: {e}"))??;

    let (smoothed_diag, smoothed_lut) = {
        let mut sm = state
            .live_smoother
            .lock()
            .map_err(|_| "Live smoother lock poisoned".to_string())?;
        sm.update(
            raw_diag,
            raw_lut,
            &grade_key,
            reset_smoothing.unwrap_or(false),
        )
    };

    let proposals = build_adaptive_proposals(&smoothed_diag, ai_ref_for_proposals.as_ref());
    let scene_lighting = classify_scene_lighting(&smoothed_diag);
    let exposure_status = describe_exposure_status(&smoothed_diag);

    // Keep active_image diagnostics synced while streaming live video (without overwriting an inspected disk file)
    if let Ok(mut guard) = state.active_image.lock() {
        match guard.as_mut() {
            Some(existing) if existing.source_path.is_none() => {
                existing.diagnostics = smoothed_diag.clone();
                existing.target_stats = target_stats;
                existing.proxy_f32 = probe_f32;
                existing.orig_width = orig_w;
                existing.orig_height = orig_h;
            }
            None => {
                *guard = Some(CachedTargetImage {
                    source_label: "Live Camera Scene".to_string(),
                    source_path: None,
                    source_is_raw: false,
                    orig_width: orig_w,
                    orig_height: orig_h,
                    proxy_f32: probe_f32,
                    proxy_jpeg_bytes: Vec::new(),
                    proxy_data_url: String::new(),
                    diagnostics: smoothed_diag.clone(),
                    target_stats,
                });
            }
            _ => {}
        }
    }

    Ok(LiveSceneAnalysisPayload {
        diagnostics: smoothed_diag,
        proposals,
        preview_lut: PreviewLutPayload {
            size: smoothed_lut.size,
            data: smoothed_lut.to_flat_f32(),
            grade_title,
        },
        scene_lighting,
        exposure_status,
    })
}

#[tauri::command]
pub async fn detect_frame_auto_rotation(bytes_base64: String) -> Result<Option<u16>, String> {
    let clean_b64 = bytes_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(bytes_base64.as_str())
        .trim()
        .to_string();
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(&clean_b64)
        .map_err(|e| format!("Invalid frame probe base64: {e}"))?;

    tauri::async_runtime::spawn_blocking(move || {
        crate::tether::orientation::detect_upright_frame_rotation_deg(&raw_bytes)
    })
    .await
    .map_err(|e| format!("Orientation detection join error: {e}"))
}

#[tauri::command]
pub async fn list_usb_cameras() -> Result<Vec<UsbCameraDevice>, String> {
    tauri::async_runtime::spawn_blocking(list_os_usb_cameras)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotCaptureRequest {
    pub bytes_base64: String,
    pub file_name: String,
    pub output_dir: Option<String>,
    pub auto_save: bool,
    pub shot_index: usize,
    pub settings: LiveCaptureDynamicSettings,
    #[serde(default)]
    pub print_override: Option<PrintJobConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotCaptureResult {
    pub shot_index: usize,
    pub source_path: String,
    pub thumb_data_url: String,
    pub image_payload: LoadedImagePayload,
    pub saved_path: Option<String>,
    pub clean_path: Option<String>,
    pub resolved_qr_url: Option<String>,
    pub printed: bool,
    pub print_error: Option<String>,
}

#[tauri::command]
pub async fn process_camera_snapshot(
    request: SnapshotCaptureRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SnapshotCaptureResult, String> {
    let clean_b64 = request
        .bytes_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(request.bytes_base64.as_str());
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64.trim())
        .map_err(|e| format!("Invalid snapshot image data: {e}"))?;

    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("Failed decoding snapshot frame: {e}"))?;
    let orig_w = dyn_img.width();
    let orig_h = dyn_img.height();
    let full_f32 = RgbF32Image::from_dynamic_image(&dyn_img);

    // Persist ungraded full-res snapshot in spool dir so PreviewFirst / Filmstrip Print & Re-Save work cleanly
    let spool_dir = temp_print_dir()?;
    let safe_name: String = request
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
    let clean_label = if safe_name.trim().is_empty() {
        format!("LiveSnap_{:04}.jpg", request.shot_index.max(1))
    } else {
        safe_name
    };
    let raw_snap_path = spool_dir.join(format!(
        "{}_{}",
        &Uuid::new_v4().to_string()[..8],
        clean_label
    ));
    {
        let rgb8 = full_f32.to_rgb8_image();
        let f = std::fs::File::create(&raw_snap_path)
            .map_err(|e| format!("Failed writing snapshot buffer: {e}"))?;
        let writer = std::io::BufWriter::new(f);
        let mut enc = JpegEncoder::new_with_quality(writer, 97);
        enc.encode_image(&rgb8)
            .map_err(|e| format!("Failed encoding snapshot JPEG: {e}"))?;
    }

    let proxy_rgb = full_f32.downsample_max_edge(1600).to_rgb8_image();
    let thumb_rgb = full_f32.downsample_max_edge(220).to_rgb8_image();
    let (_, thumb_data_url) = encode_rgb8_jpeg_data_url(&thumb_rgb, 84)?;

    let source_path_str = raw_snap_path.to_string_lossy().to_string();
    let image_payload = store_loaded_target(
        proxy_rgb,
        orig_w,
        orig_h,
        clean_label.clone(),
        Some(source_path_str.clone()),
        false,
        Vec::new(),
        &state,
    )?;

    let ref_stats = state
        .active_reference
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

    let out_dir_opt = request
        .output_dir
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let explicit_print = request
        .print_override
        .clone()
        .filter(|p| state.print_queue.can_route_job(p));

    if (!request.auto_save || out_dir_opt.is_none()) && explicit_print.is_none() {
        return Ok(SnapshotCaptureResult {
            shot_index: request.shot_index,
            source_path: source_path_str,
            thumb_data_url,
            image_payload,
            saved_path: None,
            clean_path: None,
            resolved_qr_url: None,
            printed: false,
            print_error: None,
        });
    }

    let mut settings = request.settings;
    // `CameraFeedView` already rotates the `<video>` frame onto the snapshot buffer before IPC; prevent double rotation
    settings.manual_rotation_deg = 0;
    let custom_lut = match &settings.grade {
        GradeSpec::CustomLut { lut_id, .. } => app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| resolve_custom_lut_cached(lut_id, &dir, &state).ok())
            .map(|(_, l)| l),
        _ => None,
    };
    let shot_idx = request.shot_index.max(1);
    let should_persist_output = (request.auto_save || explicit_print.is_some()) && out_dir_opt.is_some();
    let target_dir = out_dir_opt
        .map(PathBuf::from)
        .unwrap_or_else(|| spool_dir.clone());
    // Construct pseudo path with clean_label so output stem & QR `{filename}`/`{stem}` use `LiveSnap_0001.jpg`!
    let logical_src_path = spool_dir.join(&clean_label);

    let print_queue = Arc::clone(&state.print_queue);
    let delivery = Arc::clone(&state.delivery);
    let snap_source_key = source_path_str.clone();

    let (saved_path_opt, clean_path, resolved_qr_url, printed, print_error) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            std::fs::create_dir_all(&target_dir).map_err(|e| {
                format!(
                    "Failed creating snapshot output folder '{}': {e}",
                    target_dir.display()
                )
            })?;
            let cache = PreparedOverlayCache::prepare(settings.overlay.clone())?;
            let prepared_delivery = delivery.prepare_for_shot();
            let (rendered_path, clean, qr_url) = grade_composite_and_save_photo_with_qr_override(
                &logical_src_path,
                &target_dir,
                shot_idx,
                &settings,
                ref_stats.as_deref(),
                custom_lut.as_deref(),
                &cache,
                Some(full_f32),
                prepared_delivery.qr_url_override.as_deref(),
            )?;

            delivery.finalize_saved_shot(
                &prepared_delivery,
                &snap_source_key,
                &rendered_path,
                &clean_label,
                shot_idx,
                qr_url.as_deref(),
                settings.overlay.logo_path.as_deref(),
            );

            let effective_print_cfg = explicit_print.as_ref().or_else(|| {
                if settings.auto_print && !settings.suppress_individual_auto_print {
                    settings.print_config.as_ref()
                } else {
                    None
                }
            });

            let mut did_print = false;
            let mut p_err = None;
            if let Some(p_cfg) = effective_print_cfg {
                if print_queue.can_route_job(p_cfg) {
                    match print_queue.enqueue_source_image_file(
                        &rendered_path,
                        &clean_label,
                        p_cfg,
                    ) {
                        Ok(_) => did_print = true,
                        Err(e) => p_err = Some(e),
                    }
                }
            }

            if !should_persist_output {
                return Ok((None, None, qr_url, did_print, p_err));
            }

            Ok((Some(rendered_path), clean, qr_url, did_print, p_err))
        })
        .await
        .map_err(|e| format!("Snapshot task join error: {e}"))??;

    Ok(SnapshotCaptureResult {
        shot_index: shot_idx,
        source_path: source_path_str,
        thumb_data_url,
        image_payload,
        saved_path: saved_path_opt.map(|p| p.to_string_lossy().to_string()),
        clean_path: clean_path.map(|p| p.to_string_lossy().to_string()),
        resolved_qr_url,
        printed,
        print_error,
    })
}

// --- Feature 4: Direct USB PTP Camera Tethering (WPD / gphoto2) IPC Commands ---

#[tauri::command]
pub async fn list_tether_cameras(
    state: State<'_, AppState>,
) -> Result<Vec<TetherCameraInfo>, String> {
    let active_id = state
        .tether_session
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|h| h.camera_id.clone()));

    tauri::async_runtime::spawn_blocking(move || {
        list_available_tether_cameras(active_id.as_deref())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
pub async fn connect_tether_camera(
    request: ConnectTetherRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TetherSessionStatus, String> {
    // Disconnect any previous USB tether session cleanly first
    let prev_handle = state
        .tether_session
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    if let Some(prev) = prev_handle {
        tauri::async_runtime::spawn_blocking(move || prev.shutdown_blocking())
            .await
            .ok();
    }

    let cam_id_save = request.camera_id.clone();
    let cam_model_save = request.camera_model.clone();
    let out_dir_save = request.output_dir.clone();
    let app_for_worker = app.clone();

    let handle = tauri::async_runtime::spawn_blocking(move || {
        connect_and_spawn_tether_session(request, app_for_worker)
    })
    .await
    .map_err(|e| format!("Tether connect join error: {e}"))??;

    if let Ok(mut s_guard) = state.settings.lock() {
        s_guard.last_live_output_dir = out_dir_save;
        s_guard.last_tether_camera_id = cam_id_save;
        s_guard.last_camera_label = cam_model_save;
        if let Ok(app_dir) = app.path().app_data_dir() {
            let _ = s_guard.save_to_dir(&app_dir);
        }
    }

    let status = handle.status();
    if let Ok(mut guard) = state.tether_session.lock() {
        *guard = Some(handle);
    }
    Ok(status)
}

#[tauri::command]
pub async fn disconnect_tether_camera(state: State<'_, AppState>) -> Result<(), String> {
    let prev_handle = state
        .tether_session
        .lock()
        .map_err(|_| "Tether session lock poisoned".to_string())?
        .take();

    if let Some(prev) = prev_handle {
        tauri::async_runtime::spawn_blocking(move || prev.shutdown_blocking())
            .await
            .map_err(|e| format!("Disconnect task join error: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_tether_session_status(
    state: State<'_, AppState>,
) -> Result<TetherSessionStatus, String> {
    let guard = state
        .tether_session
        .lock()
        .map_err(|_| "Tether session lock poisoned".to_string())?;
    Ok(guard.as_ref().map(|h| h.status()).unwrap_or_default())
}

#[tauri::command]
pub async fn start_tether_live_view(
    on_frame: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let tx = {
        let guard = state
            .tether_session
            .lock()
            .map_err(|_| "Tether session lock poisoned".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "No USB camera is currently connected.".to_string())?;
        handle.cmd_tx.clone()
    };

    tx.send(TetherWorkerCommand::StartLiveView(on_frame))
        .map_err(|_| "USB tether worker is no longer running.".to_string())
}

#[tauri::command]
pub async fn stop_tether_live_view(state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(guard) = state.tether_session.lock() {
        if let Some(handle) = guard.as_ref() {
            let _ = handle.cmd_tx.send(TetherWorkerCommand::StopLiveView);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn trigger_tether_shutter(state: State<'_, AppState>) -> Result<(), String> {
    let tx = {
        let guard = state
            .tether_session
            .lock()
            .map_err(|_| "Tether session lock poisoned".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "No USB camera is currently connected.".to_string())?;
        handle.cmd_tx.clone()
    };

    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    tx.send(TetherWorkerCommand::TriggerShutter(reply_tx))
        .map_err(|_| "USB tether session is no longer active.".to_string())?;

    tauri::async_runtime::spawn_blocking(move || {
        reply_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| "Timed out waiting for camera shutter response.".to_string())?
    })
    .await
    .map_err(|e| format!("Shutter task join error: {e}"))?
}

// --- Feature 5: Standalone Event Session Manager Commands ---

#[tauri::command]
pub async fn list_event_sessions(app: AppHandle) -> Result<Vec<EventSession>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    list_sessions_in_dir(&app_dir)
}

fn apply_live_session_runtime_reset(
    state: &AppState,
    next_shot_counter: usize,
    clear_active_image: bool,
) {
    if let Ok(guard) = state.live_watcher.lock() {
        if let Some(handle) = guard.as_ref() {
            handle
                .shot_counter
                .store(next_shot_counter, Ordering::Relaxed);
        }
    }
    if let Ok(guard) = state.tether_session.lock() {
        if let Some(handle) = guard.as_ref() {
            handle
                .shot_counter
                .store(next_shot_counter, Ordering::Relaxed);
        }
    }
    if clear_active_image {
        if let Ok(mut img_guard) = state.active_image.lock() {
            *img_guard = None;
        }
    }
}

#[tauri::command]
pub async fn reset_live_session_runtime(
    next_shot_counter: usize,
    clear_active_image: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    apply_live_session_runtime_reset(&state, next_shot_counter, clear_active_image);
    if next_shot_counter == 0 {
        state.delivery.reset_live_wall_history();
        state.delivery.sync_wifi_context();
        let _ = app.emit(
            "live-wall-config-updated",
            state.delivery.live_wall_snapshot(None),
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn create_event_session(
    request: CreateEventSessionRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EventSession, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let created = create_session_in_dir(&app_dir, request)?;
    if let Ok(mut s_guard) = state.settings.lock() {
        s_guard.last_event_session_id = Some(created.id.clone());
        if !created.output_folder.is_empty() {
            s_guard.last_live_output_dir = created.output_folder.clone();
        }
        if !created.hot_folder.is_empty() {
            s_guard.last_live_watch_dir = created.hot_folder.clone();
        }
        if !created.selected_printer.is_empty() {
            s_guard.last_printer_name = created.selected_printer.clone();
        }
        let _ = s_guard.save_to_dir(&app_dir);
    }
    apply_live_session_runtime_reset(&state, 0, true);
    state.delivery.reset_live_wall_history();
    state.delivery.sync_wifi_context();
    state.delivery.gdrive.spawn_background_pool_replenish();
    let _ = app.emit(
        "live-wall-config-updated",
        state.delivery.live_wall_snapshot(None),
    );
    Ok(created)
}

#[tauri::command]
pub async fn load_event_session(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EventSession, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let session = load_session_in_dir(&app_dir, &id)?;
    if let Ok(mut s_guard) = state.settings.lock() {
        s_guard.last_event_session_id = Some(session.id.clone());
        if !session.output_folder.is_empty() {
            s_guard.last_live_output_dir = session.output_folder.clone();
        }
        if !session.hot_folder.is_empty() {
            s_guard.last_live_watch_dir = session.hot_folder.clone();
        }
        if !session.selected_printer.is_empty() {
            s_guard.last_printer_name = session.selected_printer.clone();
        }
        let _ = s_guard.save_to_dir(&app_dir);
    }
    apply_live_session_runtime_reset(&state, session.shot_counter, true);
    state.delivery.reset_live_wall_history();
    state.delivery.sync_wifi_context();
    state.delivery.gdrive.spawn_background_pool_replenish();
    let _ = app.emit(
        "live-wall-config-updated",
        state.delivery.live_wall_snapshot(None),
    );
    Ok(session)
}

#[tauri::command]
pub async fn update_event_session(
    session: EventSession,
    app: AppHandle,
) -> Result<EventSession, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    update_session_in_dir(&app_dir, session)
}

#[tauri::command]
pub async fn delete_event_session(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    delete_session_in_dir(&app_dir, &id)?;
    if let Ok(mut s_guard) = state.settings.lock() {
        if s_guard.last_event_session_id.as_deref() == Some(id.trim()) {
            s_guard.last_event_session_id = None;
            let _ = s_guard.save_to_dir(&app_dir);
        }
    }
    Ok(())
}

// --- Feature 6: Imported .cube 3D LUTs & Custom Preset Library ("My Presets") ---

#[tauri::command]
pub async fn import_custom_cube_lut(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CustomLutMeta, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let src_path = PathBuf::from(path.trim());
    let (meta, lut_33) = tauri::async_runtime::spawn_blocking(move || {
        import_custom_lut_in_dir(&app_dir, &src_path)
    })
    .await
    .map_err(|e| format!("LUT import task join error: {e}"))??;

    if let Ok(mut guard) = state.custom_luts.lock() {
        guard.insert(meta.id.clone(), (meta.name.clone(), Arc::new(lut_33)));
    }
    Ok(meta)
}

#[tauri::command]
pub async fn list_custom_cube_luts(app: AppHandle) -> Result<Vec<CustomLutMeta>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    list_custom_luts_in_dir(&app_dir)
}

#[tauri::command]
pub async fn delete_custom_cube_lut(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    delete_custom_lut_in_dir(&app_dir, &id)?;
    if let Ok(mut guard) = state.custom_luts.lock() {
        guard.remove(id.trim());
    }
    Ok(())
}

#[tauri::command]
pub async fn list_custom_presets(app: AppHandle) -> Result<Vec<CustomPreset>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    list_custom_presets_in_dir(&app_dir)
}

#[tauri::command]
pub async fn save_custom_preset(
    name: String,
    grade: EventGradePreset,
    fine_tune: FineTuneParams,
    app: AppHandle,
) -> Result<CustomPreset, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    save_custom_preset_in_dir(&app_dir, &name, grade, fine_tune)
}

#[tauri::command]
pub async fn delete_custom_preset(id: String, app: AppHandle) -> Result<(), String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    delete_custom_preset_in_dir(&app_dir, &id)
}

// --- Feature 7: Production Print Queue, Multi-Printer Pool, Calibration & Paper Trays ---

#[tauri::command]
pub async fn get_print_queue_snapshot(
    state: State<'_, AppState>,
) -> Result<PrintQueueSnapshot, String> {
    Ok(state.print_queue.snapshot())
}

#[tauri::command]
pub async fn retry_print_job(
    job_id: String,
    state: State<'_, AppState>,
) -> Result<PrintQueueJob, String> {
    state.print_queue.retry_job(job_id.trim())
}

#[tauri::command]
pub async fn reprint_completed_job(
    job_id: String,
    state: State<'_, AppState>,
) -> Result<PrintQueueJob, String> {
    state.print_queue.reprint_job(job_id.trim())
}

#[tauri::command]
pub async fn cancel_pending_print_jobs(
    job_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let clean = job_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    Ok(state.print_queue.cancel_pending(clean))
}

#[tauri::command]
pub async fn clear_completed_print_jobs(state: State<'_, AppState>) -> Result<usize, String> {
    Ok(state.print_queue.clear_completed())
}

#[tauri::command]
pub async fn update_printer_pool_config(
    config: PrinterPoolConfig,
    state: State<'_, AppState>,
) -> Result<PrintQueueSnapshot, String> {
    state.print_queue.update_pool_config(config)
}

#[tauri::command]
pub async fn list_printer_calibrations(
    app: AppHandle,
) -> Result<Vec<PrinterCalibrationProfile>, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    Ok(load_calibrations_from_dir(&app_dir))
}

#[tauri::command]
pub async fn save_printer_calibration(
    profile: PrinterCalibrationProfile,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrinterCalibrationProfile, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let saved = upsert_calibration_in_dir(&app_dir, profile)?;
    state.print_queue.notify_calibration_or_tray_changed();
    Ok(saved)
}

#[tauri::command]
pub async fn set_printer_tray_capacity(
    printer_name: String,
    capacity: u32,
    refill_now: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrinterCalibrationProfile, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let updated =
        set_tray_capacity_in_dir(&app_dir, &printer_name, capacity, refill_now.unwrap_or(false))?;
    state.print_queue.notify_calibration_or_tray_changed();
    Ok(updated)
}

#[tauri::command]
pub async fn refill_printer_tray(
    printer_name: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PrinterCalibrationProfile, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let updated = refill_tray_in_dir(&app_dir, &printer_name)?;
    state.print_queue.notify_calibration_or_tray_changed();
    Ok(updated)
}

// --- Feature 8: Multi-Shot 300 DPI Photo Booth Layouts ---

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposePhotoBoothRequest {
    pub pose_paths: Vec<String>,
    pub options: PhotoBoothSheetOptions,
    pub output_dir: Option<String>,
    pub shot_index: usize,
    pub settings: LiveCaptureDynamicSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposePhotoBoothResult {
    pub shot_index: usize,
    pub file_name: String,
    pub source_path: String,
    pub thumb_data_url: String,
    pub image_payload: LoadedImagePayload,
    pub saved_path: Option<String>,
    pub resolved_qr_url: Option<String>,
    pub queued_print_job: Option<PrintQueueJob>,
    pub print_error: Option<String>,
}

#[tauri::command]
pub async fn compose_photobooth_sheet(
    request: ComposePhotoBoothRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ComposePhotoBoothResult, String> {
    if request.pose_paths.is_empty() {
        return Err("Capture at least one pose before assembling a Photo Booth sheet.".to_string());
    }

    let ref_stats = state
        .active_reference
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

    let custom_lut = match &request.settings.grade {
        GradeSpec::CustomLut { lut_id, .. } => app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| resolve_custom_lut_cached(lut_id, &dir, &state).ok())
            .map(|(_, l)| l),
        _ => None,
    };

    let spool_dir = temp_print_dir()?;
    let print_queue = Arc::clone(&state.print_queue);
    let delivery = Arc::clone(&state.delivery);
    let shot_idx = request.shot_index.max(1);
    let out_dir_opt = request
        .output_dir
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let layout_tag = match request.options.layout {
        PhotoBoothLayoutKind::SingleShot => "Single",
        PhotoBoothLayoutKind::TwoUp => "2Up",
        PhotoBoothLayoutKind::FourUpGrid => "4Up",
        PhotoBoothLayoutKind::DoubleStrip3 => "Strip3Pose",
        PhotoBoothLayoutKind::DoubleStrip => "Strip4Pose",
    };
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let ext = match request.settings.export_format {
        LiveExportFormat::Jpeg => "jpg",
        LiveExportFormat::Png => "png",
    };
    let stem = format!("Booth_{layout_tag}_{ts}");

    let (
        ungraded_spool_path,
        ungraded_sheet_rgb,
        final_file_name,
        saved_path_opt,
        resolved_qr_url,
        queued_print_job,
        print_error,
    ) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let mut raw_poses = Vec::with_capacity(request.pose_paths.len());
        let mut graded_poses = Vec::with_capacity(request.pose_paths.len());

        for p_str in &request.pose_paths {
            let p = Path::new(p_str.trim());
            let has_exif_rot = crate::tether::orientation::file_has_non_zero_exif_orientation(p);
            let mut decoded = crate::color_engine::raw_decoder::decode_any_image_f32(p)?;
            if !has_exif_rot && request.settings.manual_rotation_deg % 360 != 0 {
                decoded = decoded.rotate_cw(request.settings.manual_rotation_deg);
            }
            let graded = grade_single_photo_f32(
                decoded.clone(),
                &request.settings,
                ref_stats.as_deref(),
                custom_lut.as_deref(),
            );
            raw_poses.push(decoded);
            graded_poses.push(graded);
        }

        // Assemble ungraded 1200x1800 sheet for Before/After live canvas parity (avoiding double-grading on screen)
        let (ungraded_rgba, _) =
            assemble_photobooth_sheet_300dpi(&raw_poses, &request.options, None, &stem, shot_idx)?;
        let ungraded_rgb = flatten_rgba8_to_opaque_white_rgb8(&ungraded_rgba);
        let ungraded_spool = spool_dir.join(format!(
            "booth_raw_{}.jpg",
            &Uuid::new_v4().to_string()[..10]
        ));
        save_rgb8_jpeg_with_srgb_icc(&ungraded_rgb, &ungraded_spool, 96)?;

        let target_dir = out_dir_opt
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| spool_dir.clone());
        std::fs::create_dir_all(&target_dir).map_err(|e| {
            format!(
                "Failed creating Photo Booth output folder '{}': {e}",
                target_dir.display()
            )
        })?;
        let dest_path = resolve_unique_output_path(&target_dir, &stem, ext);
        let out_file_name = dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Booth.jpg")
            .to_string();

        // Assemble per-pose graded 1200x1800 sheet + composite PNG Booth Frame, Logo & Crisp QR
        let prepared_delivery = delivery.prepare_for_shot();
        let (final_rgba, qr_url) = assemble_photobooth_sheet_300dpi_with_qr_override(
            &graded_poses,
            &request.options,
            Some(&request.settings.overlay),
            &out_file_name,
            shot_idx,
            prepared_delivery.qr_url_override.as_deref(),
        )?;
        save_rgba8_to_disk(
            &final_rgba,
            &dest_path,
            request.settings.export_format,
            request.settings.jpeg_quality,
        )?;

        let booth_src_key = ungraded_spool.to_string_lossy().to_string();
        delivery.finalize_saved_shot(
            &prepared_delivery,
            &booth_src_key,
            &dest_path,
            &out_file_name,
            shot_idx,
            qr_url.as_deref(),
            request.settings.overlay.logo_path.as_deref(),
        );

        let mut queued_job = None;
        let mut p_err = None;
        if request.settings.auto_print {
            let mut booth_print_cfg = request
                .settings
                .print_config
                .clone()
                .unwrap_or(PrintJobConfig {
                    printer_name: String::new(),
                    paper_size: PaperSizePreset::Size4x6,
                    fit_mode: PrintFitMode::FillBorderless,
                    orientation: PrintOrientation::Portrait,
                    copies: 1,
                    media_type: crate::print_manager::PrintMediaType::AutoPhoto,
                });
            // Photo booth composites are exact 300-DPI 4x6 sheets
            booth_print_cfg.paper_size = PaperSizePreset::Size4x6;
            booth_print_cfg.fit_mode = PrintFitMode::FillBorderless;

            if print_queue.can_route_job(&booth_print_cfg) {
                match print_queue.enqueue_source_image_file(
                    &dest_path,
                    &out_file_name,
                    &booth_print_cfg,
                ) {
                    Ok(j) => queued_job = Some(j),
                    Err(e) => p_err = Some(e),
                }
            }
        }

        let persisted = if out_dir_opt.is_some() {
            Some(dest_path)
        } else {
            None
        };

        Ok((
            ungraded_spool,
            ungraded_rgb,
            out_file_name,
            persisted,
            qr_url,
            queued_job,
            p_err,
        ))
    })
    .await
    .map_err(|e| format!("Photo Booth assembly task error: {e}"))??;

    let orig_w = ungraded_sheet_rgb.width();
    let orig_h = ungraded_sheet_rgb.height();
    let thumb_rgb = DynamicImage::ImageRgb8(ungraded_sheet_rgb.clone())
        .thumbnail(220, 220)
        .to_rgb8();
    let (_, thumb_data_url) = encode_rgb8_jpeg_data_url(&thumb_rgb, 84)?;

    let source_path_str = ungraded_spool_path.to_string_lossy().to_string();
    let image_payload = store_loaded_target(
        ungraded_sheet_rgb,
        orig_w,
        orig_h,
        final_file_name.clone(),
        Some(source_path_str.clone()),
        false,
        Vec::new(),
        &state,
    )?;

    Ok(ComposePhotoBoothResult {
        shot_index: shot_idx,
        file_name: final_file_name,
        source_path: source_path_str,
        thumb_data_url,
        image_payload,
        saved_path: saved_path_opt.map(|p| p.to_string_lossy().to_string()),
        resolved_qr_url,
        queued_print_job,
        print_error,
    })
}

// --- Feature 9: Instant Guest Delivery (Google Drive v3, Offline Wi-Fi Server & Guest Live Wall) ---

#[tauri::command]
pub async fn get_guest_delivery_status(
    state: State<'_, AppState>,
) -> Result<GuestDeliveryStatusPayload, String> {
    state.delivery.sync_wifi_context();
    Ok(state.delivery.status_payload())
}

#[tauri::command]
pub async fn update_guest_delivery_config(
    config: GuestDeliveryConfig,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<GuestDeliveryStatusPayload, String> {
    let status = state.delivery.update_config(config)?;
    let _ = app.emit(
        "live-wall-config-updated",
        state.delivery.live_wall_snapshot(None),
    );
    Ok(status)
}

#[tauri::command]
pub async fn start_gdrive_oauth(
    client_id: String,
    client_secret: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<GDriveStatusSnapshot, String> {
    use tauri_plugin_opener::OpenerExt;
    let gdrive = Arc::clone(&state.delivery.gdrive);
    let app_for_open = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        gdrive.connect_oauth_blocking(&client_id, &client_secret, move |auth_url| {
            app_for_open
                .opener()
                .open_url(auth_url, None::<&str>)
                .map_err(|e| format!("Failed launching system browser for Google OAuth: {e}"))
        })
    })
    .await
    .map_err(|e| format!("OAuth task join error: {e}"))?
}

#[tauri::command]
pub async fn cancel_gdrive_oauth(state: State<'_, AppState>) -> Result<(), String> {
    state.delivery.gdrive.cancel_oauth();
    Ok(())
}

#[tauri::command]
pub async fn disconnect_gdrive(state: State<'_, AppState>) -> Result<GDriveStatusSnapshot, String> {
    state.delivery.gdrive.disconnect()
}

#[tauri::command]
pub async fn ensure_event_gdrive_folder(
    session_id: String,
    event_name: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EventSession, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let gdrive = Arc::clone(&state.delivery.gdrive);
    let clean_name = event_name.trim().to_string();

    let folder_meta = tauri::async_runtime::spawn_blocking(move || {
        gdrive.ensure_public_event_folder_blocking(&clean_name)
    })
    .await
    .map_err(|e| format!("Folder creation task join error: {e}"))??;

    let updated = set_session_drive_folder_in_dir(
        &app_dir,
        &session_id,
        Some(folder_meta.folder_id),
        Some(folder_meta.folder_name),
        Some(folder_meta.folder_url),
    )?
    .ok_or_else(|| format!("Event session '{}' not found.", session_id.trim()))?;

    state.delivery.gdrive.spawn_background_pool_replenish();
    Ok(updated)
}

#[tauri::command]
pub async fn select_event_gdrive_folder(
    session_id: String,
    folder_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EventSession, String> {
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let clean_fid = folder_id.trim();
    if clean_fid.is_empty() {
        return set_session_drive_folder_in_dir(&app_dir, &session_id, None, None, None)?
            .ok_or_else(|| "Event session not found.".to_string());
    }

    // Enforce `drive.file` compatibility: only allow folders previously created by ChromaBridge
    let snap = state.delivery.gdrive.snapshot();
    let app_folder = snap
        .app_folders
        .into_iter()
        .find(|f| f.folder_id == clean_fid)
        .ok_or_else(|| {
            "Selected folder was not created by ChromaBridge (incompatible with drive.file scope)."
                .to_string()
        })?;

    set_session_drive_folder_in_dir(
        &app_dir,
        &session_id,
        Some(app_folder.folder_id),
        Some(app_folder.folder_name),
        Some(app_folder.folder_url),
    )?
    .ok_or_else(|| "Event session not found.".to_string())
}

#[tauri::command]
pub async fn replenish_gdrive_id_pool(state: State<'_, AppState>) -> Result<usize, String> {
    let gdrive = Arc::clone(&state.delivery.gdrive);
    tauri::async_runtime::spawn_blocking(move || gdrive.replenish_id_pool_blocking(100))
        .await
        .map_err(|e| format!("ID pool replenish join error: {e}"))?
}

#[tauri::command]
pub async fn retry_gdrive_upload(
    job_or_source_key: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.delivery.gdrive.retry_single_upload(&job_or_source_key)
}

#[tauri::command]
pub async fn retry_all_gdrive_uploads(state: State<'_, AppState>) -> Result<usize, String> {
    state.delivery.gdrive.retry_all_pending()
}

#[tauri::command]
pub async fn open_live_wall_window(app: AppHandle) -> Result<bool, String> {
    if let Some(existing) = app.get_webview_window("live-wall") {
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(true);
    }

    let make_builder = |isolated_data_dir: Option<PathBuf>| {
        let mut builder = tauri::WebviewWindowBuilder::new(
            &app,
            "live-wall",
            tauri::WebviewUrl::App("index.html?view=live-wall".into()),
        )
        .title("ChromaBridge — Guest Live Wall")
        .inner_size(1280.0, 720.0)
        .min_inner_size(640.0, 360.0)
        .decorations(false)
        .resizable(true);

        // WebView2 on Windows requires all webviews sharing the same UserDataFolder to pass
        // identical `AdditionalBrowserArguments`; mismatching `main` triggers HRESULT(0x8007139F).
        #[cfg(target_os = "windows")]
        {
            let main_args = app
                .config()
                .app
                .windows
                .first()
                .and_then(|w| w.additional_browser_args.as_deref())
                .unwrap_or("--use-fake-ui-for-media-stream --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection");
            if !main_args.is_empty() {
                builder = builder.additional_browser_args(main_args);
            }
        }

        if let Some(dir) = isolated_data_dir {
            builder = builder.data_directory(dir);
        }
        builder
    };

    if let Err(primary_err) = make_builder(None).build() {
        // Fallback to an isolated WebView2 data directory if the shared UserDataFolder state was locked
        let fallback_dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("chromabridge_appdata"))
            .join("live_wall_webview");
        let _ = std::fs::create_dir_all(&fallback_dir);
        make_builder(Some(fallback_dir)).build().map_err(|e| {
            format!(
                "Failed launching Guest Live Wall window: {e} (primary attempt: {primary_err})"
            )
        })?;
    }

    Ok(true)
}

#[tauri::command]
pub async fn close_live_wall_window(app: AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("live-wall") {
        existing
            .close()
            .map_err(|e| format!("Failed closing Guest Live Wall window: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn is_live_wall_window_open(app: AppHandle) -> Result<bool, String> {
    Ok(app.get_webview_window("live-wall").is_some())
}

#[tauri::command]
pub async fn get_live_wall_snapshot(
    logo_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<LiveWallSnapshot, String> {
    Ok(state.delivery.live_wall_snapshot(logo_path.as_deref()))
}

use crate::batch_processor::{
    execute_batch_job, scan_folder, BatchJobRequest, BatchScanRequest, BatchScanResult,
    BatchStrategy, BatchSummary,
};
use crate::camera_devices::{list_os_usb_cameras, UsbCameraDevice};
use crate::camera_watcher::{
    detect_dcim_folders as scan_dcim_folders, grade_composite_and_save_photo,
    spawn_live_camera_watcher, LiveCaptureDynamicSettings, LiveCaptureStartRequest,
    LiveCaptureStatus, LiveExportFormat,
};
use crate::color_engine::adaptive::{
    build_adaptive_proposals, generate_adaptive_base_lut, query_gemini_vision, AdaptiveProposal,
    AdaptiveStyle, AiVisionRefinement,
};
use crate::color_engine::analyzer::{analyze_image, ImageDiagnostics, PaletteSwatch};
use crate::color_engine::lut::Lut3D;
use crate::color_engine::raw_decoder::{extract_fast_preview_rgb8, is_raw_path};
use crate::color_engine::reference_match::{
    compute_reference_stats, generate_reference_match_base_lut, ReferenceStats,
};
use crate::color_engine::sharpen::apply_luminance_unsharp_mask_f32;
use crate::color_engine::{FineTuneParams, RgbF32Image};
use crate::overlay_engine::{
    composite_overlays_post_lut, delete_event_overlay_preset, encode_rgba_png_data_url,
    inspect_overlay_png_preview, interpolate_qr_url, list_event_overlay_presets,
    load_event_overlay_preset, render_crisp_qr_card, save_event_overlay_preset,
    OverlayAssetPreview, OverlayConfig, OverlayPresetMeta, PreparedOverlayCache, QrPreviewPayload,
};
use crate::photoshop_bridge::{
    apply_grade_to_photoshop, detect_photoshop, export_active_canvas_proxy, ApplyResult,
    ExportedProxyInfo, FallbackNativeParams, PhotoshopStatus,
};
use crate::print_manager::{list_system_printers, print_image_file, PrintJobConfig, PrinterInfo};
use crate::state::{
    luts_output_dir, saved_looks_dir, temp_print_dir, AppSettings, AppState, CachedReference,
    CachedTargetImage, SavedLookMeta, SavedLookRecord,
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
    pub source_is_ps: bool,
    pub source_is_raw: bool,
    pub orig_width: u32,
    pub orig_height: u32,
    pub proxy_width: u32,
    pub proxy_height: u32,
    pub proxy_data_url: String,
    pub diagnostics: ImageDiagnostics,
    pub proposals: Vec<AdaptiveProposal>,
    pub ps_doc_info: Option<ExportedProxyInfo>,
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
pub struct ApplyPhotoshopRequest {
    pub grade: GradeSpec,
    pub fine_tune: FineTuneParams,
    pub custom_label: Option<String>,
    pub include_native_layers: Option<bool>,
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
    source_is_ps: bool,
    source_is_raw: bool,
    ps_doc_info: Option<ExportedProxyInfo>,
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

    let proposals = build_adaptive_proposals(&diagnostics, None);

    let cached = CachedTargetImage {
        source_label: source_label.clone(),
        source_path: source_path.clone(),
        source_is_ps,
        source_is_raw,
        orig_width: orig_w,
        orig_height: orig_h,
        proxy_f32,
        proxy_jpeg_bytes: jpeg_bytes,
        proxy_data_url: data_url.clone(),
        diagnostics: diagnostics.clone(),
        target_stats,
        ps_doc_info: ps_doc_info.clone(),
    };

    if let Ok(mut guard) = state.active_image.lock() {
        *guard = Some(cached);
    }

    Ok(LoadedImagePayload {
        source_label,
        source_path,
        source_is_ps,
        source_is_raw,
        orig_width: orig_w,
        orig_height: orig_h,
        proxy_width: proxy_w,
        proxy_height: proxy_h,
        proxy_data_url: data_url,
        diagnostics,
        proposals,
        ps_doc_info,
        warnings,
    })
}

fn build_base_lut_for_active(
    size: usize,
    grade: &GradeSpec,
    state: &AppState,
) -> Result<(Lut3D, String), String> {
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
    }
}

fn compute_fallback_native_params(lut: &Lut3D, ft: &FineTuneParams) -> FallbackNativeParams {
    // Sample shadow (0.25), midtone (0.5), and highlight (0.75) neutral grays through baked LUT
    // to derive accurate fallback Curves & Color Balance values if Photoshop Color Lookup is unavailable
    let sh = lut.sample_trilinear([0.25, 0.25, 0.25]);
    let mid = lut.sample_trilinear([0.50, 0.50, 0.50]);
    let hi = lut.sample_trilinear([0.75, 0.75, 0.75]);

    let sh_luma = (0.2126 * sh[0] + 0.7152 * sh[1] + 0.0722 * sh[2]).clamp(0.0, 1.0);
    let hi_luma = (0.2126 * hi[0] + 0.7152 * hi[1] + 0.0722 * hi[2]).clamp(0.0, 1.0);

    let to_cb = |rgb: [f32; 3], luma: f32| -> [i32; 3] {
        [
            ((rgb[0] - luma) * 160.0).round().clamp(-100.0, 100.0) as i32,
            ((rgb[1] - luma) * 160.0).round().clamp(-100.0, 100.0) as i32,
            ((rgb[2] - luma) * 160.0).round().clamp(-100.0, 100.0) as i32,
        ]
    };

    let mid_luma = (0.2126 * mid[0] + 0.7152 * mid[1] + 0.0722 * mid[2]).clamp(0.0, 1.0);

    FallbackNativeParams {
        shadow_rgb: to_cb(sh, sh_luma),
        mid_rgb: to_cb(mid, mid_luma),
        high_rgb: to_cb(hi, hi_luma),
        curve_shadow_out: (sh_luma * 255.0).round().clamp(8.0, 120.0) as i32,
        curve_high_out: (hi_luma * 255.0).round().clamp(135.0, 248.0) as i32,
        vibrance: ft.vibrance.round().clamp(-100.0, 100.0) as i32,
    }
}

#[tauri::command]
pub async fn check_photoshop_status() -> Result<PhotoshopStatus, String> {
    tauri::async_runtime::spawn_blocking(detect_photoshop)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn grab_active_canvas(state: State<'_, AppState>) -> Result<LoadedImagePayload, String> {
    let exported = tauri::async_runtime::spawn_blocking(|| export_active_canvas_proxy(1600))
        .await
        .map_err(|e| format!("Task join error: {e}"))??;

    let proxy_path = PathBuf::from(&exported.proxy_path);
    let (rgb, _, _) = extract_fast_preview_rgb8(&proxy_path, 1600)?;
    let _ = std::fs::remove_file(&proxy_path);

    let mut warnings = Vec::new();
    if !exported.color_mode.contains("RGB") {
        warnings.push(format!(
            "Active document is in {} mode. Convert to RGB Color for exact 3D LUT matching.",
            exported.color_mode.replace("DocumentMode.", "")
        ));
    }
    if exported.bit_depth.contains("THIRTYTWO") {
        warnings.push(
            "Active document is 32-bit HDR; 8-bit or 16-bit RGB is recommended for standard sRGB 3D LUTs."
                .to_string(),
        );
    } else if exported.bit_depth.contains("SIXTEEN") {
        warnings.push("16-bit RGB detected — 33×33×33 LUT will apply smoothly without banding.".to_string());
    }
    if !exported.is_saved {
        warnings.push("Document has unsaved changes (non-destructive ChromaBridge layer group is still safe to apply).".to_string());
    }

    store_loaded_target(
        rgb,
        exported.width,
        exported.height,
        exported.doc_name.clone(),
        None,
        true,
        false,
        Some(exported),
        warnings,
        &state,
    )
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
            // For single-image grading / spot-check of RAW files, develop into f32 and downsample to 1024px proxy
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
        false,
        is_raw,
        None,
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
        false,
        None,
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
    state: State<'_, AppState>,
) -> Result<PreviewLutPayload, String> {
    let (lut, title) = build_base_lut_for_active(17, &grade, &state)?;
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
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (base_lut, title) = build_base_lut_for_active(33, &grade, &state)?;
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
pub async fn apply_to_photoshop(
    request: ApplyPhotoshopRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyResult, String> {
    let (base_lut, auto_title) = build_base_lut_for_active(33, &request.grade, &state)?;
    let label = request
        .custom_label
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or(auto_title);

    // Bake fine-tuning at full strength (bake_intensity = false) because Photoshop group opacity carries Intensity!
    let baked_for_ps = base_lut.bake_with_fine_tune(&request.fine_tune, false);
    let fallback_params = compute_fallback_native_params(&baked_for_ps, &request.fine_tune);

    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?;
    let luts_dir = luts_output_dir(&app_dir)?;

    let safe_slug: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(40)
        .collect();
    let cube_path = luts_dir.join(format!("CB_{}_{}.cube", safe_slug, &Uuid::new_v4().to_string()[..8]));
    let cube_text = baked_for_ps.to_cube_string(&format!("ChromaBridge - {label}"));
    std::fs::write(&cube_path, cube_text)
        .map_err(|e| format!("Failed saving temporary .cube LUT: {e}"))?;

    let include_native = request.include_native_layers.unwrap_or_else(|| {
        state
            .settings
            .lock()
            .map(|s| s.include_native_ps_layers)
            .unwrap_or(false)
    });
    let intensity_pct = (request.fine_tune.intensity * 100.0).clamp(0.0, 100.0);
    let sharpness_pct = request.fine_tune.sharpness.clamp(0.0, 100.0);

    tauri::async_runtime::spawn_blocking(move || {
        apply_grade_to_photoshop(
            &cube_path,
            &label,
            intensity_pct,
            sharpness_pct,
            include_native,
            &fallback_params,
        )
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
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
            .ok_or_else(|| "Load or grab an image first before running AI Vision analysis.".to_string())?;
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
    // Resolve reference stats if ReferenceMatch strategy is chosen
    let ref_stats: Option<Arc<ReferenceStats>> = match &job.strategy {
        BatchStrategy::AdaptivePerImage { .. } => None,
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
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (base_lut, _) = build_base_lut_for_active(33, &grade, &state)?;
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

        full_lut.apply_in_place_f32(&mut img);
        apply_luminance_unsharp_mask_f32(&mut img, fine_tune.sharpness, fine_tune.intensity);
        let ext = out
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("jpg")
            .to_ascii_lowercase();

        if let Some(ov_cfg) = overlay.filter(|c| c.has_any_active_layer()) {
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
            let (rgba, _) = composite_overlays_post_lut(&img, &cache, &label_name, 1)?;
            match ext.as_str() {
                "png" => rgba
                    .save_with_format(&out, image::ImageFormat::Png)
                    .map_err(|e| format!("Failed saving PNG: {e}"))?,
                _ => {
                    let rgb8 = DynamicImage::ImageRgba8(rgba).to_rgb8();
                    let f = std::fs::File::create(&out)
                        .map_err(|e| format!("Failed creating output file: {e}"))?;
                    let writer = std::io::BufWriter::new(f);
                    let mut enc = JpegEncoder::new_with_quality(writer, 95);
                    enc.encode_image(&rgb8)
                        .map_err(|e| format!("Failed encoding JPEG: {e}"))?;
                }
            }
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
                let f = std::fs::File::create(&out)
                    .map_err(|e| format!("Failed creating output file: {e}"))?;
                let writer = std::io::BufWriter::new(f);
                let mut enc = JpegEncoder::new_with_quality(writer, 95);
                enc.encode_image(&rgb8)
                    .map_err(|e| format!("Failed encoding JPEG: {e}"))?;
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
    state: State<'_, AppState>,
) -> Result<SaveLivePhotoResult, String> {
    let ref_stats = state
        .active_reference
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| Arc::clone(&r.stats)));

    tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(request.source_path.trim());
        let out_dir = PathBuf::from(request.output_dir.trim());
        let cache = PreparedOverlayCache::prepare(request.settings.overlay.clone())?;

        let (saved_path, clean_path, resolved_qr_url) = grade_composite_and_save_photo(
            &src,
            &out_dir,
            request.shot_index,
            &request.settings,
            ref_stats.as_deref(),
            &cache,
            None,
        )?;

        let mut printed = false;
        if request.settings.auto_print {
            if let Some(print_cfg) = request.settings.print_config.as_ref() {
                if !print_cfg.printer_name.trim().is_empty() {
                    print_image_file(&saved_path, print_cfg)?;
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
    /// If `already_rendered_path` is provided (e.g. a saved Live Filmstrip output file), prints it directly!
    pub already_rendered_path: Option<String>,
    /// Otherwise renders `source_path` (or active cached proxy) with `grade` + `fine_tune` + `overlay`.
    pub source_path: Option<String>,
    pub grade: GradeSpec,
    pub fine_tune: FineTuneParams,
    pub overlay: Option<OverlayConfig>,
    pub print_job: PrintJobConfig,
}

#[tauri::command]
pub async fn print_image(
    request: PrintImageRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    // Persist chosen printer & paper size in settings
    if let Ok(mut s_guard) = state.settings.lock() {
        s_guard.last_printer_name = request.print_job.printer_name.clone();
        if let Ok(paper_json) = serde_json::to_value(request.print_job.paper_size) {
            if let Some(ps_str) = paper_json.as_str() {
                s_guard.last_paper_size = ps_str.to_string();
            }
        }
        if let Ok(app_dir) = app.path().app_data_dir() {
            let _ = s_guard.save_to_dir(&app_dir);
        }
    }

    // Fast path: already-saved composited photo on disk (e.g. Live Capture filmstrip quick-print)
    if let Some(saved) = request
        .already_rendered_path
        .as_ref()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.exists())
    {
        let job_cfg = request.print_job.clone();
        let printer_label = job_cfg.printer_name.clone();
        tauri::async_runtime::spawn_blocking(move || print_image_file(&saved, &job_cfg))
            .await
            .map_err(|e| format!("Print join error: {e}"))??;
        return Ok(format!("Sent to printer '{printer_label}'"));
    }

    // Render active photo at full resolution + 33^3 LUT + active Frame/Logo/QR to temp print spool
    let (base_lut, _) = build_base_lut_for_active(33, &request.grade, &state)?;
    let full_lut = base_lut.bake_with_fine_tune(&request.fine_tune, true);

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

    let resolved_src = request.source_path.or(active_src_path);
    let job_cfg = request.print_job.clone();
    let printer_label = job_cfg.printer_name.clone();
    let ov_opt = request.overlay;
    let ft_sharpness = request.fine_tune.sharpness;
    let ft_intensity = request.fine_tune.intensity;

    tauri::async_runtime::spawn_blocking(move || {
        let mut img = if let Some(sp) = resolved_src
            .as_ref()
            .map(|s| Path::new(s.trim()))
            .filter(|p| p.exists())
        {
            crate::color_engine::raw_decoder::decode_any_image_f32(sp)?
        } else {
            fallback_proxy
                .ok_or_else(|| "Load or grab an image first before printing.".to_string())?
        };

        full_lut.apply_in_place_f32(&mut img);
        apply_luminance_unsharp_mask_f32(&mut img, ft_sharpness, ft_intensity);

        let spool_dir = temp_print_dir()?;
        let temp_file = spool_dir.join(format!("cb_spool_{}.jpg", Uuid::new_v4()));

        if let Some(ov_cfg) = ov_opt.filter(|c| c.has_any_active_layer()) {
            let cache = PreparedOverlayCache::prepare(ov_cfg)?;
            let (rgba, _) = composite_overlays_post_lut(&img, &cache, &label_name, 1)?;
            let rgb8 = DynamicImage::ImageRgba8(rgba).to_rgb8();
            let f = std::fs::File::create(&temp_file)
                .map_err(|e| format!("Failed creating print spool file: {e}"))?;
            let writer = std::io::BufWriter::new(f);
            let mut enc = JpegEncoder::new_with_quality(writer, 98);
            enc.encode_image(&rgb8)
                .map_err(|e| format!("Failed encoding print spool JPEG: {e}"))?;
        } else {
            let rgb8 = img.to_rgb8_image();
            let f = std::fs::File::create(&temp_file)
                .map_err(|e| format!("Failed creating print spool file: {e}"))?;
            let writer = std::io::BufWriter::new(f);
            let mut enc = JpegEncoder::new_with_quality(writer, 98);
            enc.encode_image(&rgb8)
                .map_err(|e| format!("Failed encoding print spool JPEG: {e}"))?;
        }

        let print_res = print_image_file(&temp_file, &job_cfg);
        let _ = std::fs::remove_file(&temp_file);
        print_res?;
        Ok(format!("Sent to printer '{printer_label}'"))
    })
    .await
    .map_err(|e| format!("Print task join error: {e}"))?
}

// --- Direct Camera Detection & Live Feed Snapshot Pipeline ---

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
        false,
        None,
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
        .filter(|p| !p.printer_name.trim().is_empty());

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
    let shot_idx = request.shot_index.max(1);
    let should_persist_output = (request.auto_save || explicit_print.is_some()) && out_dir_opt.is_some();
    let target_dir = out_dir_opt
        .map(PathBuf::from)
        .unwrap_or_else(|| spool_dir.clone());
    // Construct pseudo path with clean_label so output stem & QR `{filename}`/`{stem}` use `LiveSnap_0001.jpg`!
    let logical_src_path = spool_dir.join(&clean_label);

    let (saved_path_opt, clean_path, resolved_qr_url, printed, print_error) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            std::fs::create_dir_all(&target_dir).map_err(|e| {
                format!(
                    "Failed creating snapshot output folder '{}': {e}",
                    target_dir.display()
                )
            })?;
            let cache = PreparedOverlayCache::prepare(settings.overlay.clone())?;
            let (rendered_path, clean, qr_url) = grade_composite_and_save_photo(
                &logical_src_path,
                &target_dir,
                shot_idx,
                &settings,
                ref_stats.as_deref(),
                &cache,
                Some(full_f32),
            )?;

            let effective_print_cfg = explicit_print.as_ref().or_else(|| {
                if settings.auto_print {
                    settings.print_config.as_ref()
                } else {
                    None
                }
            });

            let mut did_print = false;
            let mut p_err = None;
            if let Some(p_cfg) = effective_print_cfg {
                if !p_cfg.printer_name.trim().is_empty() {
                    match print_image_file(&rendered_path, p_cfg) {
                        Ok(()) => did_print = true,
                        Err(e) => p_err = Some(e),
                    }
                }
            }

            if !should_persist_output {
                let _ = std::fs::remove_file(&rendered_path);
                if let Some(cp) = clean.as_ref() {
                    let _ = std::fs::remove_file(cp);
                }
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

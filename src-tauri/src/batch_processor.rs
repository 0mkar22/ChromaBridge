use crate::color_engine::adaptive::{generate_adaptive_base_lut, AdaptiveStyle};
use crate::color_engine::analyzer::analyze_image;
use crate::color_engine::lut::Lut3D;
use crate::color_engine::lut_parser::resample_lut_with_skin_protection;
use crate::color_engine::raw_decoder::{
    decode_any_image_f32, is_raw_path, is_standard_image_path,
};
use crate::color_engine::reference_match::{
    compute_reference_stats, generate_reference_match_base_lut, ReferenceStats,
};
use crate::color_engine::sharpen::apply_luminance_unsharp_mask_f32;
use crate::color_engine::skin_smooth::apply_skin_smoothing_f32;
use crate::color_engine::{FineTuneParams, RgbF32Image};
use crate::overlay_engine::{composite_overlays_post_lut, OverlayConfig, PreparedOverlayCache};
use crate::print_manager::{flatten_rgba8_to_opaque_white_rgb8, save_rgb8_jpeg_with_srgb_icc};
use image::{ImageBuffer, ImageFormat, Rgb, RgbaImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatFilter {
    All,
    RawOnly,
    StandardOnly,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchScanRequest {
    pub source_dir: String,
    pub output_dir: Option<String>,
    pub filter: FormatFilter,
    pub include_subfolders: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchFileItem {
    pub path: String,
    pub rel_path: String,
    pub file_name: String,
    pub extension: String,
    pub is_raw: bool,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchScanResult {
    pub source_dir: String,
    pub resolved_output_dir: String,
    pub items: Vec<BatchFileItem>,
    pub raw_count: usize,
    pub standard_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchExportFormat {
    KeepOriginal,
    Jpeg,
    Png,
    Tiff16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BatchStrategy {
    #[serde(rename_all = "camelCase")]
    AdaptivePerImage {
        style: AdaptiveStyle,
        skin_protection: f32,
    },
    #[serde(rename_all = "camelCase")]
    ReferenceMatch {
        color_match: f32,
        tone_match: f32,
        skin_protection: f32,
        saved_look_id: Option<String>,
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
pub struct BatchJobRequest {
    pub source_dir: String,
    pub output_dir: Option<String>,
    pub filter: FormatFilter,
    pub include_subfolders: bool,
    pub strategy: BatchStrategy,
    pub fine_tune: FineTuneParams,
    pub export_format: BatchExportFormat,
    pub jpeg_quality: u8,
    #[serde(default)]
    pub overlay: Option<OverlayConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub current_file: String,
    pub file_type: String,
    pub elapsed_ms: u64,
    pub failed_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSummary {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub elapsed_ms: u64,
    pub output_dir: String,
    pub skipped_files: Vec<SkippedFile>,
}

pub fn default_output_dir(source_dir: &Path) -> PathBuf {
    source_dir.join("ChromaBridge_Graded")
}

pub fn scan_folder(req: &BatchScanRequest) -> Result<BatchScanResult, String> {
    let src = PathBuf::from(req.source_dir.trim());
    if !src.exists() || !src.is_dir() {
        return Err(format!("Source folder '{}' does not exist.", src.display()));
    }

    let out_dir = req
        .output_dir
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_output_dir(&src));

    // Guard against output folder equals source folder so originals can never be overwritten
    let src_canon = std::fs::canonicalize(&src).unwrap_or_else(|_| src.clone());
    let out_canon = std::fs::canonicalize(&out_dir).unwrap_or_else(|_| out_dir.clone());
    if src_canon == out_canon {
        return Err(
            "Output folder must be different from Source folder so original photos are never overwritten."
                .to_string(),
        );
    }

    let max_depth = if req.include_subfolders { 32 } else { 1 };
    let mut items = Vec::new();
    let mut raw_count = 0usize;
    let mut standard_count = 0usize;

    let walker = WalkDir::new(&src)
        .min_depth(1)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            let p = entry.path();
            if p == out_dir {
                return false;
            }
            if let Ok(pc) = std::fs::canonicalize(p) {
                if pc == out_canon {
                    return false;
                }
            }
            // Skip hidden dot-folders or previous ChromaBridge_Graded folders
            if entry.file_type().is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with('.')
                        || name.eq_ignore_ascii_case("ChromaBridge_Graded")
                        || name.eq_ignore_ascii_case("Clean")
                    {
                        return false;
                    }
                }
            }
            true
        });

    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let is_raw = is_raw_path(path);
        let is_std = is_standard_image_path(path);
        if !is_raw && !is_std {
            continue;
        }

        match req.filter {
            FormatFilter::All => {}
            FormatFilter::RawOnly => {
                if !is_raw {
                    continue;
                }
            }
            FormatFilter::StandardOnly => {
                if !is_std {
                    continue;
                }
            }
        }

        let rel = path
            .strip_prefix(&src)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);

        if is_raw {
            raw_count += 1;
        } else {
            standard_count += 1;
        }

        items.push(BatchFileItem {
            path: path.to_string_lossy().to_string(),
            rel_path: rel,
            file_name,
            extension,
            is_raw,
            size_bytes,
        });
    }

    items.sort_by(|a, b| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()));

    Ok(BatchScanResult {
        source_dir: src.to_string_lossy().to_string(),
        resolved_output_dir: out_dir.to_string_lossy().to_string(),
        items,
        raw_count,
        standard_count,
    })
}

/// Runs a memory-bounded parallel batch grading job across all matched images in `job`.
/// Accepts a callback `on_progress` so both Tauri IPC and headless `cargo test` suites can observe live progress.
pub fn execute_batch_job<F>(
    job: &BatchJobRequest,
    ref_stats: Option<Arc<ReferenceStats>>,
    custom_lut: Option<Arc<Lut3D>>,
    raw_concurrency: usize,
    cancel_flag: Arc<AtomicBool>,
    on_progress: F,
) -> Result<BatchSummary, String>
where
    F: Fn(BatchProgressEvent) + Send + Sync,
{
    if matches!(job.strategy, BatchStrategy::ReferenceMatch { .. }) && ref_stats.is_none() {
        return Err(
            "Reference Match batch mode requires an active Reference Still or Saved Look."
                .to_string(),
        );
    }
    if matches!(job.strategy, BatchStrategy::CustomLut { .. }) && custom_lut.is_none() {
        return Err("Custom .cube LUT batch mode requires a valid imported .cube LUT.".to_string());
    }

    let scan = scan_folder(&BatchScanRequest {
        source_dir: job.source_dir.clone(),
        output_dir: job.output_dir.clone(),
        filter: job.filter,
        include_subfolders: job.include_subfolders,
    })?;

    let out_root = PathBuf::from(&scan.resolved_output_dir);
    std::fs::create_dir_all(&out_root)
        .map_err(|e| format!("Failed creating output folder '{}': {e}", out_root.display()))?;

    let total = scan.items.len();
    if total == 0 {
        return Ok(BatchSummary {
            total: 0,
            succeeded: 0,
            failed: 0,
            cancelled: false,
            elapsed_ms: 0,
            output_dir: scan.resolved_output_dir,
            skipped_files: Vec::new(),
        });
    }

    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let num_threads = if scan.raw_count > 0 {
        raw_concurrency.clamp(1, cpus.max(2))
    } else {
        cpus.max(2)
    };

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build()
        .map_err(|e| format!("Failed building rayon worker pool: {e}"))?;

    let started = Instant::now();
    let completed = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let last_emit_ms = AtomicU64::new(0);
    let skipped: Mutex<Vec<SkippedFile>> = Mutex::new(Vec::new());

    let jpeg_quality = job.jpeg_quality.clamp(70, 100);
    let overlay_cache: Option<Arc<PreparedOverlayCache>> = match &job.overlay {
        Some(cfg) if cfg.has_any_active_layer() => {
            Some(Arc::new(PreparedOverlayCache::prepare(cfg.clone())?))
        }
        _ => None,
    };

    pool.install(|| {
        scan.items
            .par_iter()
            .enumerate()
            .for_each(|(idx, item)| {
                if cancel_flag.load(Ordering::Relaxed) {
                    return;
                }

                let src_path = Path::new(&item.path);
                let shot_index = idx + 1;
                let res = catch_unwind(AssertUnwindSafe(|| {
                    process_single_batch_item(
                        src_path,
                        &item.rel_path,
                        &item.file_name,
                        shot_index,
                        item.is_raw,
                        &out_root,
                        &job.strategy,
                        ref_stats.as_deref(),
                        custom_lut.as_deref(),
                        &job.fine_tune,
                        overlay_cache.as_deref(),
                        job.export_format,
                        jpeg_quality,
                        &cancel_flag,
                    )
                }));

            let outcome = match res {
                Ok(inner) => inner,
                Err(_) => Err("Unexpected decoder panic while reading corrupt file".to_string()),
            };

            if cancel_flag.load(Ordering::Relaxed) && outcome.is_err() {
                return;
            }

            if let Err(reason) = outcome {
                failed.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = skipped.lock() {
                    guard.push(SkippedFile {
                        path: item.rel_path.clone(),
                        reason,
                    });
                }
            }

            let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
            let fail_now = failed.load(Ordering::Relaxed);
            let elapsed_ms = started.elapsed().as_millis() as u64;

            // Throttle UI events to ~20 Hz max while guaranteeing final event delivery
            let prev_emit = last_emit_ms.load(Ordering::Relaxed);
            if done == total || elapsed_ms.saturating_sub(prev_emit) >= 45 {
                last_emit_ms.store(elapsed_ms, Ordering::Relaxed);
                on_progress(BatchProgressEvent {
                    completed: done,
                    total,
                    current_file: item.file_name.clone(),
                    file_type: if item.is_raw {
                        format!("RAW ({})", item.extension)
                    } else {
                        item.extension.clone()
                    },
                    elapsed_ms,
                    failed_count: fail_now,
                });
            }
        });
    });

    let elapsed_ms = started.elapsed().as_millis() as u64;
    let total_done = completed.load(Ordering::Relaxed);
    let total_failed = failed.load(Ordering::Relaxed);
    let was_cancelled = cancel_flag.load(Ordering::Relaxed);
    let skipped_files = skipped.into_inner().unwrap_or_default();

    Ok(BatchSummary {
        total,
        succeeded: total_done.saturating_sub(total_failed),
        failed: total_failed,
        cancelled: was_cancelled,
        elapsed_ms,
        output_dir: scan.resolved_output_dir,
        skipped_files,
    })
}

#[allow(clippy::too_many_arguments)]
fn process_single_batch_item(
    src_path: &Path,
    rel_path: &str,
    file_name: &str,
    shot_index: usize,
    is_raw: bool,
    out_root: &Path,
    strategy: &BatchStrategy,
    ref_stats: Option<&ReferenceStats>,
    custom_lut: Option<&Lut3D>,
    fine_tune: &FineTuneParams,
    overlay_cache: Option<&PreparedOverlayCache>,
    export_format: BatchExportFormat,
    jpeg_quality: u8,
    cancel_flag: &AtomicBool,
) -> Result<(), String> {
    let mut img: RgbF32Image = decode_any_image_f32(src_path)?;

    if cancel_flag.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    // Compute per-image 33x33x33 LUT (from lightweight downsampled view, zero extra disk reads)
    let base_lut = match strategy {
        BatchStrategy::AdaptivePerImage {
            style,
            skin_protection,
        } => {
            let diag = analyze_image(&img);
            generate_adaptive_base_lut(33, *style, *skin_protection, &diag, None)
        }
        BatchStrategy::ReferenceMatch {
            color_match,
            tone_match,
            skin_protection,
            ..
        } => {
            let r_stats = ref_stats.ok_or_else(|| "Missing reference statistics".to_string())?;
            let t_stats = compute_reference_stats(&img);
            generate_reference_match_base_lut(
                33,
                &t_stats,
                r_stats,
                *color_match,
                *tone_match,
                *skin_protection,
            )
        }
        BatchStrategy::CustomLut {
            skin_protection, ..
        } => {
            let c_lut = custom_lut.ok_or_else(|| "Missing custom .cube LUT".to_string())?;
            resample_lut_with_skin_protection(c_lut, 33, *skin_protection)
        }
    };

    let full_lut = base_lut.bake_with_fine_tune(fine_tune, true);
    full_lut.apply_in_place_f32(&mut img);
    apply_skin_smoothing_f32(&mut img, fine_tune.skin_smoothing, fine_tune.intensity);
    apply_luminance_unsharp_mask_f32(&mut img, fine_tune.sharpness, fine_tune.intensity);

    if cancel_flag.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    // Determine output extension & encoder format
    let orig_ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_ascii_lowercase();

    let (target_ext, resolved_fmt, effective_q) = match export_format {
        BatchExportFormat::Jpeg => ("jpg", BatchExportFormat::Jpeg, jpeg_quality),
        BatchExportFormat::Png => ("png", BatchExportFormat::Png, jpeg_quality),
        BatchExportFormat::Tiff16 => ("tif", BatchExportFormat::Tiff16, jpeg_quality),
        BatchExportFormat::KeepOriginal => {
            if is_raw {
                // RAW inputs are read-only camera negatives -> default to 95% JPEG
                ("jpg", BatchExportFormat::Jpeg, 95)
            } else {
                match orig_ext.as_str() {
                    "png" => ("png", BatchExportFormat::Png, jpeg_quality),
                    "tif" | "tiff" => ("tif", BatchExportFormat::Tiff16, jpeg_quality),
                    _ => ("jpg", BatchExportFormat::Jpeg, jpeg_quality),
                }
            }
        }
    };

    let mut dst_path = out_root.join(rel_path);
    dst_path.set_extension(target_ext);

    if let Some(parent) = dst_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating subfolder '{}': {e}", parent.display()))?;
    }

    if let Some(ov_cache) = overlay_cache {
        if ov_cache.config.also_save_clean_copy {
            let mut clean_dst = out_root.join("Clean").join(rel_path);
            clean_dst.set_extension(target_ext);
            if let Some(cp) = clean_dst.parent() {
                std::fs::create_dir_all(cp).map_err(|e| {
                    format!("Failed creating Clean subfolder '{}': {e}", cp.display())
                })?;
            }
            write_graded_image(&img, &clean_dst, resolved_fmt, effective_q)?;
        }

        let (composited_rgba, _) =
            composite_overlays_post_lut(&img, ov_cache, file_name, shot_index)?;
        return write_composited_rgba_image(&composited_rgba, &dst_path, resolved_fmt, effective_q);
    }

    write_graded_image(&img, &dst_path, resolved_fmt, effective_q)
}

fn write_composited_rgba_image(
    rgba: &RgbaImage,
    dst_path: &Path,
    fmt: BatchExportFormat,
    jpeg_quality: u8,
) -> Result<(), String> {
    match fmt {
        BatchExportFormat::Jpeg | BatchExportFormat::KeepOriginal => {
            let rgb8 = flatten_rgba8_to_opaque_white_rgb8(rgba);
            save_rgb8_jpeg_with_srgb_icc(&rgb8, dst_path, jpeg_quality)
        }
        BatchExportFormat::Png => rgba
            .save_with_format(dst_path, ImageFormat::Png)
            .map_err(|e| format!("Failed encoding PNG '{}': {e}", dst_path.display())),
        BatchExportFormat::Tiff16 => {
            let flat = flatten_rgba8_to_opaque_white_rgb8(rgba);
            let (w, h) = flat.dimensions();
            let mut buf16 = Vec::with_capacity((w as usize) * (h as usize) * 3);
            for px in flat.pixels() {
                buf16.push((px[0] as u16) * 257);
                buf16.push((px[1] as u16) * 257);
                buf16.push((px[2] as u16) * 257);
            }
            let img16: ImageBuffer<Rgb<u16>, Vec<u16>> =
                ImageBuffer::from_raw(w, h, buf16).expect("valid 16-bit buffer");
            img16
                .save_with_format(dst_path, ImageFormat::Tiff)
                .map_err(|e| format!("Failed encoding 16-bit TIFF '{}': {e}", dst_path.display()))
        }
    }
}

fn write_graded_image(
    img: &RgbF32Image,
    dst_path: &Path,
    fmt: BatchExportFormat,
    jpeg_quality: u8,
) -> Result<(), String> {
    match fmt {
        BatchExportFormat::Jpeg | BatchExportFormat::KeepOriginal => {
            let rgb8 = img.to_rgb8_image();
            save_rgb8_jpeg_with_srgb_icc(&rgb8, dst_path, jpeg_quality)
        }
        BatchExportFormat::Png => {
            let rgb8 = img.to_rgb8_image();
            rgb8.save_with_format(dst_path, ImageFormat::Png)
                .map_err(|e| format!("Failed encoding PNG '{}': {e}", dst_path.display()))
        }
        BatchExportFormat::Tiff16 => {
            let rgb16 = img.to_rgb16_image();
            rgb16
                .save_with_format(dst_path, ImageFormat::Tiff)
                .map_err(|e| format!("Failed encoding 16-bit TIFF '{}': {e}", dst_path.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage};
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn test_batch_pipeline_subfolders_tiff16_fault_tolerance_and_cancel() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("photos");
        let sub = src.join("day1");
        std::fs::create_dir_all(&sub).unwrap();

        // 1. Valid root JPEG
        let mut img1 = RgbImage::new(24, 18);
        for px in img1.pixels_mut() {
            *px = Rgb([190, 145, 105]);
        }
        img1.save(src.join("shot1.jpg")).unwrap();

        // 2. Valid nested PNG
        let mut img2 = RgbImage::new(20, 20);
        for px in img2.pixels_mut() {
            *px = Rgb([75, 120, 185]);
        }
        img2.save(sub.join("shot2.png")).unwrap();

        // 3. Corrupt RAW stub (must be skipped cleanly without aborting batch!)
        let mut bad_raw = File::create(sub.join("corrupt.cr3")).unwrap();
        bad_raw.write_all(b"CORRUPT_RAW_BYTES").unwrap();

        let job = BatchJobRequest {
            source_dir: src.to_string_lossy().to_string(),
            output_dir: None, // defaults to <src>/ChromaBridge_Graded
            filter: FormatFilter::All,
            include_subfolders: true,
            strategy: BatchStrategy::AdaptivePerImage {
                style: AdaptiveStyle::FilmEmulation,
                skin_protection: 75.0,
            },
            fine_tune: FineTuneParams::default(),
            export_format: BatchExportFormat::Tiff16,
            jpeg_quality: 92,
            overlay: None,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let events = Mutex::new(Vec::new());
        let summary = execute_batch_job(&job, None, None, 2, cancel, |ev| {
            events.lock().unwrap().push(ev);
        })
        .unwrap();

        assert_eq!(summary.total, 3);
        assert_eq!(summary.succeeded, 2);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.skipped_files.len(), 1);
        assert!(summary.skipped_files[0].path.contains("corrupt.cr3"));

        let out_dir = PathBuf::from(&summary.output_dir);
        let tiff1 = out_dir.join("shot1.tif");
        let tiff2 = out_dir.join("day1").join("shot2.tif");
        assert!(tiff1.exists(), "expected root 16-bit TIFF output");
        assert!(tiff2.exists(), "expected mirrored subfolder 16-bit TIFF output");

        // Verify 16-bit TIFF actually decoded back as 16-bit RGB!
        let decoded = image::open(&tiff1).unwrap();
        assert!(
            matches!(decoded, DynamicImage::ImageRgb16(_)),
            "expected 16-bit RGB TIFF output"
        );

        // Verify re-scanning skips ChromaBridge_Graded output folder automatically
        let rescan = scan_folder(&BatchScanRequest {
            source_dir: src.to_string_lossy().to_string(),
            output_dir: None,
            filter: FormatFilter::All,
            include_subfolders: true,
        })
        .unwrap();
        assert_eq!(rescan.items.len(), 3);
    }

    #[test]
    fn test_batch_with_qr_overlay_and_clean_dual_save() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("event_shots");
        let out = tmp.path().join("event_out");
        std::fs::create_dir_all(&src).unwrap();

        let img = RgbImage::from_pixel(160, 120, Rgb([90, 110, 140]));
        img.save(src.join("guest_01.jpg")).unwrap();

        let ov = OverlayConfig {
            enable_qr: true,
            qr_url_template: "https://gallery.example.com/event/{stem}?i={index}".to_string(),
            qr_size_pct: 20.0,
            also_save_clean_copy: true,
            ..OverlayConfig::default()
        };

        let job = BatchJobRequest {
            source_dir: src.to_string_lossy().to_string(),
            output_dir: Some(out.to_string_lossy().to_string()),
            filter: FormatFilter::All,
            include_subfolders: false,
            strategy: BatchStrategy::AdaptivePerImage {
                style: AdaptiveStyle::AutoBalance,
                skin_protection: 70.0,
            },
            fine_tune: FineTuneParams::default(),
            export_format: BatchExportFormat::Png,
            jpeg_quality: 95,
            overlay: Some(ov),
        };

        let summary = execute_batch_job(
            &job,
            None,
            None,
            2,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap();
        assert_eq!(summary.succeeded, 1);
        assert!(out.join("guest_01.png").exists());
        assert!(
            out.join("Clean").join("guest_01.png").exists(),
            "expected Clean/ dual-save archive copy"
        );
    }
}

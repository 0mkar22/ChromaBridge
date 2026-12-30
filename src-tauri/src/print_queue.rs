use crate::print_calibration::{
    consume_tray_sheets_in_dir, get_or_default_profile, load_calibrations_from_dir,
    prepare_calibrated_spool_file, PrinterCalibrationProfile, TrayConsumptionReport,
};
use crate::print_manager::{
    print_ready_spool_file, PaperSizePreset, PrintExecutionReport, PrintFitMode, PrintJobConfig,
    PrintMediaType, PrintOrientation,
};
use crate::session_manager::{increment_session_print_count_in_dir, EventSession};
use base64::Engine as _;
use chrono::Local;
use image::codecs::jpeg::JpegEncoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const PRINTER_POOL_FILENAME: &str = "printer_pool.json";
const MAX_RETAINED_COMPLETED_JOBS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintQueueJobStatus {
    Queued,
    Printing,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrinterPoolConfig {
    pub enabled_printers: Vec<String>,
    pub load_balance_enabled: bool,
}

impl PrinterPoolConfig {
    pub fn sanitized(mut self) -> Self {
        let mut seen = HashSet::new();
        let mut clean = Vec::new();
        for name in self.enabled_printers.drain(..) {
            let trimmed = name.trim().to_string();
            if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
                clean.push(trimmed);
            }
        }
        self.enabled_printers = clean;
        self
    }

    pub fn load_from_dir(app_data_dir: &Path) -> Self {
        let path = app_data_dir.join(PRINTER_POOL_FILENAME);
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(parsed) = serde_json::from_str::<PrinterPoolConfig>(&raw) {
                return parsed.sanitized();
            }
        }
        Self::default()
    }

    pub fn save_to_dir(&self, app_data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("Failed creating app data directory: {e}"))?;
        let path = app_data_dir.join(PRINTER_POOL_FILENAME);
        let raw = serde_json::to_string_pretty(&self.clone().sanitized())
            .map_err(|e| format!("Failed serializing printer_pool.json: {e}"))?;
        std::fs::write(path, raw).map_err(|e| format!("Failed writing printer_pool.json: {e}"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintQueueJob {
    pub id: String,
    pub label: String,
    pub status: PrintQueueJobStatus,
    pub target_printer: String,
    pub copies: u8,
    pub paper_size: PaperSizePreset,
    pub fit_mode: PrintFitMode,
    pub orientation: PrintOrientation,
    pub media_type: PrintMediaType,
    pub thumb_data_url: String,
    pub spool_base_path: String,
    pub borderless_applied: Option<bool>,
    pub error_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintQueueCounts {
    pub queued: usize,
    pub printing: usize,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintQueueSnapshot {
    pub jobs: Vec<PrintQueueJob>,
    pub pool_config: PrinterPoolConfig,
    pub printer_profiles: Vec<PrinterCalibrationProfile>,
    pub counts: PrintQueueCounts,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintJobCompletedEvent {
    pub job_id: String,
    pub label: String,
    pub printer_name: String,
    pub copies: u8,
    pub borderless_applied: bool,
    pub tray_report: TrayConsumptionReport,
    pub updated_session: Option<EventSession>,
}

/// Deterministic multi-printer load-balancing selector:
/// - When `pool.load_balance_enabled` is true and `enabled_printers` is non-empty:
///   selects the enabled printer with the lowest active (`Queued` + `Printing`) job count,
///   breaking ties via the round-robin cursor `rr_cursor`.
/// - Otherwise falls back to `requested_printer` (or first enabled printer if `requested_printer` is empty).
pub fn select_load_balanced_printer(
    pool: &PrinterPoolConfig,
    requested_printer: &str,
    active_load_by_printer: &HashMap<String, usize>,
    rr_cursor: &mut usize,
) -> Result<String, String> {
    let clean_pool = pool.clone().sanitized();
    if clean_pool.load_balance_enabled && !clean_pool.enabled_printers.is_empty() {
        let n = clean_pool.enabled_printers.len();
        let min_load = clean_pool
            .enabled_printers
            .iter()
            .map(|p| {
                active_load_by_printer
                    .get(&p.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0)
            })
            .min()
            .unwrap_or(0);

        let start = *rr_cursor % n;
        for offset in 0..n {
            let idx = (start + offset) % n;
            let candidate = &clean_pool.enabled_printers[idx];
            let load = active_load_by_printer
                .get(&candidate.to_ascii_lowercase())
                .copied()
                .unwrap_or(0);
            if load == min_load {
                *rr_cursor = (idx + 1) % n;
                return Ok(candidate.clone());
            }
        }
    }

    let trimmed_req = requested_printer.trim();
    if !trimmed_req.is_empty() {
        return Ok(trimmed_req.to_string());
    }
    if let Some(first) = clean_pool.enabled_printers.first() {
        return Ok(first.clone());
    }
    Err("Select a printer first (or enable printers in Load Balance).".to_string())
}

#[derive(Default)]
pub struct PrintQueueCore {
    pub jobs: Vec<PrintQueueJob>,
    pub pool_config: PrinterPoolConfig,
    pub busy_printers: HashSet<String>,
    pub rr_cursor: usize,
}

impl PrintQueueCore {
    pub fn active_load_map(&self) -> HashMap<String, usize> {
        let mut map = HashMap::new();
        for job in &self.jobs {
            if matches!(
                job.status,
                PrintQueueJobStatus::Queued | PrintQueueJobStatus::Printing
            ) {
                *map.entry(job.target_printer.to_ascii_lowercase())
                    .or_insert(0) += 1;
            }
        }
        map
    }

    pub fn counts(&self) -> PrintQueueCounts {
        let mut c = PrintQueueCounts::default();
        for j in &self.jobs {
            match j.status {
                PrintQueueJobStatus::Queued => c.queued += 1,
                PrintQueueJobStatus::Printing => c.printing += 1,
                PrintQueueJobStatus::Completed => c.completed += 1,
                PrintQueueJobStatus::Failed => c.failed += 1,
            }
        }
        c
    }

    pub fn enqueue_prepared_job(
        &mut self,
        label: String,
        spool_base_path: String,
        thumb_data_url: String,
        job_cfg: &PrintJobConfig,
    ) -> Result<PrintQueueJob, String> {
        let loads = self.active_load_map();
        let assigned_printer = select_load_balanced_printer(
            &self.pool_config,
            &job_cfg.printer_name,
            &loads,
            &mut self.rr_cursor,
        )?;
        let now_str = Local::now().format("%H:%M:%S").to_string();
        let queued_job = PrintQueueJob {
            id: Uuid::new_v4().to_string(),
            label: if label.trim().is_empty() {
                "Photo Print".to_string()
            } else {
                label.trim().to_string()
            },
            status: PrintQueueJobStatus::Queued,
            target_printer: assigned_printer,
            copies: job_cfg.copies.clamp(1, 10),
            paper_size: job_cfg.paper_size,
            fit_mode: job_cfg.fit_mode,
            orientation: job_cfg.orientation,
            media_type: job_cfg.media_type,
            thumb_data_url,
            spool_base_path,
            borderless_applied: None,
            error_reason: None,
            created_at: now_str.clone(),
            updated_at: now_str,
        };
        // Keep newest jobs first for the drawer UI; FIFO execution scans from back (oldest Queued first).
        self.jobs.insert(0, queued_job.clone());
        self.trim_old_completed();
        Ok(queued_job)
    }

    /// Transitions the oldest `Queued` job for each currently idle physical printer into `Printing`.
    /// Multiple physical printers (e.g., Epson L8050 #1 and Epson L8050 #2) claim jobs simultaneously.
    pub fn claim_next_runnable_jobs(&mut self) -> Vec<PrintQueueJob> {
        let mut claimed = Vec::new();
        let now_str = Local::now().format("%H:%M:%S").to_string();
        // Iterate from oldest (end) to newest (0) for strict FIFO dispatch per printer
        for idx in (0..self.jobs.len()).rev() {
            if self.jobs[idx].status != PrintQueueJobStatus::Queued {
                continue;
            }
            let key = self.jobs[idx].target_printer.to_ascii_lowercase();
            if self.busy_printers.contains(&key) {
                continue;
            }
            self.busy_printers.insert(key);
            self.jobs[idx].status = PrintQueueJobStatus::Printing;
            self.jobs[idx].updated_at = now_str.clone();
            self.jobs[idx].error_reason = None;
            claimed.push(self.jobs[idx].clone());
        }
        claimed
    }

    pub fn mark_job_completed(
        &mut self,
        job_id: &str,
        borderless_applied: bool,
    ) -> Option<PrintQueueJob> {
        let pos = self.jobs.iter().position(|j| j.id == job_id)?;
        let printer_key = self.jobs[pos].target_printer.to_ascii_lowercase();
        self.busy_printers.remove(&printer_key);
        self.jobs[pos].status = PrintQueueJobStatus::Completed;
        self.jobs[pos].borderless_applied = Some(borderless_applied);
        self.jobs[pos].error_reason = None;
        self.jobs[pos].updated_at = Local::now().format("%H:%M:%S").to_string();
        Some(self.jobs[pos].clone())
    }

    pub fn mark_job_failed(&mut self, job_id: &str, reason: String) -> Option<PrintQueueJob> {
        let pos = self.jobs.iter().position(|j| j.id == job_id)?;
        let printer_key = self.jobs[pos].target_printer.to_ascii_lowercase();
        self.busy_printers.remove(&printer_key);
        self.jobs[pos].status = PrintQueueJobStatus::Failed;
        self.jobs[pos].error_reason = Some(reason);
        self.jobs[pos].updated_at = Local::now().format("%H:%M:%S").to_string();
        Some(self.jobs[pos].clone())
    }

    pub fn retry_failed_job(&mut self, job_id: &str) -> Result<PrintQueueJob, String> {
        let pos = self
            .jobs
            .iter()
            .position(|j| j.id == job_id)
            .ok_or_else(|| format!("Print job '{job_id}' not found."))?;
        if self.jobs[pos].status != PrintQueueJobStatus::Failed {
            return Err("Only failed print jobs can be retried.".to_string());
        }
        let current_printer = self.jobs[pos].target_printer.clone();
        let loads = self.active_load_map();
        let reassigned = select_load_balanced_printer(
            &self.pool_config,
            &current_printer,
            &loads,
            &mut self.rr_cursor,
        )?;
        self.jobs[pos].target_printer = reassigned;
        self.jobs[pos].status = PrintQueueJobStatus::Queued;
        self.jobs[pos].error_reason = None;
        self.jobs[pos].updated_at = Local::now().format("%H:%M:%S").to_string();
        Ok(self.jobs[pos].clone())
    }

    pub fn reprint_job(&mut self, job_id: &str) -> Result<PrintQueueJob, String> {
        let source = self
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .ok_or_else(|| format!("Print job '{job_id}' not found."))?;
        if !Path::new(&source.spool_base_path).exists() {
            return Err("Original spool file for this job is no longer on disk.".to_string());
        }
        let cfg = PrintJobConfig {
            printer_name: source.target_printer.clone(),
            paper_size: source.paper_size,
            fit_mode: source.fit_mode,
            orientation: source.orientation,
            copies: source.copies,
            media_type: source.media_type,
        };
        self.enqueue_prepared_job(
            source.label,
            source.spool_base_path,
            source.thumb_data_url,
            &cfg,
        )
    }

    /// Cancels a single `Queued` job when `job_id` is `Some`, or all `Queued` jobs when `None`.
    pub fn cancel_pending(&mut self, job_id: Option<&str>) -> usize {
        let before = self.jobs.len();
        match job_id {
            Some(target_id) => {
                self.jobs
                    .retain(|j| !(j.id == target_id && j.status == PrintQueueJobStatus::Queued));
            }
            None => {
                self.jobs.retain(|j| j.status != PrintQueueJobStatus::Queued);
            }
        }
        before.saturating_sub(self.jobs.len())
    }

    /// Clears `Completed` jobs from the queue drawer and cleans up unreferenced temp spool files.
    pub fn clear_completed(&mut self) -> Vec<String> {
        let mut removed_paths = Vec::new();
        self.jobs.retain(|j| {
            if j.status == PrintQueueJobStatus::Completed {
                removed_paths.push(j.spool_base_path.clone());
                false
            } else {
                true
            }
        });
        let still_referenced: HashSet<String> =
            self.jobs.iter().map(|j| j.spool_base_path.clone()).collect();
        removed_paths
            .into_iter()
            .filter(|p| !still_referenced.contains(p))
            .collect()
    }

    fn trim_old_completed(&mut self) {
        let mut completed_seen = 0usize;
        self.jobs.retain(|j| {
            if j.status == PrintQueueJobStatus::Completed {
                completed_seen += 1;
                completed_seen <= MAX_RETAINED_COMPLETED_JOBS
            } else {
                true
            }
        });
    }
}

pub type SpoolPrintExecutor =
    Arc<dyn Fn(&Path, &PrintJobConfig) -> Result<PrintExecutionReport, String> + Send + Sync>;

pub type QueueObserver = Arc<dyn Fn(&PrintQueueSnapshot) + Send + Sync>;
pub type CompletionObserver = Arc<dyn Fn(&PrintJobCompletedEvent) + Send + Sync>;

pub struct PrintQueueManager {
    core: Mutex<PrintQueueCore>,
    file_io_lock: Mutex<()>,
    app_data_dir: PathBuf,
    spool_queue_dir: PathBuf,
    active_session_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    executor: SpoolPrintExecutor,
    on_snapshot: Mutex<Option<QueueObserver>>,
    on_completed: Mutex<Option<CompletionObserver>>,
}

impl PrintQueueManager {
    pub fn new(
        app_data_dir: PathBuf,
        spool_queue_dir: PathBuf,
        initial_pool: PrinterPoolConfig,
        active_session_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    ) -> Arc<Self> {
        Self::with_executor(
            app_data_dir,
            spool_queue_dir,
            initial_pool,
            active_session_resolver,
            Arc::new(|path, cfg| print_ready_spool_file(path, cfg)),
        )
    }

    pub fn with_executor(
        app_data_dir: PathBuf,
        spool_queue_dir: PathBuf,
        initial_pool: PrinterPoolConfig,
        active_session_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync>,
        executor: SpoolPrintExecutor,
    ) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&spool_queue_dir);
        Arc::new(Self {
            core: Mutex::new(PrintQueueCore {
                jobs: Vec::new(),
                pool_config: initial_pool.sanitized(),
                busy_printers: HashSet::new(),
                rr_cursor: 0,
            }),
            file_io_lock: Mutex::new(()),
            app_data_dir,
            spool_queue_dir,
            active_session_resolver,
            executor,
            on_snapshot: Mutex::new(None),
            on_completed: Mutex::new(None),
        })
    }

    pub fn set_observers(
        &self,
        on_snapshot: QueueObserver,
        on_completed: CompletionObserver,
    ) {
        if let Ok(mut g) = self.on_snapshot.lock() {
            *g = Some(on_snapshot);
        }
        if let Ok(mut g) = self.on_completed.lock() {
            *g = Some(on_completed);
        }
    }

    pub fn snapshot(&self) -> PrintQueueSnapshot {
        let _io = self.file_io_lock.lock().ok();
        let profiles = load_calibrations_from_dir(&self.app_data_dir);
        drop(_io);
        let guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
        PrintQueueSnapshot {
            jobs: guard.jobs.clone(),
            pool_config: guard.pool_config.clone(),
            printer_profiles: profiles,
            counts: guard.counts(),
        }
    }

    pub fn can_route_job(&self, job_cfg: &PrintJobConfig) -> bool {
        if !job_cfg.printer_name.trim().is_empty() {
            return true;
        }
        let guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
        !guard.pool_config.enabled_printers.is_empty()
    }

    /// Prepares an uncropped/saved image file into an isolated 24-bit sRGB spool copy (honoring `FillBorderless` cover-crop)
    /// and enqueues it onto the non-blocking multi-printer queue.
    pub fn enqueue_source_image_file(
        self: &Arc<Self>,
        source_image_path: &Path,
        label: &str,
        job_cfg: &PrintJobConfig,
    ) -> Result<PrintQueueJob, String> {
        if !source_image_path.exists() {
            return Err(format!(
                "Source image for printing does not exist: {}",
                source_image_path.display()
            ));
        }
        std::fs::create_dir_all(&self.spool_queue_dir)
            .map_err(|e| format!("Failed creating queue spool directory: {e}"))?;

        let unique_id = Uuid::new_v4().to_string();
        let job_spool_path = self
            .spool_queue_dir
            .join(format!("job_{}_base.jpg", &unique_id[..12]));
        crate::print_manager::prepare_clean_print_ready_file(
            source_image_path,
            job_cfg,
            &job_spool_path,
        )?;

        let thumb_data_url = build_small_queue_thumbnail(&job_spool_path).unwrap_or_default();
        let job = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.enqueue_prepared_job(
                label.to_string(),
                job_spool_path.to_string_lossy().to_string(),
                thumb_data_url,
                job_cfg,
            )
        };
        let queued = match job {
            Ok(j) => j,
            Err(e) => {
                let _ = std::fs::remove_file(&job_spool_path);
                return Err(e);
            }
        };

        self.emit_snapshot();
        self.pump_workers();
        Ok(queued)
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        if let Ok(g) = self.on_snapshot.lock() {
            if let Some(cb) = g.as_ref() {
                cb(&snap);
            }
        }
    }

    /// Copies a ready-to-print 24-bit sRGB file into an immutable per-job spool file + builds a 160px thumbnail,
    /// enqueues the job, and immediately wakes idle printer worker threads.
    pub fn enqueue_ready_file(
        self: &Arc<Self>,
        ready_source_path: &Path,
        label: &str,
        job_cfg: &PrintJobConfig,
    ) -> Result<PrintQueueJob, String> {
        if !ready_source_path.exists() {
            return Err(format!(
                "Print spool file does not exist: {}",
                ready_source_path.display()
            ));
        }
        std::fs::create_dir_all(&self.spool_queue_dir)
            .map_err(|e| format!("Failed creating queue spool directory: {e}"))?;

        let unique_id = Uuid::new_v4().to_string();
        let job_spool_path = self
            .spool_queue_dir
            .join(format!("job_{}_base.jpg", &unique_id[..12]));
        std::fs::copy(ready_source_path, &job_spool_path)
            .map_err(|e| format!("Failed staging print queue spool copy: {e}"))?;

        let thumb_data_url = build_small_queue_thumbnail(&job_spool_path).unwrap_or_default();

        let job = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.enqueue_prepared_job(
                label.to_string(),
                job_spool_path.to_string_lossy().to_string(),
                thumb_data_url,
                job_cfg,
            )
        };
        let queued = match job {
            Ok(j) => j,
            Err(e) => {
                let _ = std::fs::remove_file(&job_spool_path);
                return Err(e);
            }
        };

        self.emit_snapshot();
        self.pump_workers();
        Ok(queued)
    }

    pub fn update_pool_config(
        self: &Arc<Self>,
        config: PrinterPoolConfig,
    ) -> Result<PrintQueueSnapshot, String> {
        let clean = config.sanitized();
        {
            let _io = self.file_io_lock.lock().unwrap_or_else(|e| e.into_inner());
            clean.save_to_dir(&self.app_data_dir)?;
        }
        {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.pool_config = clean;
        }
        self.emit_snapshot();
        Ok(self.snapshot())
    }

    pub fn retry_job(self: &Arc<Self>, job_id: &str) -> Result<PrintQueueJob, String> {
        let retried = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.retry_failed_job(job_id)?
        };
        self.emit_snapshot();
        self.pump_workers();
        Ok(retried)
    }

    pub fn reprint_job(self: &Arc<Self>, job_id: &str) -> Result<PrintQueueJob, String> {
        let cloned = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.reprint_job(job_id)?
        };
        self.emit_snapshot();
        self.pump_workers();
        Ok(cloned)
    }

    pub fn cancel_pending(self: &Arc<Self>, job_id: Option<&str>) -> usize {
        let removed = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.cancel_pending(job_id)
        };
        self.emit_snapshot();
        removed
    }

    pub fn clear_completed(self: &Arc<Self>) -> usize {
        let unreferenced_files = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.clear_completed()
        };
        let count = unreferenced_files.len();
        for p in unreferenced_files {
            let _ = std::fs::remove_file(p);
        }
        self.emit_snapshot();
        count
    }

    pub fn notify_calibration_or_tray_changed(&self) {
        self.emit_snapshot();
    }

    fn pump_workers(self: &Arc<Self>) {
        let runnable = {
            let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
            guard.claim_next_runnable_jobs()
        };
        if runnable.is_empty() {
            return;
        }
        self.emit_snapshot();

        for job in runnable {
            let mgr = Arc::clone(self);
            std::thread::Builder::new()
                .name(format!("cb-print-{}", &job.id[..8.min(job.id.len())]))
                .spawn(move || {
                    mgr.execute_claimed_job(job);
                })
                .ok();
        }
    }

    fn execute_claimed_job(self: &Arc<Self>, job: PrintQueueJob) {
        let profile = {
            let _io = self.file_io_lock.lock().unwrap_or_else(|e| e.into_inner());
            let profiles = load_calibrations_from_dir(&self.app_data_dir);
            get_or_default_profile(&profiles, &job.target_printer)
        };

        let base_path = PathBuf::from(&job.spool_base_path);
        let calibrated_tmp_path = self
            .spool_queue_dir
            .join(format!("job_{}_exec.jpg", &job.id[..12.min(job.id.len())]));

        let effective_media = profile.media_type_override.unwrap_or(job.media_type);
        let exec_cfg = PrintJobConfig {
            printer_name: job.target_printer.clone(),
            paper_size: job.paper_size,
            fit_mode: job.fit_mode,
            orientation: job.orientation,
            copies: job.copies,
            media_type: effective_media,
        };

        let exec_result = prepare_calibrated_spool_file(&base_path, &profile, &calibrated_tmp_path)
            .and_then(|spool_to_print| (self.executor)(&spool_to_print, &exec_cfg));

        if calibrated_tmp_path != base_path && calibrated_tmp_path.exists() {
            let _ = std::fs::remove_file(&calibrated_tmp_path);
        }

        match exec_result {
            Ok(report) => {
                let (tray_report, updated_session) = {
                    let _io = self.file_io_lock.lock().unwrap_or_else(|e| e.into_inner());
                    let tray = consume_tray_sheets_in_dir(
                        &self.app_data_dir,
                        &job.target_printer,
                        job.copies,
                    )
                    .unwrap_or(TrayConsumptionReport {
                        printer_name: job.target_printer.clone(),
                        copies_consumed: job.copies as u32,
                        tray_capacity: profile.tray_capacity,
                        remaining_sheets: profile.remaining_sheets,
                        low_paper_alert: false,
                    });
                    let sess = (self.active_session_resolver)()
                        .and_then(|sid| {
                            increment_session_print_count_in_dir(
                                &self.app_data_dir,
                                &sid,
                                job.copies as u32,
                            )
                            .ok()
                            .flatten()
                        });
                    (tray, sess)
                };

                {
                    let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
                    guard.mark_job_completed(&job.id, report.borderless_applied);
                }

                let completed_evt = PrintJobCompletedEvent {
                    job_id: job.id.clone(),
                    label: job.label.clone(),
                    printer_name: job.target_printer.clone(),
                    copies: job.copies,
                    borderless_applied: report.borderless_applied,
                    tray_report,
                    updated_session,
                };
                if let Ok(g) = self.on_completed.lock() {
                    if let Some(cb) = g.as_ref() {
                        cb(&completed_evt);
                    }
                }
            }
            Err(err) => {
                let mut guard = self.core.lock().unwrap_or_else(|e| e.into_inner());
                guard.mark_job_failed(&job.id, err);
            }
        }

        self.emit_snapshot();
        self.pump_workers();
    }
}

fn build_small_queue_thumbnail(spool_path: &Path) -> Result<String, String> {
    let dyn_img = image::open(spool_path).map_err(|e| format!("Thumb decode failed: {e}"))?;
    let thumb = dyn_img.thumbnail(160, 160).to_rgb8();
    let mut jpeg_bytes = Vec::with_capacity(12 * 1024);
    let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, 82);
    enc.encode_image(&thumb)
        .map_err(|e| format!("Thumb JPEG encode failed: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
    Ok(format!("data:image/jpeg;base64,{b64}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn round_robin_and_least_busy_printer_selection() {
        let pool = PrinterPoolConfig {
            enabled_printers: vec![
                "EPSON L8050 #1".to_string(),
                "EPSON L8050 #2".to_string(),
            ],
            load_balance_enabled: true,
        };
        let mut cursor = 0usize;
        let idle_loads = HashMap::new();

        // Idle pool alternates strictly round-robin: #1 -> #2 -> #1 -> #2
        assert_eq!(
            select_load_balanced_printer(&pool, "", &idle_loads, &mut cursor).unwrap(),
            "EPSON L8050 #1"
        );
        assert_eq!(
            select_load_balanced_printer(&pool, "", &idle_loads, &mut cursor).unwrap(),
            "EPSON L8050 #2"
        );
        assert_eq!(
            select_load_balanced_printer(&pool, "", &idle_loads, &mut cursor).unwrap(),
            "EPSON L8050 #1"
        );

        // When #2 is idle (0) and #1 has 2 active jobs, least-busy routes to #2 even if cursor points to #1
        cursor = 0;
        let mut skewed = HashMap::new();
        skewed.insert("epson l8050 #1".to_string(), 2);
        skewed.insert("epson l8050 #2".to_string(), 0);
        assert_eq!(
            select_load_balanced_printer(&pool, "", &skewed, &mut cursor).unwrap(),
            "EPSON L8050 #2"
        );
    }

    #[test]
    fn print_queue_state_transitions_cancel_retry_and_clear() {
        let mut core = PrintQueueCore {
            jobs: Vec::new(),
            pool_config: PrinterPoolConfig {
                enabled_printers: vec!["Printer A".to_string(), "Printer B".to_string()],
                load_balance_enabled: true,
            },
            busy_printers: HashSet::new(),
            rr_cursor: 0,
        };

        let cfg = PrintJobConfig {
            printer_name: "Printer A".to_string(),
            paper_size: PaperSizePreset::Size4x6,
            fit_mode: PrintFitMode::FillBorderless,
            orientation: PrintOrientation::Auto,
            copies: 1,
            media_type: PrintMediaType::AutoPhoto,
        };

        let j1 = core
            .enqueue_prepared_job(
                "Shot_001.jpg".into(),
                "spool1.jpg".into(),
                String::new(),
                &cfg,
            )
            .unwrap();
        let j2 = core
            .enqueue_prepared_job(
                "Shot_002.jpg".into(),
                "spool2.jpg".into(),
                String::new(),
                &cfg,
            )
            .unwrap();
        let j3 = core
            .enqueue_prepared_job(
                "Shot_003.jpg".into(),
                "spool3.jpg".into(),
                String::new(),
                &cfg,
            )
            .unwrap();

        assert_eq!(j1.target_printer, "Printer A");
        assert_eq!(j2.target_printer, "Printer B");
        assert_eq!(j3.target_printer, "Printer A");
        assert_eq!(core.counts().queued, 3);

        // Both physical printers claim 1 job concurrently (`j1` on A, `j2` on B); `j3` stays Queued on A
        let claimed = core.claim_next_runnable_jobs();
        assert_eq!(claimed.len(), 2);
        assert_eq!(core.counts().printing, 2);
        assert_eq!(core.counts().queued, 1);

        // Cancel Pending cancels `j3` without touching `Printing` jobs `j1` and `j2`
        assert_eq!(core.cancel_pending(None), 1);
        assert_eq!(core.counts().queued, 0);
        assert_eq!(core.counts().printing, 2);

        // `j1` completes, `j2` fails
        core.mark_job_completed(&j1.id, true).unwrap();
        core.mark_job_failed(&j2.id, "Paper jam".into()).unwrap();
        assert_eq!(core.counts().completed, 1);
        assert_eq!(core.counts().failed, 1);

        // Retry transitions `j2` back to `Queued`
        let retried = core.retry_failed_job(&j2.id).unwrap();
        assert_eq!(retried.status, PrintQueueJobStatus::Queued);
        assert!(retried.error_reason.is_none());

        // Clear Completed removes `j1` while preserving retried `j2`
        let removed = core.clear_completed();
        assert_eq!(removed, vec!["spool1.jpg".to_string()]);
        assert_eq!(core.jobs.len(), 1);
    }

    #[test]
    fn threaded_manager_executes_decrements_tray_and_retries() {
        let dir = tempdir().expect("tempdir");
        let app_dir = dir.path().join("appdata");
        let spool_dir = dir.path().join("spool");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&spool_dir).unwrap();

        let src_img_path = dir.path().join("sample.jpg");
        let mut img = RgbImage::new(32, 24);
        img.put_pixel(0, 0, Rgb([200, 120, 80]));
        crate::print_manager::save_rgb8_jpeg_with_srgb_icc(&img, &src_img_path, 95).unwrap();

        crate::print_calibration::set_tray_capacity_in_dir(&app_dir, "Epson_1", 6, true).unwrap();

        let fail_first = Arc::new(AtomicBool::new(true));
        let fail_clone = Arc::clone(&fail_first);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);

        let mgr = PrintQueueManager::with_executor(
            app_dir.clone(),
            spool_dir,
            PrinterPoolConfig::default(),
            Arc::new(|| None),
            Arc::new(move |_path, cfg| {
                calls_clone.fetch_add(1, Ordering::SeqCst);
                if fail_clone.swap(false, Ordering::SeqCst) {
                    Err("Printer offline".to_string())
                } else {
                    Ok(PrintExecutionReport {
                        printer_name: cfg.printer_name.clone(),
                        borderless_requested: true,
                        borderless_applied: true,
                        effective_media_size: None,
                        effective_media_type: None,
                        warning: None,
                    })
                }
            }),
        );

        let cfg = PrintJobConfig {
            printer_name: "Epson_1".to_string(),
            paper_size: PaperSizePreset::Size4x6,
            fit_mode: PrintFitMode::FillBorderless,
            orientation: PrintOrientation::Auto,
            copies: 2,
            media_type: PrintMediaType::AutoPhoto,
        };

        let job = mgr
            .enqueue_ready_file(&src_img_path, "Booth_01.jpg", &cfg)
            .unwrap();

        for _ in 0..50 {
            if mgr.snapshot().counts.failed == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(mgr.snapshot().counts.failed, 1);

        mgr.retry_job(&job.id).unwrap();
        for _ in 0..50 {
            if mgr.snapshot().counts.completed == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let snap = mgr.snapshot();
        assert_eq!(snap.counts.completed, 1);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(snap.printer_profiles[0].remaining_sheets, 4);
        assert!(snap.printer_profiles[0].is_low_paper());
    }
}

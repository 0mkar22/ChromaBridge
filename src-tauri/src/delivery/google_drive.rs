use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use chrono::Utc;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rand::RngCore;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tiny_http::{Header, Response, Server};
use uuid::Uuid;

const GDRIVE_AUTH_FILENAME: &str = "gdrive_auth.json";
const GDRIVE_ID_POOL_FILENAME: &str = "gdrive_id_pool.json";
const GDRIVE_UPLOAD_QUEUE_FILENAME: &str = "gdrive_upload_queue.json";
const GDRIVE_APP_FOLDERS_FILENAME: &str = "gdrive_app_folders.json";

pub const GDRIVE_SCOPE_DRIVE_FILE: &str = "https://www.googleapis.com/auth/drive.file";
pub const GDRIVE_ROOT_EVENTS_FOLDER_NAME: &str = "ChromaBridge Events";
pub const GDRIVE_ID_POOL_BATCH_SIZE: usize = 100;
pub const GDRIVE_ID_POOL_REPLENISH_THRESHOLD: usize = 25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GDriveQrLinkMode {
    /// `https://drive.google.com/file/d/<fileId>/view`
    #[default]
    FileView,
    /// `https://drive.google.com/uc?export=download&id=<fileId>`
    DirectDownload,
    /// `https://drive.google.com/drive/folders/<driveFolderId>`
    EventFolder,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GDriveAuthRecord {
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_unix: i64,
    pub email: String,
}

impl GDriveAuthRecord {
    pub fn is_connected(&self) -> bool {
        !self.refresh_token.trim().is_empty() || !self.access_token.trim().is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GDriveIdPoolStore {
    pub account_email: String,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GDriveAppFolderMeta {
    pub folder_id: String,
    pub folder_name: String,
    pub folder_url: String,
    pub root_folder_id: String,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GDriveUploadStatus {
    Uploading,
    Uploaded,
    QueuedOffline,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GDriveUploadJob {
    pub id: String,
    pub photo_id: String,
    /// Primary filmstrip lookup key (e.g., raw intake/source path or composite spool path).
    pub source_key: String,
    /// Actual graded JPEG/PNG path on disk to upload.
    pub file_path: String,
    pub file_name: String,
    /// Pre-claimed Drive `fileId` stamped into the photo's QR code (`None` when folder link or offline fallback was used).
    pub target_file_id: Option<String>,
    pub drive_folder_id: String,
    pub status: GDriveUploadStatus,
    pub attempts: u32,
    pub next_retry_unix: i64,
    pub web_url: Option<String>,
    pub error_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GDriveUploadCounts {
    pub uploading: usize,
    pub uploaded: usize,
    pub queued_offline: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GDriveStatusSnapshot {
    pub connected: bool,
    pub email: String,
    pub client_id: String,
    pub has_client_secret: bool,
    pub oauth_in_progress: bool,
    pub cached_id_count: usize,
    #[serde(default)]
    pub last_pool_error: Option<String>,
    pub app_folders: Vec<GDriveAppFolderMeta>,
    pub jobs: Vec<GDriveUploadJob>,
    pub counts: GDriveUploadCounts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimedDriveTarget {
    pub claimed_file_id: Option<String>,
    pub qr_url: String,
    pub needs_replenish: bool,
    pub fell_back_to_folder: bool,
}

// --- Pure Helpers (OAuth PKCE, URL Formatting, Pool Claiming, Multipart Assembly, Backoff) ---

/// Computes RFC 7636 PKCE `S256` challenge: `BASE64URL_NO_PAD(SHA256(code_verifier))`.
pub fn compute_pkce_s256_challenge(code_verifier: &str) -> String {
    let digest = Sha256::digest(code_verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn generate_pkce_pair_and_state() -> (String, String, String) {
    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 18];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);
    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = compute_pkce_s256_challenge(&verifier);
    let state = URL_SAFE_NO_PAD.encode(state_bytes);
    (verifier, challenge, state)
}

pub fn build_google_oauth_authorize_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> String {
    let enc = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent&state={}",
        enc(client_id.trim()),
        enc(redirect_uri),
        enc(GDRIVE_SCOPE_DRIVE_FILE),
        enc(code_challenge),
        enc(state),
    )
}

pub fn format_gdrive_file_url(file_id: &str, mode: GDriveQrLinkMode, folder_id: &str) -> String {
    match mode {
        GDriveQrLinkMode::FileView => {
            format!("https://drive.google.com/file/d/{}/view", file_id.trim())
        }
        GDriveQrLinkMode::DirectDownload => {
            format!(
                "https://drive.google.com/uc?export=download&id={}",
                file_id.trim()
            )
        }
        GDriveQrLinkMode::EventFolder => format_gdrive_folder_url(folder_id),
    }
}

pub fn format_gdrive_folder_url(folder_id: &str) -> String {
    format!(
        "https://drive.google.com/drive/folders/{}",
        folder_id.trim()
    )
}

/// Claims a pre-generated Google Drive `fileId` in `< 1ms` from the persisted pool (scoped to `account_email`),
/// formatting the guest QR URL immediately without waiting for upload.
/// Falls back to the Event Folder gallery link if the pool is empty while offline.
pub fn claim_from_id_pool(
    pool: &mut GDriveIdPoolStore,
    account_email: &str,
    link_mode: GDriveQrLinkMode,
    folder_id: &str,
) -> Result<ClaimedDriveTarget, String> {
    let clean_folder = folder_id.trim();
    if clean_folder.is_empty() {
        return Err("No Google Drive event folder is linked yet.".to_string());
    }

    // Purge stale IDs if account changed
    let clean_email = account_email.trim();
    if !clean_email.is_empty()
        && !pool.account_email.is_empty()
        && !pool.account_email.eq_ignore_ascii_case(clean_email)
    {
        pool.ids.clear();
        pool.account_email = clean_email.to_string();
    } else if pool.account_email.is_empty() && !clean_email.is_empty() {
        pool.account_email = clean_email.to_string();
    }

    if link_mode == GDriveQrLinkMode::EventFolder {
        return Ok(ClaimedDriveTarget {
            claimed_file_id: None,
            qr_url: format_gdrive_folder_url(clean_folder),
            needs_replenish: pool.ids.len() < GDRIVE_ID_POOL_REPLENISH_THRESHOLD,
            fell_back_to_folder: false,
        });
    }

    if let Some(claimed_id) = pool.ids.pop() {
        let qr_url = format_gdrive_file_url(&claimed_id, link_mode, clean_folder);
        Ok(ClaimedDriveTarget {
            claimed_file_id: Some(claimed_id),
            qr_url,
            needs_replenish: pool.ids.len() < GDRIVE_ID_POOL_REPLENISH_THRESHOLD,
            fell_back_to_folder: false,
        })
    } else {
        // Offline empty-pool fallback: point guests to the public event album folder
        Ok(ClaimedDriveTarget {
            claimed_file_id: None,
            qr_url: format_gdrive_folder_url(clean_folder),
            needs_replenish: true,
            fell_back_to_folder: true,
        })
    }
}

/// Builds a spec-compliant Google Drive v3 `multipart/related` request body (`POST /upload/drive/v3/files?uploadType=multipart`).
pub fn build_gdrive_multipart_related_body(
    boundary: &str,
    target_file_id: Option<&str>,
    file_name: &str,
    folder_id: &str,
    mime_type: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut meta = serde_json::Map::new();
    if let Some(fid) = target_file_id.map(str::trim).filter(|s| !s.is_empty()) {
        meta.insert("id".to_string(), serde_json::Value::String(fid.to_string()));
    }
    meta.insert(
        "name".to_string(),
        serde_json::Value::String(file_name.trim().to_string()),
    );
    if !folder_id.trim().is_empty() {
        meta.insert(
            "parents".to_string(),
            serde_json::Value::Array(vec![serde_json::Value::String(
                folder_id.trim().to_string(),
            )]),
        );
    }
    let meta_json = serde_json::Value::Object(meta).to_string();

    let mut body = Vec::with_capacity(meta_json.len() + file_bytes.len() + 256);
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
    body.extend_from_slice(meta_json.as_bytes());
    body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
    body.extend_from_slice(format!("Content-Type: {mime_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Exponential backoff schedule (`2s, 4s, 8s, 16s, 32s, 60s` cap) for offline/transient retries.
pub fn compute_backoff_delay_secs(attempts: u32) -> i64 {
    let exp = attempts.saturating_sub(1).min(5);
    let secs = 2i64.saturating_mul(1i64 << exp);
    secs.min(60)
}

fn parse_query_params(url_path: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let Some((_, query)) = url_path.split_once('?') else {
        return map;
    };
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = percent_encoding::percent_decode_str(&k.replace('+', " "))
            .decode_utf8_lossy()
            .to_string();
        let dv = percent_encoding::percent_decode_str(&v.replace('+', " "))
            .decode_utf8_lossy()
            .to_string();
        map.insert(dk, dv);
    }
    map
}

// --- Disk Persistence Helpers ---

fn read_json_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<T>(&raw).ok())
        .unwrap_or_default()
}

fn write_json_atomic<T: Serialize + ?Sized>(
    dir: &Path,
    filename: &str,
    val: &T,
) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed creating directory '{}': {e}", dir.display()))?;
    let dest = dir.join(filename);
    let tmp = dir.join(format!("{filename}.tmp"));
    let raw = serde_json::to_string_pretty(val)
        .map_err(|e| format!("Failed serializing {filename}: {e}"))?;
    std::fs::write(&tmp, &raw)
        .map_err(|e| format!("Failed writing temp {filename}: {e}"))?;
    if std::fs::rename(&tmp, &dest).is_err() {
        std::fs::write(&dest, &raw)
            .map_err(|e| format!("Failed writing {filename}: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

// --- Google Drive Manager (Auth, ID Pool, Folder Provisioning & Persistent Upload Worker) ---

struct GDriveInnerState {
    auth: GDriveAuthRecord,
    id_pool: GDriveIdPoolStore,
    app_folders: Vec<GDriveAppFolderMeta>,
    jobs: Vec<GDriveUploadJob>,
    oauth_in_progress: bool,
    replenishing_ids: bool,
    last_pool_error: Option<String>,
}

impl GDriveInnerState {
    fn counts(&self) -> GDriveUploadCounts {
        let mut c = GDriveUploadCounts::default();
        for j in &self.jobs {
            match j.status {
                GDriveUploadStatus::Uploading => c.uploading += 1,
                GDriveUploadStatus::Uploaded => c.uploaded += 1,
                GDriveUploadStatus::QueuedOffline => c.queued_offline += 1,
                GDriveUploadStatus::Failed => c.failed += 1,
            }
        }
        c
    }
}

pub type GDriveStatusObserver = Arc<dyn Fn(&GDriveStatusSnapshot) + Send + Sync>;

pub struct GoogleDriveManager {
    app_data_dir: PathBuf,
    inner: Mutex<GDriveInnerState>,
    wake_cv: Condvar,
    oauth_cancel: Mutex<Arc<AtomicBool>>,
    stop_worker: AtomicBool,
    http: Client,
    fast_http: Client,
    observer: Mutex<Option<GDriveStatusObserver>>,
}

impl GoogleDriveManager {
    pub fn new(app_data_dir: PathBuf) -> Arc<Self> {
        Self::new_internal(app_data_dir, true)
    }

    pub fn new_without_worker_for_test(app_data_dir: PathBuf) -> Arc<Self> {
        Self::new_internal(app_data_dir, false)
    }

    fn new_internal(app_data_dir: PathBuf, spawn_worker: bool) -> Arc<Self> {
        let auth: GDriveAuthRecord = read_json_or_default(&app_data_dir.join(GDRIVE_AUTH_FILENAME));
        let id_pool: GDriveIdPoolStore =
            read_json_or_default(&app_data_dir.join(GDRIVE_ID_POOL_FILENAME));
        let app_folders: Vec<GDriveAppFolderMeta> =
            read_json_or_default(&app_data_dir.join(GDRIVE_APP_FOLDERS_FILENAME));
        let mut jobs: Vec<GDriveUploadJob> =
            read_json_or_default(&app_data_dir.join(GDRIVE_UPLOAD_QUEUE_FILENAME));

        // Any job interrupted mid-upload before app shutdown resumes cleanly on startup
        for j in &mut jobs {
            if j.status == GDriveUploadStatus::Uploading {
                j.status = GDriveUploadStatus::QueuedOffline;
                j.next_retry_unix = 0;
            }
        }

        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| Client::new());

        let fast_http = Client::builder()
            .timeout(Duration::from_secs(7))
            .connect_timeout(Duration::from_secs(4))
            .build()
            .unwrap_or_else(|_| Client::new());

        let mgr = Arc::new(Self {
            app_data_dir,
            inner: Mutex::new(GDriveInnerState {
                auth,
                id_pool,
                app_folders,
                jobs,
                oauth_in_progress: false,
                replenishing_ids: false,
                last_pool_error: None,
            }),
            wake_cv: Condvar::new(),
            oauth_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            stop_worker: AtomicBool::new(false),
            http,
            fast_http,
            observer: Mutex::new(None),
        });

        if spawn_worker {
            let worker_mgr = Arc::clone(&mgr);
            let _ = std::thread::Builder::new()
                .name("cb-gdrive-uploader".to_string())
                .spawn(move || worker_mgr.run_upload_worker_loop());
            // Auto-pre-fetch 100 Google Drive file IDs immediately on app startup when connected
            mgr.spawn_background_pool_replenish();
        }

        mgr
    }

    pub fn set_observer(&self, cb: GDriveStatusObserver) {
        if let Ok(mut g) = self.observer.lock() {
            *g = Some(cb);
        }
    }

    pub fn snapshot(&self) -> GDriveStatusSnapshot {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        GDriveStatusSnapshot {
            connected: g.auth.is_connected(),
            email: g.auth.email.clone(),
            client_id: g.auth.client_id.clone(),
            has_client_secret: !g.auth.client_secret.trim().is_empty(),
            oauth_in_progress: g.oauth_in_progress,
            cached_id_count: g.id_pool.ids.len(),
            last_pool_error: g.last_pool_error.clone(),
            app_folders: g.app_folders.clone(),
            jobs: g.jobs.clone(),
            counts: g.counts(),
        }
    }

    fn emit_status(&self) {
        let snap = self.snapshot();
        if let Ok(obs) = self.observer.lock() {
            if let Some(cb) = obs.as_ref() {
                cb(&snap);
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.auth.is_connected())
            .unwrap_or(false)
    }

    /// Claims a pre-fetched Google Drive `fileId` immediately (< 1ms when warm; performs an
    /// on-demand synchronous `generateIds` fetch before stamping if the pool is empty while online)
    /// and triggers background pool replenishment whenever remaining IDs drop below 25.
    pub fn claim_instant_qr_target(
        self: &Arc<Self>,
        link_mode: GDriveQrLinkMode,
        folder_id: &str,
    ) -> Result<ClaimedDriveTarget, String> {
        if link_mode != GDriveQrLinkMode::EventFolder && !folder_id.trim().is_empty() {
            let needs_on_demand_fetch = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                let acct_mismatch = !g.auth.email.trim().is_empty()
                    && !g.id_pool.account_email.is_empty()
                    && !g.id_pool.account_email.eq_ignore_ascii_case(g.auth.email.trim());
                g.auth.is_connected() && (g.id_pool.ids.is_empty() || acct_mismatch)
            };
            if needs_on_demand_fetch {
                let _ = self.replenish_id_pool_with_client(&self.fast_http, GDRIVE_ID_POOL_BATCH_SIZE);
            }
        }

        let claimed = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let email = g.auth.email.clone();
            let res = claim_from_id_pool(&mut g.id_pool, &email, link_mode, folder_id)?;
            let _ = write_json_atomic(&self.app_data_dir, GDRIVE_ID_POOL_FILENAME, &g.id_pool);
            res
        };
        if claimed.needs_replenish {
            self.spawn_background_pool_replenish();
        }
        self.emit_status();
        Ok(claimed)
    }

    pub fn spawn_background_pool_replenish(self: &Arc<Self>) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let acct_mismatch = !g.auth.email.trim().is_empty()
                && !g.id_pool.account_email.is_empty()
                && !g.id_pool.account_email.eq_ignore_ascii_case(g.auth.email.trim());
            if !g.auth.is_connected()
                || g.replenishing_ids
                || (!acct_mismatch && g.id_pool.ids.len() >= GDRIVE_ID_POOL_REPLENISH_THRESHOLD)
            {
                return;
            }
            g.replenishing_ids = true;
        }
        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("cb-gdrive-id-pool".to_string())
            .spawn(move || {
                let _ = mgr.replenish_id_pool_blocking(GDRIVE_ID_POOL_BATCH_SIZE);
                if let Ok(mut g) = mgr.inner.lock() {
                    g.replenishing_ids = false;
                }
                mgr.emit_status();
            });
    }

    pub fn replenish_id_pool_blocking(&self, count: usize) -> Result<usize, String> {
        self.replenish_id_pool_with_client(&self.http, count)
    }

    fn record_pool_error(&self, err: String) -> String {
        eprintln!("[ChromaBridge][GoogleDrive] generateIds pool error: {err}");
        if let Ok(mut g) = self.inner.lock() {
            g.last_pool_error = Some(err.clone());
        }
        self.emit_status();
        err
    }

    fn replenish_id_pool_with_client(&self, client: &Client, count: usize) -> Result<usize, String> {
        let (token, email) = self
            .ensure_valid_access_token()
            .map_err(|e| self.record_pool_error(e))?;
        let req_count = count.clamp(1, 100);
        let url = format!(
            "https://www.googleapis.com/drive/v3/files/generateIds?count={req_count}&space=drive"
        );
        let resp = client
            .get(&url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| {
                self.record_pool_error(format!(
                    "Failed reaching Google Drive generateIds endpoint: {e}"
                ))
            })?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().unwrap_or_default();
            return Err(
                self.record_pool_error(format!("Google Drive generateIds HTTP {status}: {body}"))
            );
        }

        #[derive(Deserialize)]
        struct GenerateIdsResp {
            #[serde(default)]
            ids: Vec<String>,
        }
        let parsed: GenerateIdsResp = resp
            .json()
            .map_err(|e| self.record_pool_error(format!("Invalid generateIds response JSON: {e}")))?;

        let total = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.id_pool.account_email.is_empty()
                && !g.id_pool.account_email.eq_ignore_ascii_case(&email)
            {
                g.id_pool.ids.clear();
            }
            g.id_pool.account_email = email;
            for id in parsed.ids {
                if !id.trim().is_empty() && !g.id_pool.ids.contains(&id) {
                    g.id_pool.ids.push(id);
                }
            }
            g.last_pool_error = None;
            write_json_atomic(&self.app_data_dir, GDRIVE_ID_POOL_FILENAME, &g.id_pool)?;
            g.id_pool.ids.len()
        };
        self.emit_status();
        Ok(total)
    }

    pub fn cancel_oauth(&self) {
        if let Ok(g) = self.oauth_cancel.lock() {
            g.store(true, Ordering::SeqCst);
        }
    }

    /// Runs Desktop OAuth 2.0 PKCE + ephemeral `127.0.0.1:<port>` loopback listener, exchanges code,
    /// fetches connected user email (`about?fields=user(emailAddress)`), persists `gdrive_auth.json`,
    /// and pre-warms the `gdrive_id_pool.json` 100-ID pool.
    pub fn connect_oauth_blocking<F>(
        self: &Arc<Self>,
        client_id: &str,
        client_secret: &str,
        open_browser: F,
    ) -> Result<GDriveStatusSnapshot, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let clean_cid = client_id.trim().to_string();
        let clean_sec = client_secret.trim().to_string();
        if clean_cid.is_empty() {
            return Err("Enter your Google Cloud Desktop OAuth Client ID first.".to_string());
        }
        let resolved_secret = if clean_sec.is_empty() {
            let existing = self
                .inner
                .lock()
                .map(|g| g.auth.client_secret.clone())
                .unwrap_or_default();
            if existing.trim().is_empty() {
                return Err(
                    "Enter your Google Cloud Desktop OAuth Client Secret (required by Google's Desktop token endpoint)."
                        .to_string(),
                );
            }
            existing
        } else {
            clean_sec
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut cg) = self.oauth_cancel.lock() {
            cg.store(true, Ordering::SeqCst);
            *cg = Arc::clone(&cancel_flag);
        }
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.oauth_in_progress = true;
            g.auth.client_id = clean_cid.clone();
            g.auth.client_secret = resolved_secret.clone();
            let _ = write_json_atomic(&self.app_data_dir, GDRIVE_AUTH_FILENAME, &g.auth);
        }
        self.emit_status();

        let result = (|| -> Result<(), String> {
            let server = Server::http("127.0.0.1:0")
                .map_err(|e| format!("Failed binding local OAuth callback port: {e}"))?;
            let port = server
                .server_addr()
                .to_ip()
                .map(|a| a.port())
                .ok_or_else(|| "Failed reading ephemeral loopback port.".to_string())?;
            let redirect_uri = format!("http://127.0.0.1:{port}/oauth2callback");

            let (verifier, challenge, expected_state) = generate_pkce_pair_and_state();
            let auth_url = build_google_oauth_authorize_url(
                &clean_cid,
                &redirect_uri,
                &challenge,
                &expected_state,
            );
            open_browser(&auth_url)?;

            let deadline = Instant::now() + Duration::from_secs(180);
            let auth_code = loop {
                if cancel_flag.load(Ordering::SeqCst) {
                    return Err("Google Drive sign-in was cancelled.".to_string());
                }
                if Instant::now() >= deadline {
                    return Err(
                        "Timed out waiting for Google sign-in in browser (3 min).".to_string()
                    );
                }

                let Some(req) = server
                    .recv_timeout(Duration::from_millis(250))
                    .map_err(|e| format!("OAuth callback listener error: {e}"))?
                else {
                    continue;
                };

                let url = req.url().to_string();
                if !url.starts_with("/oauth2callback") {
                    let _ = req.respond(Response::from_string("Not Found").with_status_code(404));
                    continue;
                }

                let params = parse_query_params(&url);
                if let Some(err) = params.get("error") {
                    let html = format!(
                        "<html><body style='background:#181818;color:#ffb4b8;font-family:sans-serif;padding:40px;text-align:center'><h2>Google Drive Authorization Declined</h2><p>{err}</p></body></html>"
                    );
                    let hdr = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap();
                    let _ = req.respond(Response::from_string(html).with_header(hdr));
                    return Err(format!("Google OAuth returned error: {err}"));
                }

                let got_state = params.get("state").cloned().unwrap_or_default();
                let got_code = params.get("code").cloned().unwrap_or_default();
                if got_state != expected_state || got_code.is_empty() {
                    let _ = req.respond(
                        Response::from_string("Invalid OAuth state or missing code.")
                            .with_status_code(400),
                    );
                    return Err("OAuth state mismatch or missing authorization code.".to_string());
                }

                let ok_html = "<html><body style='background:#161616;color:#ebebeb;font-family:system-ui,sans-serif;padding:48px;text-align:center'><h2 style='color:#89f0c2'>Google Drive Connected to ChromaBridge</h2><p>You can close this browser tab and return to ChromaBridge.</p></body></html>";
                let hdr =
                    Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                        .unwrap();
                let _ = req.respond(Response::from_string(ok_html).with_header(hdr));
                break got_code;
            };

            let form_body = format!(
                "client_id={}&client_secret={}&code={}&code_verifier={}&grant_type=authorization_code&redirect_uri={}",
                utf8_percent_encode(&clean_cid, NON_ALPHANUMERIC),
                utf8_percent_encode(&resolved_secret, NON_ALPHANUMERIC),
                utf8_percent_encode(&auth_code, NON_ALPHANUMERIC),
                utf8_percent_encode(&verifier, NON_ALPHANUMERIC),
                utf8_percent_encode(&redirect_uri, NON_ALPHANUMERIC),
            );
            let token_resp = self
                .http
                .post("https://oauth2.googleapis.com/token")
                .header(
                    "Content-Type",
                    "application/x-www-form-urlencoded; charset=UTF-8",
                )
                .body(form_body)
                .send()
                .map_err(|e| format!("Failed exchanging Google OAuth code: {e}"))?;

            if !token_resp.status().is_success() {
                let st = token_resp.status();
                let txt = token_resp.text().unwrap_or_default();
                return Err(format!("Google token exchange failed ({st}): {txt}"));
            }

            #[derive(Deserialize)]
            struct TokenPayload {
                access_token: String,
                #[serde(default)]
                refresh_token: Option<String>,
                #[serde(default)]
                expires_in: i64,
            }
            let tok: TokenPayload = token_resp
                .json()
                .map_err(|e| format!("Invalid Google token JSON: {e}"))?;

            let email = self
                .fetch_drive_account_email(&tok.access_token)
                .unwrap_or_else(|_| "Connected Google Account".to_string());
            let expires_at = Utc::now().timestamp() + tok.expires_in.max(300);

            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                let prev_refresh = g.auth.refresh_token.clone();
                let prev_email = g.auth.email.clone();
                g.auth = GDriveAuthRecord {
                    client_id: clean_cid,
                    client_secret: resolved_secret,
                    access_token: tok.access_token,
                    refresh_token: tok.refresh_token.unwrap_or(prev_refresh),
                    expires_at_unix: expires_at,
                    email: email.clone(),
                };
                if !prev_email.is_empty() && !prev_email.eq_ignore_ascii_case(&email) {
                    g.id_pool.ids.clear();
                    g.id_pool.account_email = email;
                    let _ =
                        write_json_atomic(&self.app_data_dir, GDRIVE_ID_POOL_FILENAME, &g.id_pool);
                }
                write_json_atomic(&self.app_data_dir, GDRIVE_AUTH_FILENAME, &g.auth)?;
            }

            if let Err(e) = self.replenish_id_pool_blocking(GDRIVE_ID_POOL_BATCH_SIZE) {
                eprintln!(
                    "[ChromaBridge][GoogleDrive] Initial ID pool pre-fetch after OAuth failed: {e}"
                );
            }
            self.wake_cv.notify_all();
            Ok(())
        })();

        if let Ok(mut g) = self.inner.lock() {
            g.oauth_in_progress = false;
        }
        self.emit_status();
        result?;
        Ok(self.snapshot())
    }

    pub fn disconnect(&self) -> Result<GDriveStatusSnapshot, String> {
        self.cancel_oauth();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.auth.access_token.clear();
            g.auth.refresh_token.clear();
            g.auth.expires_at_unix = 0;
            g.auth.email.clear();
            g.id_pool.ids.clear();
            g.id_pool.account_email.clear();
            g.last_pool_error = None;
            write_json_atomic(&self.app_data_dir, GDRIVE_AUTH_FILENAME, &g.auth)?;
            write_json_atomic(&self.app_data_dir, GDRIVE_ID_POOL_FILENAME, &g.id_pool)?;
        }
        self.emit_status();
        Ok(self.snapshot())
    }

    fn fetch_drive_account_email(&self, access_token: &str) -> Result<String, String> {
        let resp = self
            .http
            .get("https://www.googleapis.com/drive/v3/about?fields=user(emailAddress)")
            .bearer_auth(access_token)
            .send()
            .map_err(|e| format!("Failed querying Google Drive user profile: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Drive about endpoint HTTP {}", resp.status()));
        }
        let val: serde_json::Value = resp
            .json()
            .map_err(|e| format!("Invalid Drive about JSON: {e}"))?;
        val.get("user")
            .and_then(|u| u.get("emailAddress"))
            .and_then(|e| e.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "Missing emailAddress in Drive about response".to_string())
    }

    pub fn ensure_valid_access_token(&self) -> Result<(String, String), String> {
        let (cid, csec, refresh_tok, email) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.auth.is_connected() {
                return Err("Google Drive is not connected.".to_string());
            }
            let now = Utc::now().timestamp();
            if !g.auth.access_token.is_empty() && g.auth.expires_at_unix > now + 60 {
                return Ok((g.auth.access_token.clone(), g.auth.email.clone()));
            }
            if g.auth.refresh_token.trim().is_empty() {
                if !g.auth.access_token.is_empty() {
                    return Ok((g.auth.access_token.clone(), g.auth.email.clone()));
                }
                return Err(
                    "Google Drive refresh token is missing — reconnect Google Drive.".to_string(),
                );
            }
            (
                g.auth.client_id.clone(),
                g.auth.client_secret.clone(),
                g.auth.refresh_token.clone(),
                g.auth.email.clone(),
            )
        };

        let form_body = format!(
            "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
            utf8_percent_encode(&cid, NON_ALPHANUMERIC),
            utf8_percent_encode(&csec, NON_ALPHANUMERIC),
            utf8_percent_encode(&refresh_tok, NON_ALPHANUMERIC),
        );
        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded; charset=UTF-8",
            )
            .body(form_body)
            .send()
            .map_err(|e| format!("Network error refreshing Google Drive token: {e}"))?;

        if !resp.status().is_success() {
            let st = resp.status();
            let txt = resp.text().unwrap_or_default();
            return Err(format!("Google token refresh HTTP {st}: {txt}"));
        }

        #[derive(Deserialize)]
        struct RefreshPayload {
            access_token: String,
            #[serde(default)]
            refresh_token: Option<String>,
            #[serde(default)]
            expires_in: i64,
        }
        let parsed: RefreshPayload = resp
            .json()
            .map_err(|e| format!("Invalid token refresh JSON: {e}"))?;
        let expires_at = Utc::now().timestamp() + parsed.expires_in.max(300);

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.auth.access_token = parsed.access_token.clone();
            if let Some(new_rt) = parsed.refresh_token.filter(|s| !s.is_empty()) {
                g.auth.refresh_token = new_rt;
            }
            g.auth.expires_at_unix = expires_at;
            let _ = write_json_atomic(&self.app_data_dir, GDRIVE_AUTH_FILENAME, &g.auth);
        }
        Ok((parsed.access_token, email))
    }

    // --- App-Managed Folders (`ChromaBridge Events/<Event Name>` + `anyone/reader`) ---

    pub fn ensure_public_event_folder_blocking(
        &self,
        event_name: &str,
    ) -> Result<GDriveAppFolderMeta, String> {
        let clean_event = {
            let t = event_name.trim();
            if t.is_empty() {
                "Live Event".to_string()
            } else {
                t.to_string()
            }
        };
        let (token, _) = self.ensure_valid_access_token()?;

        let root_id =
            self.find_or_create_drive_folder(&token, GDRIVE_ROOT_EVENTS_FOLDER_NAME, None)?;
        let event_folder_id =
            self.find_or_create_drive_folder(&token, &clean_event, Some(&root_id))?;

        // Apply `anyone` / `reader` public access once on the event folder so uploaded shots inherit public view/download
        self.apply_anyone_reader_permission(&token, &event_folder_id)?;

        let meta = GDriveAppFolderMeta {
            folder_id: event_folder_id.clone(),
            folder_name: clean_event,
            folder_url: format_gdrive_folder_url(&event_folder_id),
            root_folder_id: root_id,
            created_at: Utc::now().to_rfc3339(),
        };

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = g
                .app_folders
                .iter_mut()
                .find(|f| f.folder_id == meta.folder_id)
            {
                *slot = meta.clone();
            } else {
                g.app_folders.insert(0, meta.clone());
            }
            write_json_atomic(
                &self.app_data_dir,
                GDRIVE_APP_FOLDERS_FILENAME,
                &g.app_folders,
            )?;
        }
        self.emit_status();
        Ok(meta)
    }

    fn find_or_create_drive_folder(
        &self,
        token: &str,
        folder_name: &str,
        parent_id: Option<&str>,
    ) -> Result<String, String> {
        let escaped_name = folder_name.replace('\\', "\\\\").replace('\'', "\\'");
        let q = match parent_id {
            Some(pid) => format!(
                "mimeType='application/vnd.google-apps.folder' and name='{escaped_name}' and '{pid}' in parents and trashed=false"
            ),
            None => format!(
                "mimeType='application/vnd.google-apps.folder' and name='{escaped_name}' and trashed=false"
            ),
        };
        let search_url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&fields=files(id,name)&pageSize=5",
            utf8_percent_encode(&q, NON_ALPHANUMERIC)
        );
        let search_resp = self
            .http
            .get(&search_url)
            .bearer_auth(token)
            .send()
            .map_err(|e| format!("Failed searching Google Drive folders: {e}"))?;
        if search_resp.status().is_success() {
            let val: serde_json::Value = search_resp.json().unwrap_or_default();
            if let Some(existing_id) = val
                .get("files")
                .and_then(|f| f.as_array())
                .and_then(|arr| arr.first())
                .and_then(|item| item.get("id"))
                .and_then(|id| id.as_str())
                .filter(|s| !s.is_empty())
            {
                return Ok(existing_id.to_string());
            }
        }

        let mut create_body = serde_json::json!({
            "name": folder_name,
            "mimeType": "application/vnd.google-apps.folder",
        });
        if let Some(pid) = parent_id {
            create_body["parents"] = serde_json::json!([pid]);
        }

        let create_resp = self
            .http
            .post("https://www.googleapis.com/drive/v3/files?fields=id,name")
            .bearer_auth(token)
            .json(&create_body)
            .send()
            .map_err(|e| format!("Failed creating Google Drive folder '{folder_name}': {e}"))?;
        if !create_resp.status().is_success() {
            let st = create_resp.status();
            let txt = create_resp.text().unwrap_or_default();
            return Err(format!(
                "Google Drive folder creation failed ({st}): {txt}"
            ));
        }
        let val: serde_json::Value = create_resp
            .json()
            .map_err(|e| format!("Invalid folder creation JSON: {e}"))?;
        val.get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "Google Drive folder creation returned no id.".to_string())
    }

    fn apply_anyone_reader_permission(&self, token: &str, folder_id: &str) -> Result<(), String> {
        let url = format!(
            "https://www.googleapis.com/drive/v3/files/{}/permissions",
            folder_id.trim()
        );
        let resp = self
            .http
            .post(&url)
            .bearer_auth(token)
            .json(&serde_json::json!({
                "role": "reader",
                "type": "anyone",
            }))
            .send()
            .map_err(|e| format!("Failed setting public permission on event folder: {e}"))?;
        if !resp.status().is_success() {
            let st = resp.status();
            let txt = resp.text().unwrap_or_default();
            return Err(format!(
                "Failed applying public reader permission ({st}): {txt}"
            ));
        }
        Ok(())
    }

    // --- Persistent Upload Queue & Background Worker ---

    pub fn enqueue_upload(
        &self,
        photo_id: &str,
        source_key: &str,
        file_path: &Path,
        file_name: &str,
        target_file_id: Option<String>,
        drive_folder_id: &str,
    ) -> Result<GDriveUploadJob, String> {
        if drive_folder_id.trim().is_empty() {
            return Err("No active Google Drive event folder configured.".to_string());
        }
        let now_str = chrono::Local::now().format("%H:%M:%S").to_string();
        let job = GDriveUploadJob {
            id: Uuid::new_v4().to_string(),
            photo_id: photo_id.to_string(),
            source_key: source_key.to_string(),
            file_path: file_path.to_string_lossy().to_string(),
            file_name: file_name.to_string(),
            target_file_id,
            drive_folder_id: drive_folder_id.trim().to_string(),
            status: GDriveUploadStatus::QueuedOffline,
            attempts: 0,
            next_retry_unix: 0,
            web_url: None,
            error_reason: None,
            created_at: now_str.clone(),
            updated_at: now_str,
        };

        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.jobs.insert(0, job.clone());
            // Keep at most 250 completed history records so JSON stays compact
            let mut uploaded_seen = 0usize;
            g.jobs.retain(|j| {
                if j.status == GDriveUploadStatus::Uploaded {
                    uploaded_seen += 1;
                    uploaded_seen <= 250
                } else {
                    true
                }
            });
            write_json_atomic(&self.app_data_dir, GDRIVE_UPLOAD_QUEUE_FILENAME, &g.jobs)?;
        }
        self.emit_status();
        self.wake_cv.notify_all();
        Ok(job)
    }

    pub fn retry_single_upload(&self, job_or_source_key: &str) -> Result<(), String> {
        let needle = job_or_source_key.trim();
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(job) = g
                .jobs
                .iter_mut()
                .find(|j| j.id == needle || j.source_key == needle || j.file_path == needle)
            else {
                return Err("Upload job not found.".to_string());
            };
            if job.status != GDriveUploadStatus::Uploaded {
                job.status = GDriveUploadStatus::QueuedOffline;
                job.next_retry_unix = 0;
                job.error_reason = None;
                job.updated_at = chrono::Local::now().format("%H:%M:%S").to_string();
            }
            write_json_atomic(&self.app_data_dir, GDRIVE_UPLOAD_QUEUE_FILENAME, &g.jobs)?;
        }
        self.emit_status();
        self.wake_cv.notify_all();
        Ok(())
    }

    pub fn retry_all_pending(&self) -> Result<usize, String> {
        let mut count = 0usize;
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let now_str = chrono::Local::now().format("%H:%M:%S").to_string();
            for j in &mut g.jobs {
                if matches!(
                    j.status,
                    GDriveUploadStatus::Failed | GDriveUploadStatus::QueuedOffline
                ) {
                    j.status = GDriveUploadStatus::QueuedOffline;
                    j.next_retry_unix = 0;
                    j.error_reason = None;
                    j.updated_at = now_str.clone();
                    count += 1;
                }
            }
            write_json_atomic(&self.app_data_dir, GDRIVE_UPLOAD_QUEUE_FILENAME, &g.jobs)?;
        }
        self.emit_status();
        self.wake_cv.notify_all();
        Ok(count)
    }

    fn run_upload_worker_loop(self: &Arc<Self>) {
        while !self.stop_worker.load(Ordering::Relaxed) {
            let next_job_opt = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                let now = Utc::now().timestamp();

                // Pick oldest ready `QueuedOffline` job (scan back-to-front for FIFO order)
                let ready_idx = if g.auth.is_connected() {
                    (0..g.jobs.len()).rev().find(|&idx| {
                        g.jobs[idx].status == GDriveUploadStatus::QueuedOffline
                            && g.jobs[idx].next_retry_unix <= now
                    })
                } else {
                    None
                };

                if let Some(idx) = ready_idx {
                    g.jobs[idx].status = GDriveUploadStatus::Uploading;
                    g.jobs[idx].attempts = g.jobs[idx].attempts.saturating_add(1);
                    g.jobs[idx].updated_at = chrono::Local::now().format("%H:%M:%S").to_string();
                    Some(g.jobs[idx].clone())
                } else {
                    let _ = self
                        .wake_cv
                        .wait_timeout(g, Duration::from_secs(2))
                        .unwrap_or_else(|e| e.into_inner());
                    None
                }
            };

            let Some(job) = next_job_opt else {
                continue;
            };
            self.emit_status();

            let outcome = self.perform_single_multipart_upload(&job);
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = g.jobs.iter_mut().find(|j| j.id == job.id) {
                    slot.updated_at = chrono::Local::now().format("%H:%M:%S").to_string();
                    match outcome {
                        Ok(uploaded_file_id) => {
                            slot.status = GDriveUploadStatus::Uploaded;
                            slot.error_reason = None;
                            slot.web_url = Some(format!(
                                "https://drive.google.com/file/d/{uploaded_file_id}/view"
                            ));
                        }
                        Err((is_transient, reason)) => {
                            if is_transient && slot.attempts < 12 {
                                let delay = compute_backoff_delay_secs(slot.attempts);
                                slot.status = GDriveUploadStatus::QueuedOffline;
                                slot.next_retry_unix = Utc::now().timestamp() + delay;
                                slot.error_reason =
                                    Some(format!("{reason} (auto-retry in {delay}s)"));
                            } else {
                                slot.status = GDriveUploadStatus::Failed;
                                slot.error_reason = Some(reason);
                            }
                        }
                    }
                }
                let _ = write_json_atomic(&self.app_data_dir, GDRIVE_UPLOAD_QUEUE_FILENAME, &g.jobs);
            }
            self.emit_status();
            self.spawn_background_pool_replenish();
        }
    }

    fn perform_single_multipart_upload(
        &self,
        job: &GDriveUploadJob,
    ) -> Result<String, (bool, String)> {
        let path = Path::new(&job.file_path);
        if !path.exists() {
            return Err((
                false,
                format!("Local photo file missing: {}", path.display()),
            ));
        }
        let file_bytes = std::fs::read(path)
            .map_err(|e| (false, format!("Failed reading photo file: {e}")))?;

        let (token, _) = self
            .ensure_valid_access_token()
            .map_err(|e| (true, e))?;

        let mime_type = if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            "image/png"
        } else {
            "image/jpeg"
        };

        let boundary = format!("cb_gdrive_{}", Uuid::new_v4().simple());
        let body = build_gdrive_multipart_related_body(
            &boundary,
            job.target_file_id.as_deref(),
            &job.file_name,
            &job.drive_folder_id,
            mime_type,
            &file_bytes,
        );

        let resp = self
            .http
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,name,webViewLink")
            .bearer_auth(&token)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={boundary}"),
            )
            .body(body)
            .send()
            .map_err(|e| (true, format!("Network unreachable: {e}")))?;

        let status = resp.status();
        if status.is_success() {
            let val: serde_json::Value = resp
                .json()
                .map_err(|e| (true, format!("Invalid upload response JSON: {e}")))?;
            let id = val
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| job.target_file_id.clone())
                .unwrap_or_default();
            return Ok(id);
        }

        let err_txt = resp.text().unwrap_or_default();
        let transient =
            status.as_u16() == 401 || status.as_u16() == 408 || status.as_u16() == 429 || status.is_server_error();
        if status.as_u16() == 401 {
            // Force next attempt to refresh access token
            if let Ok(mut g) = self.inner.lock() {
                g.auth.expires_at_unix = 0;
            }
        }
        Err((transient, format!("Drive upload HTTP {status}: {err_txt}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn pkce_s256_matches_rfc7636_test_vector() {
        // RFC 7636 Appendix B standard PKCE S256 vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = compute_pkce_s256_challenge(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn gdrive_multipart_related_request_assembly() {
        let img_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
        let body = build_gdrive_multipart_related_body(
            "bound_123",
            Some("1PreGenFileIdXYZ"),
            "DSC_0042.jpg",
            "1EventFolderABC",
            "image/jpeg",
            &img_bytes,
        );
        let text_lossy = String::from_utf8_lossy(&body);
        assert!(text_lossy.starts_with("--bound_123\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n"));
        assert!(text_lossy.contains("\"id\":\"1PreGenFileIdXYZ\""));
        assert!(text_lossy.contains("\"name\":\"DSC_0042.jpg\""));
        assert!(text_lossy.contains("\"parents\":[\"1EventFolderABC\"]"));
        assert!(text_lossy.contains("\r\n--bound_123\r\nContent-Type: image/jpeg\r\n\r\n"));
        assert!(body.ends_with(b"\r\n--bound_123--\r\n"));
    }

    #[test]
    fn persisted_id_pool_claiming_url_modes_and_offline_fallback() {
        let mut pool = GDriveIdPoolStore {
            account_email: "studio@example.com".to_string(),
            ids: vec!["id_alpha".to_string(), "id_beta".to_string()],
        };

        // 1. Direct FileView format (`pop` returns `id_beta`)
        let c1 = claim_from_id_pool(
            &mut pool,
            "studio@example.com",
            GDriveQrLinkMode::FileView,
            "folder_999",
        )
        .unwrap();
        assert_eq!(c1.claimed_file_id.as_deref(), Some("id_beta"));
        assert_eq!(
            c1.qr_url,
            "https://drive.google.com/file/d/id_beta/view"
        );
        assert!(c1.needs_replenish); // < 25 threshold
        assert!(!c1.fell_back_to_folder);

        // 2. DirectDownload format (`uc?export=download&id=...`)
        let c2 = claim_from_id_pool(
            &mut pool,
            "studio@example.com",
            GDriveQrLinkMode::DirectDownload,
            "folder_999",
        )
        .unwrap();
        assert_eq!(c2.claimed_file_id.as_deref(), Some("id_alpha"));
        assert_eq!(
            c2.qr_url,
            "https://drive.google.com/uc?export=download&id=id_alpha"
        );
        assert!(!c2.fell_back_to_folder);

        // 3. Pool now empty offline -> falls back gracefully to Event Folder Gallery link
        let c3 = claim_from_id_pool(
            &mut pool,
            "studio@example.com",
            GDriveQrLinkMode::FileView,
            "folder_999",
        )
        .unwrap();
        assert!(c3.claimed_file_id.is_none());
        assert_eq!(
            c3.qr_url,
            "https://drive.google.com/drive/folders/folder_999"
        );
        assert!(c3.fell_back_to_folder);

        // 4. Switching account purges old account's pre-generated IDs safely
        pool.ids.push("old_user_id".to_string());
        let c4 = claim_from_id_pool(
            &mut pool,
            "other_account@example.com",
            GDriveQrLinkMode::FileView,
            "folder_777",
        )
        .unwrap();
        assert!(c4.fell_back_to_folder);
        assert_eq!(pool.account_email, "other_account@example.com");
    }

    #[test]
    fn offline_upload_queue_persistence_and_retry_all() {
        let dir = tempdir().expect("tempdir");
        let photo_path = dir.path().join("shot1.jpg");
        std::fs::write(&photo_path, b"fake_jpeg").unwrap();

        let mgr = GoogleDriveManager::new_without_worker_for_test(dir.path().to_path_buf());
        let queued = mgr
            .enqueue_upload(
                "p_001",
                "raw_shot1.jpg",
                &photo_path,
                "shot1.jpg",
                Some("1DriveId001".to_string()),
                "1FolderId",
            )
            .unwrap();
        assert_eq!(queued.status, GDriveUploadStatus::QueuedOffline);

        // Simulate failure & restart reload from `gdrive_upload_queue.json`
        {
            let mut g = mgr.inner.lock().unwrap();
            g.jobs[0].status = GDriveUploadStatus::Failed;
            g.jobs[0].error_reason = Some("Offline".to_string());
            write_json_atomic(dir.path(), GDRIVE_UPLOAD_QUEUE_FILENAME, &g.jobs).unwrap();
        }

        let reloaded = GoogleDriveManager::new_without_worker_for_test(dir.path().to_path_buf());
        assert_eq!(reloaded.snapshot().counts.failed, 1);

        let reset_count = reloaded.retry_all_pending().unwrap();
        assert_eq!(reset_count, 1);
        assert_eq!(reloaded.snapshot().counts.queued_offline, 1);
        assert_eq!(reloaded.snapshot().counts.failed, 0);
        assert_eq!(compute_backoff_delay_secs(1), 2);
        assert_eq!(compute_backoff_delay_secs(3), 8);
        assert_eq!(compute_backoff_delay_secs(9), 60);
    }

    #[test]
    fn claiming_populated_pool_always_returns_direct_photo_url_never_folder() {
        let dir = tempdir().expect("tempdir");
        let pool = GDriveIdPoolStore {
            account_email: "events@studio.com".to_string(),
            ids: (1..=30).map(|n| format!("1PhotoFileId_{n:03}")).collect(),
        };
        write_json_atomic(dir.path(), GDRIVE_ID_POOL_FILENAME, &pool).unwrap();
        let auth = GDriveAuthRecord {
            email: "events@studio.com".to_string(),
            access_token: "test_tok".to_string(),
            refresh_token: "test_ref".to_string(),
            expires_at_unix: Utc::now().timestamp() + 3600,
            ..GDriveAuthRecord::default()
        };
        write_json_atomic(dir.path(), GDRIVE_AUTH_FILENAME, &auth).unwrap();

        let mgr = GoogleDriveManager::new_without_worker_for_test(dir.path().to_path_buf());
        let claimed = mgr
            .claim_instant_qr_target(GDriveQrLinkMode::FileView, "1ParentEventFolderXYZ")
            .unwrap();
        assert_eq!(
            claimed.claimed_file_id.as_deref(),
            Some("1PhotoFileId_030")
        );
        assert_eq!(
            claimed.qr_url,
            "https://drive.google.com/file/d/1PhotoFileId_030/view"
        );
        assert!(!claimed.qr_url.contains("/drive/folders/"));
        assert!(!claimed.fell_back_to_folder);
        assert_eq!(mgr.snapshot().cached_id_count, 29);
    }
}

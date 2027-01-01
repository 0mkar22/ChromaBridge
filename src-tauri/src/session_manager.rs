use crate::color_engine::adaptive::AdaptiveStyle;
use crate::color_engine::FineTuneParams;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SESSIONS_FILENAME: &str = "event_sessions.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PhotoCullState {
    /// 0 = unrated, 1..=5 = star rating
    pub rating: u8,
    pub rejected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionSnapshotRecord {
    pub shot_index: usize,
    pub source_path: String,
    pub file_name: String,
    pub is_raw: bool,
    pub thumb_data_url: String,
    /// `"loaded"` | `"saved"`
    pub status: String,
    pub saved_path: Option<String>,
    pub clean_path: Option<String>,
    pub printed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum EventGradePreset {
    #[serde(rename_all = "camelCase")]
    Adaptive {
        style: AdaptiveStyle,
        skin_protection: f32,
    },
    #[serde(rename_all = "camelCase")]
    Reference {
        #[serde(default)]
        saved_look_id: Option<String>,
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

impl Default for EventGradePreset {
    fn default() -> Self {
        Self::Adaptive {
            style: AdaptiveStyle::AutoBalance,
            skin_protection: 70.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventSession {
    pub id: String,
    pub name: String,
    pub date: String,
    pub output_folder: String,
    pub hot_folder: String,
    #[serde(default)]
    pub active_grade_preset: EventGradePreset,
    #[serde(default)]
    pub fine_tune_state: FineTuneParams,
    #[serde(default)]
    pub overlay_preset_id: Option<String>,
    #[serde(default)]
    pub qr_url_template: String,
    #[serde(default)]
    pub selected_printer: String,
    #[serde(default)]
    pub print_count: u32,
    #[serde(default)]
    pub photo_cull: BTreeMap<String, PhotoCullState>,
    #[serde(default)]
    pub drive_folder_id: Option<String>,
    #[serde(default)]
    pub drive_folder_name: Option<String>,
    #[serde(default)]
    pub drive_folder_url: Option<String>,
    #[serde(default)]
    pub captured_snapshots: Vec<SessionSnapshotRecord>,
    #[serde(default)]
    pub shot_counter: usize,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateEventSessionRequest {
    pub name: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub output_folder: String,
    #[serde(default)]
    pub hot_folder: String,
    #[serde(default)]
    pub active_grade_preset: EventGradePreset,
    #[serde(default)]
    pub fine_tune_state: FineTuneParams,
    #[serde(default)]
    pub overlay_preset_id: Option<String>,
    #[serde(default)]
    pub qr_url_template: String,
    #[serde(default)]
    pub selected_printer: String,
}

fn sessions_file_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(SESSIONS_FILENAME)
}

fn read_all_sessions(app_data_dir: &Path) -> Result<Vec<EventSession>, String> {
    let path = sessions_file_path(app_data_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<EventSession>>(&raw)
        .map_err(|e| format!("Corrupt event_sessions.json payload: {e}"))
}

fn write_all_sessions_atomic(app_data_dir: &Path, sessions: &[EventSession]) -> Result<(), String> {
    std::fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Failed creating app data directory: {e}"))?;
    let dest = sessions_file_path(app_data_dir);
    let tmp = app_data_dir.join("event_sessions.json.tmp");
    let raw = serde_json::to_string_pretty(sessions)
        .map_err(|e| format!("Failed serializing event sessions: {e}"))?;
    std::fs::write(&tmp, &raw)
        .map_err(|e| format!("Failed writing temporary event_sessions file: {e}"))?;
    if std::fs::rename(&tmp, &dest).is_err() {
        // Windows fallback if destination is briefly held
        std::fs::write(&dest, &raw)
            .map_err(|e| format!("Failed writing event_sessions.json: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn list_sessions_in_dir(app_data_dir: &Path) -> Result<Vec<EventSession>, String> {
    let mut sessions = read_all_sessions(app_data_dir)?;
    // Newest created_at first so active/recent events sit at the top of the switcher
    sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(sessions)
}

pub fn create_session_in_dir(
    app_data_dir: &Path,
    req: CreateEventSessionRequest,
) -> Result<EventSession, String> {
    let clean_name = req.name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Event name cannot be empty.".to_string());
    }
    let now = Utc::now();
    let clean_date = if req.date.trim().is_empty() {
        now.format("%Y-%m-%d").to_string()
    } else {
        req.date.trim().to_string()
    };

    let session = EventSession {
        id: Uuid::new_v4().to_string(),
        name: clean_name,
        date: clean_date,
        output_folder: req.output_folder.trim().to_string(),
        hot_folder: req.hot_folder.trim().to_string(),
        active_grade_preset: req.active_grade_preset,
        fine_tune_state: req.fine_tune_state,
        overlay_preset_id: req
            .overlay_preset_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        qr_url_template: req.qr_url_template.trim().to_string(),
        selected_printer: req.selected_printer.trim().to_string(),
        print_count: 0,
        photo_cull: BTreeMap::new(),
        drive_folder_id: None,
        drive_folder_name: None,
        drive_folder_url: None,
        captured_snapshots: Vec::new(),
        shot_counter: 0,
        created_at: now.to_rfc3339(),
    };

    let mut sessions = read_all_sessions(app_data_dir)?;
    sessions.insert(0, session.clone());
    write_all_sessions_atomic(app_data_dir, &sessions)?;
    Ok(session)
}

pub fn load_session_in_dir(app_data_dir: &Path, id: &str) -> Result<EventSession, String> {
    let trimmed_id = id.trim();
    let sessions = read_all_sessions(app_data_dir)?;
    sessions
        .into_iter()
        .find(|s| s.id == trimmed_id)
        .ok_or_else(|| format!("Event session '{trimmed_id}' not found."))
}

pub fn update_session_in_dir(
    app_data_dir: &Path,
    mut updated: EventSession,
) -> Result<EventSession, String> {
    let clean_name = updated.name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Event name cannot be empty.".to_string());
    }
    updated.name = clean_name;
    updated.date = updated.date.trim().to_string();
    updated.output_folder = updated.output_folder.trim().to_string();
    updated.hot_folder = updated.hot_folder.trim().to_string();
    updated.overlay_preset_id = updated
        .overlay_preset_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    updated.qr_url_template = updated.qr_url_template.trim().to_string();
    updated.selected_printer = updated.selected_printer.trim().to_string();
    updated.drive_folder_id = updated
        .drive_folder_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    updated.drive_folder_name = updated
        .drive_folder_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    updated.drive_folder_url = updated
        .drive_folder_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if updated.captured_snapshots.len() > 80 {
        updated.captured_snapshots.truncate(80);
    }

    let mut sessions = read_all_sessions(app_data_dir)?;
    let slot = sessions
        .iter_mut()
        .find(|s| s.id == updated.id)
        .ok_or_else(|| format!("Event session '{}' not found.", updated.id))?;
    // Preserve immutable creation timestamp
    updated.created_at = slot.created_at.clone();
    *slot = updated.clone();
    write_all_sessions_atomic(app_data_dir, &sessions)?;
    Ok(updated)
}

pub fn delete_session_in_dir(app_data_dir: &Path, id: &str) -> Result<(), String> {
    let trimmed_id = id.trim();
    let mut sessions = read_all_sessions(app_data_dir)?;
    let before = sessions.len();
    sessions.retain(|s| s.id != trimmed_id);
    if sessions.len() == before {
        return Err(format!("Event session '{trimmed_id}' not found."));
    }
    write_all_sessions_atomic(app_data_dir, &sessions)
}

/// Atomically increments `print_count` by `delta` for `session_id` inside `event_sessions.json`.
/// Returns `Ok(Some(updated_session))` when found, or `Ok(None)` if `session_id` is empty/missing.
pub fn increment_session_print_count_in_dir(
    app_data_dir: &Path,
    session_id: &str,
    delta: u32,
) -> Result<Option<EventSession>, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() || delta == 0 {
        return Ok(None);
    }
    let mut sessions = read_all_sessions(app_data_dir)?;
    let Some(slot) = sessions.iter_mut().find(|s| s.id == trimmed) else {
        return Ok(None);
    };
    slot.print_count = slot.print_count.saturating_add(delta);
    let updated = slot.clone();
    write_all_sessions_atomic(app_data_dir, &sessions)?;
    Ok(Some(updated))
}

/// Links or clears an app-managed Google Drive folder on `session_id` inside `event_sessions.json`.
pub fn set_session_drive_folder_in_dir(
    app_data_dir: &Path,
    session_id: &str,
    folder_id: Option<String>,
    folder_name: Option<String>,
    folder_url: Option<String>,
) -> Result<Option<EventSession>, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut sessions = read_all_sessions(app_data_dir)?;
    let Some(slot) = sessions.iter_mut().find(|s| s.id == trimmed) else {
        return Ok(None);
    };
    slot.drive_folder_id = folder_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    slot.drive_folder_name = folder_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    slot.drive_folder_url = folder_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let updated = slot.clone();
    write_all_sessions_atomic(app_data_dir, &sessions)?;
    Ok(Some(updated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_create_req(name: &str) -> CreateEventSessionRequest {
        CreateEventSessionRequest {
            name: name.to_string(),
            date: "2026-12-30".to_string(),
            output_folder: "C:/Events/Gala/Graded".to_string(),
            hot_folder: "C:/Events/Gala/Incoming".to_string(),
            active_grade_preset: EventGradePreset::Adaptive {
                style: AdaptiveStyle::FilmEmulation,
                skin_protection: 80.0,
            },
            fine_tune_state: FineTuneParams {
                intensity: 0.9,
                temperature: 6.0,
                brightness: 4.0,
                sharpness: 14.0,
                ..FineTuneParams::default()
            },
            overlay_preset_id: Some("preset-123".to_string()),
            qr_url_template: "https://gallery.example.com/gala/{stem}".to_string(),
            selected_printer: "EPSON L8050 Series".to_string(),
        }
    }

    #[test]
    fn test_event_session_crud_and_disk_persistence() {
        let dir = tempdir().expect("create temp dir");
        let app_dir = dir.path();

        // Initially empty
        assert!(list_sessions_in_dir(app_dir).unwrap().is_empty());

        // Reject blank event name
        assert!(create_session_in_dir(app_dir, sample_create_req("   ")).is_err());

        // Create two sessions
        let first = create_session_in_dir(app_dir, sample_create_req("Corporate Summit")).unwrap();
        assert_eq!(first.name, "Corporate Summit");
        assert_eq!(first.print_count, 0);
        assert_eq!(first.selected_printer, "EPSON L8050 Series");
        assert!(app_dir.join(SESSIONS_FILENAME).exists());

        let mut second_req = sample_create_req("Wedding Reception");
        second_req.active_grade_preset = EventGradePreset::Reference {
            saved_look_id: Some("look-amber-cinema".to_string()),
            color_match: 88.0,
            tone_match: 52.0,
            skin_protection: 78.0,
        };
        let second = create_session_in_dir(app_dir, second_req).unwrap();

        // Load by ID verifies exact JSON roundtrip
        let loaded_first = load_session_in_dir(app_dir, &first.id).unwrap();
        assert_eq!(loaded_first, first);

        let loaded_second = load_session_in_dir(app_dir, &second.id).unwrap();
        assert_eq!(loaded_second, second);

        // Update print_count, QR URL, fine-tune sliders, and photo culling flags and verify persistence across reload
        let mut modified = loaded_first.clone();
        modified.print_count = 27;
        modified.qr_url_template = "https://photos.example.com/summit/{index}".to_string();
        modified.fine_tune_state.brightness = 12.0;
        modified.photo_cull.insert(
            "C:/Events/Gala/DSC0001.JPG".to_string(),
            PhotoCullState {
                rating: 5,
                rejected: false,
            },
        );
        modified.photo_cull.insert(
            "C:/Events/Gala/DSC0002.JPG".to_string(),
            PhotoCullState {
                rating: 0,
                rejected: true,
            },
        );
        let saved_mod = update_session_in_dir(app_dir, modified).unwrap();
        assert_eq!(saved_mod.print_count, 27);
        assert_eq!(saved_mod.created_at, first.created_at);

        let reloaded = load_session_in_dir(app_dir, &first.id).unwrap();
        assert_eq!(reloaded.print_count, 27);
        assert_eq!(reloaded.fine_tune_state.brightness, 12.0);
        assert_eq!(
            reloaded.photo_cull["C:/Events/Gala/DSC0001.JPG"],
            PhotoCullState {
                rating: 5,
                rejected: false,
            }
        );
        assert!(reloaded.photo_cull["C:/Events/Gala/DSC0002.JPG"].rejected);
        assert_eq!(
            reloaded.qr_url_template,
            "https://photos.example.com/summit/{index}"
        );

        // List returns both persisted sessions
        let listed = list_sessions_in_dir(app_dir).unwrap();
        assert_eq!(listed.len(), 2);

        // Delete first session and verify removal
        delete_session_in_dir(app_dir, &first.id).unwrap();
        assert!(load_session_in_dir(app_dir, &first.id).is_err());
        assert!(delete_session_in_dir(app_dir, &first.id).is_err());

        let remaining = list_sessions_in_dir(app_dir).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, second.id);
    }

    #[test]
    fn new_event_session_initializes_empty_snapshots_and_zero_counter_isolated() {
        let dir = tempdir().expect("create temp dir");
        let app_dir = dir.path();

        let mut gala = create_session_in_dir(app_dir, sample_create_req("Gala Night")).unwrap();
        assert!(gala.captured_snapshots.is_empty());
        assert_eq!(gala.shot_counter, 0);

        gala.shot_counter = 14;
        gala.captured_snapshots.push(SessionSnapshotRecord {
            shot_index: 14,
            source_path: "C:/Spool/LiveSnap_0014.jpg".to_string(),
            file_name: "LiveSnap_0014.jpg".to_string(),
            is_raw: false,
            thumb_data_url: "data:image/jpeg;base64,AAA".to_string(),
            status: "saved".to_string(),
            saved_path: Some("C:/Events/Gala/Graded/LiveSnap_0014.jpg".to_string()),
            clean_path: None,
            printed: true,
        });
        update_session_in_dir(app_dir, gala.clone()).unwrap();

        // Creating a brand-new event starts completely clean (0 snapshots, shot_counter = 0)
        // without mutating the previous Gala Night session
        let wedding = create_session_in_dir(app_dir, sample_create_req("Morning Wedding")).unwrap();
        assert!(wedding.captured_snapshots.is_empty());
        assert_eq!(wedding.shot_counter, 0);

        let reloaded_gala = load_session_in_dir(app_dir, &gala.id).unwrap();
        assert_eq!(reloaded_gala.shot_counter, 14);
        assert_eq!(reloaded_gala.captured_snapshots.len(), 1);
        assert_eq!(
            reloaded_gala.captured_snapshots[0].file_name,
            "LiveSnap_0014.jpg"
        );
    }
}

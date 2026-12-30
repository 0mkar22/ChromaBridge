use crate::color_engine::lut::Lut3D;
use crate::color_engine::lut_parser::{parse_cube_lut_str, resample_lut_with_skin_protection};
use crate::color_engine::FineTuneParams;
use crate::session_manager::EventGradePreset;
use crate::state::AppState;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

const CUSTOM_LUTS_DIR: &str = "custom_luts";
const CUSTOM_PRESETS_FILE: &str = "custom_presets.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLutMeta {
    pub id: String,
    pub name: String,
    pub original_size: usize,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomPreset {
    pub id: String,
    pub name: String,
    pub grade: EventGradePreset,
    pub fine_tune: FineTuneParams,
    pub created_at: String,
}

fn custom_luts_dir(app_data_dir: &Path) -> Result<PathBuf, String> {
    let dir = app_data_dir.join(CUSTOM_LUTS_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating custom_luts directory: {e}"))?;
    Ok(dir)
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

pub fn import_custom_lut_in_dir(
    app_data_dir: &Path,
    source_path: &Path,
) -> Result<(CustomLutMeta, Lut3D), String> {
    if !source_path.exists() {
        return Err(format!(
            "LUT file '{}' does not exist.",
            source_path.display()
        ));
    }
    let raw_text = std::fs::read_to_string(source_path)
        .map_err(|e| format!("Failed reading .cube file '{}': {e}", source_path.display()))?;
    let parsed = parse_cube_lut_str(&raw_text)?;

    let stem_fallback = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom LUT")
        .replace('_', " ");
    let clean_name = parsed
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("untitled"))
        .unwrap_or(stem_fallback.trim())
        .to_string();
    let final_name = if clean_name.is_empty() {
        "Custom LUT".to_string()
    } else {
        clean_name
    };

    let master_33 = resample_lut_with_skin_protection(&parsed.lut, 33, 0.0);
    let id = Uuid::new_v4().to_string();
    let meta = CustomLutMeta {
        id: id.clone(),
        name: final_name.clone(),
        original_size: parsed.original_size,
        created_at: Utc::now().to_rfc3339(),
    };

    let dir = custom_luts_dir(app_data_dir)?;
    let cube_path = dir.join(format!("{id}.cube"));
    let meta_path = dir.join(format!("{id}.json"));

    std::fs::write(&cube_path, master_33.to_cube_string(&final_name))
        .map_err(|e| format!("Failed saving normalized .cube LUT: {e}"))?;
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("Failed serializing custom LUT metadata: {e}"))?;
    std::fs::write(&meta_path, meta_json)
        .map_err(|e| format!("Failed writing custom LUT metadata: {e}"))?;

    Ok((meta, master_33))
}

pub fn list_custom_luts_in_dir(app_data_dir: &Path) -> Result<Vec<CustomLutMeta>, String> {
    let dir = custom_luts_dir(app_data_dir)?;
    let entries = std::fs::read_dir(&dir)
        .map_err(|e| format!("Failed reading custom_luts directory: {e}"))?;
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(meta) = serde_json::from_str::<CustomLutMeta>(&raw) {
                if dir.join(format!("{}.cube", meta.id)).exists() {
                    list.push(meta);
                }
            }
        }
    }
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(list)
}

pub fn load_custom_lut_in_dir(
    app_data_dir: &Path,
    id: &str,
) -> Result<(CustomLutMeta, Lut3D), String> {
    let clean_id = sanitize_id(id);
    let dir = custom_luts_dir(app_data_dir)?;
    let meta_path = dir.join(format!("{clean_id}.json"));
    let cube_path = dir.join(format!("{clean_id}.cube"));

    let meta_raw = std::fs::read_to_string(&meta_path)
        .map_err(|_| format!("Imported .cube LUT '{clean_id}' not found."))?;
    let meta: CustomLutMeta = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("Corrupt custom LUT metadata: {e}"))?;
    let cube_raw = std::fs::read_to_string(&cube_path)
        .map_err(|_| format!("Imported .cube payload '{clean_id}' missing."))?;
    let parsed = parse_cube_lut_str(&cube_raw)?;
    let lut_33 = resample_lut_with_skin_protection(&parsed.lut, 33, 0.0);
    Ok((meta, lut_33))
}

/// Resolves an imported `.cube` LUT (`33x33x33`) using the in-memory `AppState::custom_luts` cache
/// so Live Capture, Preview, and Batch workers avoid redundant disk parsing.
pub fn resolve_custom_lut_cached(
    lut_id: &str,
    app_data_dir: &Path,
    state: &AppState,
) -> Result<(String, Arc<Lut3D>), String> {
    let clean_id = sanitize_id(lut_id);
    if clean_id.is_empty() {
        return Err("No custom .cube LUT selected.".to_string());
    }
    if let Ok(guard) = state.custom_luts.lock() {
        if let Some((name, arc_lut)) = guard.get(&clean_id) {
            return Ok((name.clone(), Arc::clone(arc_lut)));
        }
    }
    let (meta, lut_33) = load_custom_lut_in_dir(app_data_dir, &clean_id)?;
    let arc = Arc::new(lut_33);
    if let Ok(mut guard) = state.custom_luts.lock() {
        guard.insert(clean_id, (meta.name.clone(), Arc::clone(&arc)));
    }
    Ok((meta.name, arc))
}

pub fn delete_custom_lut_in_dir(app_data_dir: &Path, id: &str) -> Result<(), String> {
    let clean_id = sanitize_id(id);
    let dir = custom_luts_dir(app_data_dir)?;
    let meta_path = dir.join(format!("{clean_id}.json"));
    let cube_path = dir.join(format!("{clean_id}.cube"));
    if meta_path.exists() {
        std::fs::remove_file(&meta_path)
            .map_err(|e| format!("Failed removing LUT metadata: {e}"))?;
    }
    if cube_path.exists() {
        std::fs::remove_file(&cube_path)
            .map_err(|e| format!("Failed removing .cube file: {e}"))?;
    }
    Ok(())
}

// --- Custom Preset Library ("My Presets") ---

fn read_all_presets(app_data_dir: &Path) -> Result<Vec<CustomPreset>, String> {
    let path = app_data_dir.join(CUSTOM_PRESETS_FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed reading custom_presets.json: {e}"))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<CustomPreset>>(&raw)
        .map_err(|e| format!("Corrupt custom_presets.json: {e}"))
}

fn write_all_presets_atomic(app_data_dir: &Path, presets: &[CustomPreset]) -> Result<(), String> {
    std::fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Failed creating app data dir: {e}"))?;
    let dest = app_data_dir.join(CUSTOM_PRESETS_FILE);
    let tmp = app_data_dir.join("custom_presets.json.tmp");
    let raw = serde_json::to_string_pretty(presets)
        .map_err(|e| format!("Failed serializing custom presets: {e}"))?;
    std::fs::write(&tmp, &raw).map_err(|e| format!("Failed writing temp presets file: {e}"))?;
    if std::fs::rename(&tmp, &dest).is_err() {
        std::fs::write(&dest, &raw)
            .map_err(|e| format!("Failed writing custom_presets.json: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn list_custom_presets_in_dir(app_data_dir: &Path) -> Result<Vec<CustomPreset>, String> {
    let mut presets = read_all_presets(app_data_dir)?;
    presets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(presets)
}

pub fn save_custom_preset_in_dir(
    app_data_dir: &Path,
    name: &str,
    grade: EventGradePreset,
    fine_tune: FineTuneParams,
) -> Result<CustomPreset, String> {
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Preset name cannot be empty.".to_string());
    }
    let preset = CustomPreset {
        id: Uuid::new_v4().to_string(),
        name: clean_name,
        grade,
        fine_tune,
        created_at: Utc::now().to_rfc3339(),
    };
    let mut presets = read_all_presets(app_data_dir)?;
    presets.push(preset.clone());
    write_all_presets_atomic(app_data_dir, &presets)?;
    Ok(preset)
}

pub fn delete_custom_preset_in_dir(app_data_dir: &Path, id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    let mut presets = read_all_presets(app_data_dir)?;
    presets.retain(|p| p.id != trimmed);
    write_all_presets_atomic(app_data_dir, &presets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_import_custom_cube_and_save_preset_library() {
        let dir = tempdir().expect("tempdir");
        let app_dir = dir.path();

        // Write a 17x17x17 .cube file to import
        let sample_cube = app_dir.join("Kodak_2383_Warm.cube");
        let lut17 = Lut3D::identity(17);
        std::fs::write(&sample_cube, lut17.to_cube_string("Kodak 2383 Warm")).unwrap();

        let (meta, resampled) = import_custom_lut_in_dir(app_dir, &sample_cube).unwrap();
        assert_eq!(meta.name, "Kodak 2383 Warm");
        assert_eq!(meta.original_size, 17);
        assert_eq!(resampled.size, 33);

        let listed_luts = list_custom_luts_in_dir(app_dir).unwrap();
        assert_eq!(listed_luts.len(), 1);

        let (loaded_meta, loaded_lut) = load_custom_lut_in_dir(app_dir, &meta.id).unwrap();
        assert_eq!(loaded_meta, meta);
        assert_eq!(loaded_lut.size, 33);

        // Save a Custom Preset bundling the imported LUT + Skin Smoothing + Sharpness + Split Tone
        let ft = FineTuneParams {
            intensity: 0.85,
            skin_smoothing: 35.0,
            sharpness: 18.0,
            shadow_sat: 22.0,
            ..FineTuneParams::default()
        };
        let preset = save_custom_preset_in_dir(
            app_dir,
            "Event Portrait Gold",
            EventGradePreset::CustomLut {
                lut_id: meta.id.clone(),
                skin_protection: 40.0,
            },
            ft.clone(),
        )
        .unwrap();

        let presets = list_custom_presets_in_dir(app_dir).unwrap();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].fine_tune.skin_smoothing, 35.0);
        assert_eq!(presets[0].fine_tune.sharpness, 18.0);

        delete_custom_preset_in_dir(app_dir, &preset.id).unwrap();
        assert!(list_custom_presets_in_dir(app_dir).unwrap().is_empty());

        delete_custom_lut_in_dir(app_dir, &meta.id).unwrap();
        assert!(list_custom_luts_in_dir(app_dir).unwrap().is_empty());
    }
}

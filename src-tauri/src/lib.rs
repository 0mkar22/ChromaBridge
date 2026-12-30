pub mod batch_processor;
pub mod camera_devices;
pub mod camera_watcher;
pub mod color_engine;
pub mod commands;
pub mod overlay_engine;
pub mod preset_manager;
pub mod print_manager;
pub mod session_manager;
pub mod state;
pub mod tether;

use state::{AppSettings, AppState};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let initial_settings = app
                .path()
                .app_data_dir()
                .map(|dir| AppSettings::load_from_dir(&dir))
                .unwrap_or_default();
            app.manage(AppState::new(initial_settings));
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let prev = window
                    .state::<AppState>()
                    .tether_session
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take());
                if let Some(handle) = prev {
                    handle.shutdown_blocking();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_local_image,
            commands::load_clipboard_image,
            commands::load_reference_from_path,
            commands::load_reference_from_bytes,
            commands::save_reference_look,
            commands::list_saved_looks,
            commands::select_saved_look,
            commands::delete_saved_look,
            commands::compute_preview_lut,
            commands::export_cube_lut,
            commands::export_standalone_graded_image,
            commands::refine_ai_vision,
            commands::scan_batch_folder,
            commands::extract_thumbnail,
            commands::start_batch_grade,
            commands::cancel_batch_grade,
            commands::get_app_settings,
            commands::update_app_settings,
            commands::detect_dcim_folders,
            commands::start_live_capture,
            commands::update_live_capture_settings,
            commands::pause_live_capture,
            commands::stop_live_capture,
            commands::get_live_capture_status,
            commands::save_live_photo,
            commands::load_overlay_asset_preview,
            commands::generate_qr_preview,
            commands::save_overlay_preset,
            commands::list_overlay_presets,
            commands::load_overlay_preset,
            commands::delete_overlay_preset,
            commands::list_printers,
            commands::print_image,
            commands::generate_print_preview,
            commands::get_last_print_preview,
            commands::print_existing_preview_file,
            commands::open_printer_driver_properties,
            commands::analyze_live_frame,
            commands::detect_frame_auto_rotation,
            commands::list_usb_cameras,
            commands::process_camera_snapshot,
            commands::list_tether_cameras,
            commands::connect_tether_camera,
            commands::disconnect_tether_camera,
            commands::get_tether_session_status,
            commands::start_tether_live_view,
            commands::stop_tether_live_view,
            commands::trigger_tether_shutter,
            commands::list_event_sessions,
            commands::create_event_session,
            commands::load_event_session,
            commands::update_event_session,
            commands::delete_event_session,
            commands::import_custom_cube_lut,
            commands::list_custom_cube_luts,
            commands::delete_custom_cube_lut,
            commands::list_custom_presets,
            commands::save_custom_preset,
            commands::delete_custom_preset,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChromaBridge Tauri application");
}

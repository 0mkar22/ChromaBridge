pub mod batch_processor;
pub mod camera_devices;
pub mod camera_watcher;
pub mod color_engine;
pub mod commands;
pub mod delivery;
pub mod overlay_engine;
pub mod photobooth_layout;
pub mod preset_manager;
pub mod print_calibration;
pub mod print_manager;
pub mod print_queue;
pub mod session_manager;
pub mod state;
pub mod tether;

use print_queue::PrinterPoolConfig;
use state::{temp_print_dir, AppSettings, AppState};
use std::sync::Arc;
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("chromabridge_appdata"));
            let initial_settings = AppSettings::load_from_dir(&app_data_dir);
            let initial_pool = PrinterPoolConfig::load_from_dir(&app_data_dir);
            let spool_queue_dir = temp_print_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("chromabridge_print_spool"))
                .join("queue");

            let state = AppState::new(
                initial_settings,
                app_data_dir,
                spool_queue_dir,
                initial_pool,
            );
            let handle_for_snap = app.handle().clone();
            let handle_for_done = app.handle().clone();
            state.print_queue.set_observers(
                Arc::new(move |snap| {
                    let _ = handle_for_snap.emit("print-queue-updated", snap);
                }),
                Arc::new(move |done_evt| {
                    let _ = handle_for_done.emit("print-job-completed", done_evt);
                }),
            );

            let handle_for_gdrive = app.handle().clone();
            state.delivery.gdrive.set_observer(Arc::new(move |gd_snap| {
                let _ = handle_for_gdrive.emit("gdrive-status-updated", gd_snap);
            }));

            let handle_for_wall = app.handle().clone();
            state.delivery.set_live_wall_observer(Arc::new(move |shot| {
                let _ = handle_for_wall.emit("live-wall-update", shot);
            }));

            let handle_for_fallback = app.handle().clone();
            state
                .delivery
                .set_fallback_warning_observer(Arc::new(move |msg| {
                    let _ = handle_for_fallback.emit("gdrive-qr-fallback-warning", msg);
                }));

            app.manage(state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if window.label() == "live-wall" {
                    let _ = window.app_handle().emit("live-wall-closed", ());
                } else if window.label() == "main" {
                    let app_state = window.state::<AppState>();
                    app_state.delivery.wifi.stop();
                    let prev = app_state
                        .tether_session
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take());
                    if let Some(handle) = prev {
                        handle.shutdown_blocking();
                    }
                    if let Some(wall_win) = window.app_handle().get_webview_window("live-wall") {
                        let _ = wall_win.close();
                    }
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
            commands::generate_qr_matrix,
            commands::save_raw_png_card,
            commands::print_raw_png_card,
            commands::save_overlay_preset,
            commands::list_overlay_presets,
            commands::load_overlay_preset,
            commands::delete_overlay_preset,
            commands::list_printers,
            commands::print_image,
            commands::enqueue_print_job,
            commands::generate_print_preview,
            commands::get_last_print_preview,
            commands::print_existing_preview_file,
            commands::enqueue_existing_print_file,
            commands::open_printer_driver_properties,
            commands::get_print_queue_snapshot,
            commands::retry_print_job,
            commands::reprint_completed_job,
            commands::cancel_pending_print_jobs,
            commands::clear_completed_print_jobs,
            commands::update_printer_pool_config,
            commands::list_printer_calibrations,
            commands::save_printer_calibration,
            commands::set_printer_tray_capacity,
            commands::refill_printer_tray,
            commands::compose_photobooth_sheet,
            commands::get_guest_delivery_status,
            commands::update_guest_delivery_config,
            commands::start_gdrive_oauth,
            commands::cancel_gdrive_oauth,
            commands::disconnect_gdrive,
            commands::ensure_event_gdrive_folder,
            commands::select_event_gdrive_folder,
            commands::replenish_gdrive_id_pool,
            commands::retry_gdrive_upload,
            commands::retry_all_gdrive_uploads,
            commands::open_live_wall_window,
            commands::close_live_wall_window,
            commands::is_live_wall_window_open,
            commands::get_live_wall_snapshot,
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
            commands::reset_live_session_runtime,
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

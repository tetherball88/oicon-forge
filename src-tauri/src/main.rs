#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use oiconforge_lib::commands::{self, AppState};

fn main() {
    tauri::Builder::default()
        .manage(AppState::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::save_config,
            commands::scan_mods,
            commands::refresh_forged_status,
            commands::pick_folder,
            commands::pick_file,
            commands::save_file_dialog,
            commands::autodetect_skeleton_for_mods,
            commands::list_body_presets,
            commands::select_scene,
            commands::save_scene_override,
            commands::render_rough_preview,
            commands::render_theme_preview,
            commands::render_custom_style_preview,
            commands::read_forged_dds,
            commands::forge_single_scene,
            commands::start_batch_forge,
            commands::get_batch_progress,
            commands::cancel_batch_forge,
            commands::export_overrides_per_pack_cmd,
            commands::export_contact_sheet,
            commands::export_custom_style_for_skse,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OIconForge");
}

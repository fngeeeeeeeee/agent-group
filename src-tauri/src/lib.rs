// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod agent;
pub mod commands;
pub mod config;
pub mod mention;
pub mod process;
pub mod prompt;
pub mod workspace;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::detect_clis,
            commands::load_config,
            commands::save_config,
            commands::run_once,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

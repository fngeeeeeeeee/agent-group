use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use tauri::Manager;

pub mod agent;
pub mod board;
pub mod commands;
pub mod config;
mod history;
mod run_log;
mod storage;
pub mod mention;
mod native;

pub fn native_hook() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    match args.next()?.to_str()? {
        "--native-hook" => {
            let Some(mut id) = args.next().and_then(|arg| arg.into_string().ok()) else { return Some(1) };
            if id == "agy" {
                let Ok(run_id) = std::env::var("AGENT_GROUP_AGY_RUN_ID") else { return Some(0) };
                id = run_id;
            }
            Some(if native::bridge::hook(&id).is_ok() { 0 } else { 1 })
        }
        "--native-focus" => {
            let pid = args.next()?.to_str()?.parse().ok()?;
            Some(i32::from(!process::focus_console(pid)))
        }
        _ => None,
    }
}
pub mod orchestrator;
pub mod process;
pub mod prompt;
pub mod workspace;

fn startup_log_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("com.agentgroup.app");
        if std::fs::create_dir_all(&dir).is_ok() {
            return dir.join("startup-error.log");
        }
    }
    std::env::temp_dir().join("agent-group-startup-error.log")
}

fn log_fatal(msg: &str) {
    eprintln!("{msg}");
    let path = startup_log_path();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{ts}] {msg}");
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
            .unwrap_or("non-string panic payload");
        log_fatal(&format!("panic at {location}: {payload}"));
        default_hook(info);
    }));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_panic_hook();

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(orchestrator::Sessions::default())
        .setup(|app| {
            if app.get_webview_window("main").is_none() {
                return Err("main window was not created".into());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::detect_clis,
            commands::agent_capabilities,
            commands::check_cli_path,
            commands::load_config,
            commands::save_config,
            commands::open_workspace,
            commands::read_board,
            commands::load_group_history,
            commands::start_chat,
            commands::retry_chat,
            commands::task_center,
            commands::retry_parallel_task,
            commands::resume_batch,
            commands::pause_chat,
            commands::resume_chat,
            commands::stop_chat,
            commands::open_native_chat,
            commands::handback_native_chat,
            commands::recover_native_chat,
            commands::end_native_failure,
            commands::run_once,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        log_fatal(&format!("error while running tauri application: {err:?}"));
        std::process::exit(1);
    }
}

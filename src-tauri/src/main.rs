// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Some(code) = agent_group_lib::native_hook() {
        std::process::exit(code);
    }
    agent_group_lib::run()
}

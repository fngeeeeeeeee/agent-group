@echo off
REM Rust lives on D:, but this process tree still carries the old RUSTUP_HOME.
set "RUSTUP_HOME=D:\rust\rustup"
set "CARGO_HOME=D:\rust\cargo"
set "PATH=D:\rust\cargo\bin;%PATH%"
call npm run tauri %*

@echo off
setlocal
cd /d "%~dp0.."
if defined CARGO_HOME set "PATH=%CARGO_HOME%\bin;%PATH%"
where cargo.exe >nul 2>&1 || set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
call npm.cmd run tauri %*
exit /b %errorlevel%

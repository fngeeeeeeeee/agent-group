use super::*;

pub(crate) fn open_terminal(spec: &CommandSpec, secret: Option<&(&str, String)>) -> Result<()> {
    #[cfg(not(windows))]
    {
        let _ = (spec, secret);
        anyhow::bail!("当前平台暂不支持从群聊打开原生终端");
    }
    #[cfg(windows)]
    {
        let mut cmd = build_command(spec);
        cmd.creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .env_remove("NO_COLOR")
            .env_remove("TERM")
            .env_remove("CI");
        if let Some((name, value)) = secret {
            cmd.env(name, value);
        }
        let mut child = cmd.spawn().context("无法打开官方终端")?;
        tauri::async_runtime::spawn(async move {
            let _ = child.wait().await;
        });
        Ok(())
    }
}

pub(crate) fn console_command(spec: &CommandSpec) -> Command {
    let mut command = build_command(spec);
    #[cfg(windows)]
    command.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .env_remove("NO_COLOR")
        .env_remove("TERM")
        .env_remove("CI");
    command
}

pub(crate) fn open_console(pid: u32) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--native-focus").arg(pid.to_string());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().context("无法切换到原生终端")?;
    tauri::async_runtime::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}

#[cfg(windows)]
pub(crate) fn focus_console(pid: u32) -> bool {
    use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    unsafe {
        if AttachConsole(pid) == 0 {
            return false;
        }
        let window = GetConsoleWindow();
        let focused = if window.is_null() {
            false
        } else {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window) != 0
        };
        FreeConsole();
        focused
    }
}

#[cfg(not(windows))]
pub(crate) fn focus_console(_pid: u32) -> bool {
    false
}

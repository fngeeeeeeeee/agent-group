use super::*;

/// npm 全局安装的 CLI 在 Windows 上是 .cmd 包装脚本，CreateProcess 不能直接执行，
/// 必须经 `cmd.exe /D /S /C ""prog" "arg"..."`。因此这些适配器一律用 stdin 传 prompt。
pub(crate) fn build_command(spec: &CommandSpec) -> Command {
    let is_shim = matches!(ext_lower(&spec.program).as_str(), "cmd" | "bat");

    let mut cmd = if is_shim {
        let mut c = Command::new("cmd.exe");
        c.arg("/D").arg("/S").arg("/C");
        #[cfg(windows)]
        c.raw_arg(command_line(spec));
        c
    } else {
        let mut c = Command::new(&spec.program);
        c.args(&spec.args);
        c
    };

    cmd.current_dir(&spec.cwd)
        .stdin(if spec.stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("CI", "1");

    for (k, v) in proxy_vars() {
        cmd.env(k, v);
    }

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    cmd
}

#[cfg(windows)]
fn command_line(spec: &CommandSpec) -> String {
    let mut parts = vec![quote_token(&spec.program.to_string_lossy())];
    for arg in &spec.args {
        parts.push(quote_token(&arg.to_string_lossy()));
    }
    // /S 会剥掉最外层的一对引号
    format!("\"{}\"", parts.join(" "))
}

#[cfg(windows)]
fn quote_token(s: &str) -> String {
    if s.is_empty() {
        return "\"\"".to_string();
    }
    let needs = s
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '(' | ')'));
    if needs {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 有些 CLI 自己发 HTTPS 请求（codex、claude），读不到 Windows 的系统代理设置。
/// 本机开了系统代理时把地址注入环境变量，让子进程也能出去。
fn proxy_vars() -> Vec<(&'static str, String)> {
    static CACHE: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            if std::env::var_os("HTTPS_PROXY").is_some()
                || std::env::var_os("https_proxy").is_some()
            {
                return Vec::new();
            }
            let Some(server) = system_proxy_server() else {
                return Vec::new();
            };
            let url = if server.starts_with("http://")
                || server.starts_with("https://")
                || server.starts_with("socks")
            {
                server
            } else {
                format!("http://{server}")
            };
            vec![
                ("HTTPS_PROXY", url.clone()),
                ("HTTP_PROXY", url.clone()),
                ("ALL_PROXY", url),
                ("NO_PROXY", "localhost,127.0.0.1".into()),
            ]
        })
        .clone()
}

#[cfg(windows)]
fn system_proxy_server() -> Option<String> {
    let enabled = reg_query("ProxyEnable")?;
    if !(enabled.contains("0x1") || enabled.trim() == "1") {
        return None;
    }
    let server = reg_query("ProxyServer")?;
    // 形如 "http=127.0.0.1:7890;https=127.0.0.1:7890"，也可能只有 "127.0.0.1:7890"
    if server.contains('=') {
        server
            .split(';')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("https") || k.eq_ignore_ascii_case("http"))
            .map(|(_, v)| v.trim().to_string())
    } else {
        Some(server.trim().to_string())
    }
}

#[cfg(windows)]
fn reg_query(value: &str) -> Option<String> {
    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            "/v",
            value,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find(|l| l.contains("REG_SZ") || l.contains("REG_DWORD"))?;
    let marker = if line.contains("REG_SZ") {
        "REG_SZ"
    } else {
        "REG_DWORD"
    };
    let idx = line.find(marker)? + marker.len();
    Some(line[idx..].trim().to_string())
}

#[cfg(not(windows))]
fn system_proxy_server() -> Option<String> {
    None
}

//! Match only known symptoms. Never echo provider output in diagnostic hints.
const MODEL: &str = "模型权限 · 检查账号支持的模型和成员模型设置，再手动验证。";
const LIMIT: &str = "额度或限流 · 检查账号用量，等待额度恢复后手动重试。";
const LOGIN: &str = "账号登录 · 在对应客户端重新登录，再验证账号和模型。";
const PERMISSION: &str = "访问权限 · 核对账号访问范围、工作目录权限和客户端审批。";
const CLIENT: &str = "客户端连接 · 检查客户端和插件，先核对原会话是否仍在执行。";
const TIMEOUT: &str = "调用超时 · 检查网络、任务进度及单次和总时长限制。";
const NETWORK: &str = "网络或服务 · 检查网络、代理与服务可用性。";
const DISK: &str = "磁盘空间 · 检查可用空间，任务结束后可在任务中心清理。";
const PATH: &str = "程序或文件路径 · 检查成员 CLI 路径和工作目录。";

pub(crate) fn hint(message: &str) -> Option<&'static str> {
    if let Some((label, _)) = message
        .strip_prefix("【诊断】")
        .and_then(|s| s.split_once(" · "))
    {
        return [
            MODEL, LIMIT, LOGIN, PERMISSION, CLIENT, TIMEOUT, NETWORK, DISK, PATH,
        ]
        .into_iter()
        .find(|s| s.split_once(" · ").is_some_and(|(key, _)| key == label));
    }
    let reason = message.split("日志：").next()?.to_ascii_lowercase();
    let has = |terms: &[&str]| {
        terms.iter().any(|s| {
            if s.bytes().all(|b| b.is_ascii_digit()) {
                reason
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| word == *s)
            } else {
                reason.contains(s)
            }
        })
    };
    Some(
        if has(&[
            "model_not_found",
            "unsupported model",
            "model is not supported",
            "is not supported when using codex",
            "model_not_supported",
            "模型覆盖",
            "模型不可用",
            "model_not_accessible",
        ]) {
            MODEL
        } else if has(&[
            "quota",
            "usage_limit_reached",
            "rate_limit",
            "rate limit",
            "too many requests",
            "429",
            "额度不足",
            "用量上限",
            "usage limit",
            "insufficient balance",
        ]) {
            LIMIT
        } else if has(&[
            "unauthorized",
            "not logged in",
            "authentication",
            "401",
            "token expired",
            "未登录",
            "登录失效",
            "登录过期",
            "invalid_grant",
        ]) {
            LOGIN
        } else if has(&[
            "permission denied",
            "access is denied",
            "forbidden",
            "403",
            "拒绝访问",
            "权限不足",
            "os error 5)",
            "read-only file system",
        ]) {
            PERMISSION
        } else if has(&[
            "连接已断开",
            "桌面插件",
            "app server",
            "原生会话",
            "harness 回合",
            "原回合",
        ]) {
            CLIENT
        } else if has(&[
            "超时",
            "时限",
            "用完本次可用时间",
            "timed out",
            "timeout",
            "deadline exceeded",
        ]) {
            TIMEOUT
        } else if has(&[
            "network",
            "dns",
            "tls",
            "connection",
            "connect error",
            "econn",
            "enotfound",
            "failed to fetch",
            "error sending request",
            "网络",
            "无法连接",
            "连接失败",
            "502",
            "503",
            "504",
        ]) {
            NETWORK
        } else if has(&["no space left", "disk full", "磁盘空间", "os error 112)"]) {
            DISK
        } else if has(&[
            "找不到",
            "文件不存在",
            "no such file",
            "not found",
            "未安装",
            "os error 2)",
            "无法启动 cli",
        ]) {
            PATH
        } else {
            return None;
        },
    )
}

pub(crate) fn describe(message: &str) -> String {
    if message.contains("【诊断】") {
        return message.to_owned();
    }
    let Some(hint) = hint(message) else {
        return message.to_owned();
    };
    format!("【诊断】{hint}\n{message}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_and_sensitive_details() {
        for (error, category) in [
            ("401 model_not_found", "模型"),
            ("403 Forbidden", "访问"),
            ("401 Unauthorized", "账号"),
            ("429 rate_limit", "额度"),
            ("TLS connection lost", "网络"),
            ("timed out", "调用"),
            ("os error 2)", "程序"),
            ("桌面插件连接已断开", "客户端"),
            ("disk full", "磁盘"),
        ] {
            let hint = hint(&format!("{error} PRIVATE")).unwrap();
            assert!(hint.starts_with(category) && !hint.contains("PRIVATE"));
        }
        assert!(hint("未知任务 1429810").is_none());
        assert!(hint("未知\n日志：D:/429.log").is_none());
    }
}

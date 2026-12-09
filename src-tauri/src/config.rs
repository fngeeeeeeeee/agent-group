//! 用户配置：成员表、限额、工作区。存放在 %APPDATA%\agent-group\config.json。

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Claude,
    Codex,
    Agy,
    Dsh,
}

impl AgentKind {
    pub fn exe_name(self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Agy => "agy",
            AgentKind::Dsh => "dsh",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::Claude => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Agy => "Antigravity",
            AgentKind::Dsh => "DeepSeek Harness",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberConfig {
    pub name: String,
    pub cli: AgentKind,
    pub is_leader: bool,
    #[serde(default)]
    pub model: Option<String>,
    /// 自动探测失败时用户手动指定的绝对路径
    #[serde(default)]
    pub cli_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Limits {
    pub max_rounds: u32,
    pub max_calls: u32,
    pub per_call_timeout_secs: u64,
    pub max_duration_secs: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rounds: 12,
            max_calls: 40,
            per_call_timeout_secs: 600,
            max_duration_secs: 7200,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub members: Vec<MemberConfig>,
    #[serde(default)]
    pub limits: Limits,
    /// 是否给 CLI 放开最高权限；默认关闭，需界面二次确认
    #[serde(default)]
    pub bypass_permissions: bool,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.workspace.is_none() {
            bail!("还没有选择工作文件夹");
        }
        let leaders = self.members.iter().filter(|m| m.is_leader).count();
        if leaders != 1 {
            bail!("必须且只能有 1 个 Leader，当前有 {leaders} 个");
        }
        if self.members.len() < 2 {
            bail!("至少要 1 个 Leader + 1 个成员");
        }
        if self.members.len() > 5 {
            bail!("最多 5 个 agent（1 Leader + 4 成员）");
        }
        for m in &self.members {
            if m.name.trim().is_empty() {
                bail!("成员名字不能为空");
            }
            if m.name.contains(char::is_whitespace) || m.name.contains('@') {
                bail!("成员名字「{}」不能包含空格或 @", m.name);
            }
        }
        for (i, m) in self.members.iter().enumerate() {
            if self.members[..i].iter().any(|o| o.name == m.name) {
                bail!("成员名字「{}」重复了", m.name);
            }
        }
        Ok(())
    }

    pub fn leader(&self) -> Option<&MemberConfig> {
        self.members.iter().find(|m| m.is_leader)
    }

    pub fn member(&self, name: &str) -> Option<&MemberConfig> {
        self.members.iter().find(|m| m.name == name)
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("agent-group").join("config.json")
}

pub fn load() -> Result<Config> {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("配置文件格式损坏：{}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config {
            limits: Limits::default(),
            ..Default::default()
        }),
        Err(e) => Err(e).with_context(|| format!("读取配置失败：{}", path.display())),
    }
}

pub fn save(cfg: &Config) -> Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(cfg)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, leader: bool) -> MemberConfig {
        MemberConfig {
            name: name.into(),
            cli: AgentKind::Claude,
            is_leader: leader,
            model: None,
            cli_path: None,
        }
    }

    fn valid() -> Config {
        Config {
            workspace: Some("C:/ws".into()),
            members: vec![member("Leader", true), member("成员A", false)],
            limits: Limits::default(),
            bypass_permissions: false,
        }
    }

    #[test]
    fn accepts_one_leader_plus_members() {
        assert!(valid().validate().is_ok());
    }

    #[test]
    fn rejects_no_leader_or_two_leaders() {
        let mut c = valid();
        c.members[0].is_leader = false;
        assert!(c.validate().is_err());

        let mut c = valid();
        c.members[1].is_leader = true;
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_duplicate_names() {
        let mut c = valid();
        c.members[1].name = "Leader".into();
        assert!(c.validate().unwrap_err().to_string().contains("重复"));
    }

    #[test]
    fn rejects_names_that_break_mention_parsing() {
        let mut c = valid();
        c.members[1].name = "成 员A".into();
        assert!(c.validate().is_err());

        let mut c = valid();
        c.members[1].name = "@成员A".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_too_many_members() {
        let mut c = valid();
        for i in 0..4 {
            c.members.push(member(&format!("m{i}"), false));
        }
        assert!(c.validate().is_err(), "6 个 agent 应超限");
    }

    #[test]
    fn roundtrips_through_json() {
        let c = valid();
        let text = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.members.len(), 2);
        assert_eq!(back.limits.max_calls, 40);
    }
}

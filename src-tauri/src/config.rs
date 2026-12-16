//! 用户配置：成员表、限额、工作区。SQLite 为主存储，旧 config.json 只在首次读取时导入。

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentKind {
    #[serde(rename = "claude")]
    Claude,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "agy")]
    Agy,
    #[serde(rename = "dsh")]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub members: Vec<MemberConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub groups: Vec<GroupConfig>,
    #[serde(default)]
    pub active_group_id: Option<String>,
    #[serde(default)]
    pub limits: Limits,
    /// 是否给 CLI 放开最高权限；默认关闭，需界面二次确认
    #[serde(default)]
    pub bypass_permissions: bool,
    #[serde(default)]
    pub native_clients: bool,
    // 旧版单群格式：只读不写，load 时迁移成 groups[0]
    #[serde(rename = "workspace", default, skip_serializing)]
    legacy_workspace: Option<String>,
    #[serde(rename = "members", default, skip_serializing)]
    legacy_members: Vec<MemberConfig>,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        for (i, g) in self.groups.iter().enumerate() {
            if g.id.trim().is_empty() {
                bail!("第 {} 个群缺少 id", i + 1);
            }
            // 刚建的群可以还没有人；有人才校验 Leader 与命名
            if g.members.is_empty() {
                continue;
            }
            let leaders = g.members.iter().filter(|m| m.is_leader).count();
            if leaders != 1 {
                bail!(
                    "群「{}」必须且只能有 1 个 Leader，当前有 {leaders} 个",
                    g.name
                );
            }
            if g.members.len() > 4 {
                bail!("群「{}」最多 4 个 agent", g.name);
            }
            for m in &g.members {
                if m.name.trim().is_empty() {
                    bail!("成员名字不能为空");
                }
                if m.name.contains(char::is_whitespace) || m.name.contains('@') {
                    bail!("成员名字「{}」不能包含空格或 @", m.name);
                }
            }
            for (i, m) in g.members.iter().enumerate() {
                if g.members[..i].iter().any(|o| o.name == m.name) {
                    bail!("群「{}」里成员名字「{}」重复了", g.name, m.name);
                }
                // 同一个 CLI 可以出现在不同群，但一个群里只能有一个
                if g.members[..i].iter().any(|o| o.cli == m.cli) {
                    bail!("群「{}」里 {} 重复了", g.name, m.cli.label());
                }
            }
        }
        Ok(())
    }

    /// 旧版只有一个隐式群，读进来包成 groups[0]，用户下次启动看到的就是它
    fn migrate_legacy(&mut self) {
        if !self.groups.is_empty() {
            return;
        }
        if self.legacy_workspace.is_none() && self.legacy_members.is_empty() {
            return;
        }
        let id = "g1".to_string();
        self.groups.push(GroupConfig {
            id: id.clone(),
            name: "群聊".into(),
            workspace: self.legacy_workspace.take(),
            members: std::mem::take(&mut self.legacy_members),
        });
        self.active_group_id = Some(id);
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("agent-group").join("config.json")
}

pub fn load() -> Result<Config> {
    load_at(&config_path())
}

fn load_at(path: &Path) -> Result<Config> {
    let mut db = crate::storage::open(&path.with_file_name("sessions"))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let settings: Option<String> = tx
        .query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get(0))
        .optional()?;
    if let Some(settings) = settings {
        let mut cfg: Config = serde_json::from_str(&settings)?;
        let mut stmt = tx.prepare("SELECT data FROM groups ORDER BY position")?;
        for row in stmt.query_map([], |row| row.get::<_, String>(0))? {
            cfg.groups.push(serde_json::from_str(&row?)?);
        }
        return Ok(cfg);
    }
    let mut cfg: Config = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("配置文件格式损坏：{}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(e).with_context(|| format!("读取配置失败：{}", path.display())),
    };
    cfg.migrate_legacy();
    store_config(&tx, &cfg)?;
    tx.commit()?;
    Ok(cfg)
}

fn store_config(tx: &Transaction<'_>, cfg: &Config) -> Result<()> {
    let mut options = cfg.clone();
    options.groups.clear();
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES(1,?1)",
        [serde_json::to_string(&options)?],
    )?;
    tx.execute("DELETE FROM groups", [])?;
    for (position, group) in cfg.groups.iter().enumerate() {
        tx.execute(
            "INSERT INTO groups VALUES(?1,?2,?3)",
            params![group.id, position as i64, serde_json::to_string(group)?],
        )?;
    }
    Ok(())
}

pub fn save(cfg: &Config) -> Result<()> {
    let mut db = crate::storage::open(&config_path().with_file_name("sessions"))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    store_config(&tx, cfg)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, cli: AgentKind, leader: bool) -> MemberConfig {
        MemberConfig {
            name: name.into(),
            cli,
            is_leader: leader,
            model: None,
            cli_path: None,
        }
    }

    fn group(name: &str, members: Vec<MemberConfig>) -> GroupConfig {
        GroupConfig {
            id: format!("g-{name}"),
            name: name.into(),
            workspace: Some("C:/ws".into()),
            members,
        }
    }

    fn valid() -> Config {
        Config {
            groups: vec![group(
                "主力群",
                vec![
                    member("Leader", AgentKind::Claude, true),
                    member("成员A", AgentKind::Codex, false),
                ],
            )],
            active_group_id: Some("g-主力群".into()),
            limits: Limits::default(),
            bypass_permissions: false,
            ..Default::default()
        }
    }

    #[test]
    fn sqlite_imports_once_and_rolls_back_duplicate_groups() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&root).unwrap();
        let path = root.join("config.json");
        let original = serde_json::to_string(&valid()).unwrap();
        std::fs::write(&path, &original).unwrap();
        let mut cfg = load_at(&path).unwrap();
        assert_eq!(cfg.groups[0].name, "主力群");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        let mut db = crate::storage::open(&root.join("sessions")).unwrap();
        cfg.groups[0].name = "更新".into();
        let tx = db.transaction().unwrap();
        store_config(&tx, &cfg).unwrap();
        tx.commit().unwrap();
        cfg.native_clients = true;
        cfg.groups.push(cfg.groups[0].clone());
        let tx = db.transaction().unwrap();
        assert!(store_config(&tx, &cfg).is_err());
        drop(tx);
        drop(db);
        let saved = load_at(&path).unwrap();
        assert_eq!(saved.groups.len(), 1);
        assert_eq!(saved.groups[0].name, "更新");
        assert!(!saved.native_clients);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn accepts_one_leader_plus_members() {
        assert!(valid().validate().is_ok());
    }

    #[test]
    fn accepts_group_with_no_members_yet() {
        let mut c = valid();
        c.groups[0].members.clear();
        assert!(c.validate().is_ok());
    }

    #[test]
    fn accepts_same_cli_in_two_groups() {
        let mut c = valid();
        c.groups.push(group(
            "小组",
            vec![
                member("Boss", AgentKind::Claude, true),
                member("小弟", AgentKind::Dsh, false),
            ],
        ));
        assert!(c.validate().is_ok());
    }

    #[test]
    fn accepts_no_groups_at_all() {
        assert!(Config::default().validate().is_ok());
    }

    #[test]
    fn rejects_no_leader_or_two_leaders() {
        let mut c = valid();
        c.groups[0].members[0].is_leader = false;
        assert!(c.validate().is_err());

        let mut c = valid();
        c.groups[0].members[1].is_leader = true;
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_duplicate_names() {
        let mut c = valid();
        c.groups[0].members[1].name = "Leader".into();
        assert!(c.validate().unwrap_err().to_string().contains("重复"));
    }

    #[test]
    fn rejects_duplicate_cli_inside_one_group() {
        let mut c = valid();
        c.groups[0].members[1].cli = AgentKind::Claude;
        assert!(c.validate().unwrap_err().to_string().contains("重复"));
    }

    #[test]
    fn rejects_names_that_break_mention_parsing() {
        let mut c = valid();
        c.groups[0].members[1].name = "成 员A".into();
        assert!(c.validate().is_err());

        let mut c = valid();
        c.groups[0].members[1].name = "@成员A".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_too_many_members() {
        let mut c = valid();
        for i in 0..4 {
            c.groups[0].members.push(member(
                &format!("m{i}"),
                [
                    AgentKind::Claude,
                    AgentKind::Codex,
                    AgentKind::Agy,
                    AgentKind::Dsh,
                ][i],
                false,
            ));
        }
        assert!(c.validate().is_err(), "5 个 agent 应超限");
    }

    #[test]
    fn roundtrips_through_json() {
        let c = valid();
        let text = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.groups.len(), 1);
        assert_eq!(back.groups[0].members.len(), 2);
        assert_eq!(back.limits.max_calls, 40);
    }

    #[test]
    fn migrates_legacy_single_group_config() {
        let text = r#"{
            "workspace": "C:/old",
            "members": [
                {"name": "Leader", "cli": "claude", "is_leader": true},
                {"name": "成员A", "cli": "codex", "is_leader": false}
            ],
            "limits": {"max_rounds": 3, "max_calls": 9, "per_call_timeout_secs": 60, "max_duration_secs": 120},
            "bypass_permissions": true
        }"#;
        let mut cfg: Config = serde_json::from_str(text).unwrap();
        cfg.migrate_legacy();

        assert_eq!(cfg.groups.len(), 1);
        assert_eq!(cfg.groups[0].id, "g1");
        assert_eq!(cfg.groups[0].name, "群聊");
        assert_eq!(cfg.groups[0].workspace.as_deref(), Some("C:/old"));
        assert_eq!(cfg.groups[0].members.len(), 2);
        assert_eq!(cfg.active_group_id.as_deref(), Some("g1"));
        assert_eq!(cfg.limits.max_calls, 9);
        assert!(cfg.bypass_permissions);
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn migration_is_a_no_op_when_groups_exist() {
        let mut c = valid();
        c.migrate_legacy();
        assert_eq!(c.groups.len(), 1);
    }

    #[test]
    fn legacy_fields_are_not_written_back() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"workspace":"C:/old","members":[]}"#).unwrap();
        cfg.migrate_legacy();
        let value: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(value.get("members").is_none(), "旧字段不该再写出");
        assert_eq!(value["groups"][0]["workspace"], "C:/old");
    }
}

//! Shared, versioned local store. No connection is shared between group writers.
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior};
use std::{path::Path, time::Duration};

pub fn open(dir: &Path) -> Result<Connection> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("agent-group.sqlite3");
    let mut db = Connection::open(&path).with_context(|| format!("无法打开 {}", path.display()))?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(version <= 1, "数据库版本 {version} 超出当前应用支持范围");
    if version == 0 {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? <= 1,
            "数据库版本不兼容"
        );
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.commit()?;
    }
    Ok(db)
}

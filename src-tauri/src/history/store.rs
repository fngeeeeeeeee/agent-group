use super::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};

fn restore(db: &Connection, gid: &str) -> Result<Option<History>> {
    let Some(raw) = db
        .query_row(
            "SELECT metadata FROM sessions WHERE group_id=?1",
            [gid],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut data: Value = serde_json::from_str(&raw)?;
    let mut tasks = Vec::new();
    for id in data["task_ids"].as_array().context("任务索引损坏")? {
        let raw: String = db.query_row(
            "SELECT data FROM tasks WHERE group_id=?1 AND id=?2",
            params![gid, id.as_str().context("任务编号损坏")?],
            |r| r.get(0),
        )?;
        tasks.push(serde_json::from_str::<ParallelTask>(&raw)?);
    }
    if let Some(raw) = db
        .query_row(
            "SELECT data FROM checkpoints WHERE group_id=?1",
            [gid],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        let checkpoint: Value = serde_json::from_str(&raw)?;
        for key in ["retry", "native_continuation", "job"] {
            data[key] = checkpoint[key].clone();
        }
    }
    let mut history: History = serde_json::from_value(data)?;
    anyhow::ensure!(
        history.group_id == gid && history.version == VERSION,
        "会话版本或群 ID 不匹配"
    );
    history.tasks = tasks;
    let mut stmt =
        db.prepare("SELECT seq,body,metadata FROM messages WHERE group_id=?1 ORDER BY seq")?;
    let mut rows = stmt.query([gid])?;
    while let Some(row) = rows.next()? {
        anyhow::ensure!(
            row.get::<_, i64>(0)? == history.messages.len() as i64,
            "消息序号不连续"
        );
        let mut value: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        value["text"] = Value::String(row.get(1)?);
        history.messages.push(serde_json::from_value(value)?);
    }
    Ok(Some(history))
}

pub(super) fn read(db: &mut Connection, path: &Path, gid: &str) -> Result<Option<History>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(history) = restore(&tx, gid)? {
        return Ok(Some(history));
    }
    let Some(history) = super::read_json(path, gid)? else {
        return Ok(None);
    };
    write(&tx, &history, 0)?;
    tx.commit()?;
    Ok(Some(history))
}

pub(super) fn save(db: &mut Connection, history: &History, saved: usize) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    write(&tx, history, saved)?;
    tx.commit()?;
    Ok(())
}

fn write(db: &Connection, h: &History, saved: usize) -> Result<()> {
    let gid = &h.group_id;
    let mut meta = serde_json::to_value(h)?;
    meta["task_ids"] = json!(h.tasks.iter().map(|t| &t.id).collect::<Vec<_>>());
    let mut checkpoint = json!({});
    for key in ["retry", "native_continuation", "job"] {
        if let Some(v) = meta.as_object_mut().unwrap().remove(key) {
            checkpoint[key] = v;
        }
    }
    db.execute("INSERT INTO sessions VALUES(?1,?2) ON CONFLICT(group_id) DO UPDATE SET metadata=excluded.metadata",
        params![gid,meta.to_string()])?;
    if h.retry.is_some() || h.native_continuation.is_some() || h.job.is_some() {
        db.execute(
            "INSERT OR REPLACE INTO checkpoints VALUES(?1,?2)",
            params![gid, checkpoint.to_string()],
        )?;
    } else {
        db.execute("DELETE FROM checkpoints WHERE group_id=?1", [gid])?;
    }
    if let Some(v) = &h.last_native {
        db.execute(
            "INSERT OR REPLACE INTO native_sessions VALUES(?1,?2,?3,?4)",
            params![gid, v.session_id, v.turn_id, serde_json::to_string(v)?],
        )?;
    }
    for (seq, m) in h.messages.iter().enumerate().skip(saved) {
        let mut fields = serde_json::to_value(m)?;
        fields.as_object_mut().unwrap().remove("text");
        db.execute(
            "INSERT INTO messages VALUES(?1,?2,?3,?4,?5,?6)",
            params![gid, seq as i64, m.ts, m.from, m.text, fields.to_string()],
        )?;
    }
    for t in h.serial.iter().chain(&h.tasks) {
        let state = serde_json::to_value(t.state)?;
        let state = state.as_str().context("任务状态无效")?;
        db.execute(
            "INSERT INTO tasks VALUES(?1,?2,?3,?4,?5) ON CONFLICT(group_id,id)
            DO UPDATE SET state=excluded.state,data=excluded.data WHERE data<>excluded.data",
            params![gid, t.id, h.run_id, state, serde_json::to_string(t)?],
        )?;
        if t.attempt > 0 && t.state != ParallelState::Queued {
            db.execute("INSERT INTO attempts VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(group_id,task_id,number)
                DO UPDATE SET state=excluded.state,detail=excluded.detail,log_path=excluded.log_path",
                params![gid,t.id,t.attempt,state,t.detail,t.log])?;
            if let Some(seq) = t.output_seq {
                db.execute(
                    "INSERT INTO outputs VALUES(?1,?2,?3,?4) ON CONFLICT(group_id,seq) DO NOTHING",
                    params![gid, seq as i64, t.id, t.attempt],
                )?;
            }
        }
    }
    Ok(())
}

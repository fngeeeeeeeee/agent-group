-- One database per application profile. Removing a group from the sidebar
-- must not cascade to the user's historical messages or recovery records.
CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS groups (
    id TEXT PRIMARY KEY, position INTEGER NOT NULL UNIQUE, data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    group_id TEXT PRIMARY KEY, metadata TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    group_id TEXT NOT NULL REFERENCES sessions(group_id),
    seq INTEGER NOT NULL, ts INTEGER NOT NULL, sender TEXT NOT NULL, body TEXT NOT NULL,
    metadata TEXT NOT NULL, PRIMARY KEY(group_id,seq)
);
CREATE TABLE IF NOT EXISTS checkpoints (
    group_id TEXT PRIMARY KEY REFERENCES sessions(group_id), data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS native_sessions (
    group_id TEXT NOT NULL REFERENCES sessions(group_id), session_id TEXT NOT NULL,
    turn_id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(group_id,session_id,turn_id)
);
CREATE TABLE IF NOT EXISTS tasks (
    group_id TEXT NOT NULL REFERENCES sessions(group_id), id TEXT NOT NULL,
    run_id TEXT NOT NULL, state TEXT NOT NULL, data TEXT NOT NULL,
    PRIMARY KEY(group_id,id)
);
CREATE TABLE IF NOT EXISTS attempts (
    group_id TEXT NOT NULL, task_id TEXT NOT NULL, number INTEGER NOT NULL,
    state TEXT NOT NULL, detail TEXT, log_path TEXT,
    PRIMARY KEY(group_id,task_id,number),
    FOREIGN KEY(group_id,task_id) REFERENCES tasks(group_id,id)
);
CREATE TABLE IF NOT EXISTS outputs (
    group_id TEXT NOT NULL, seq INTEGER NOT NULL, task_id TEXT NOT NULL,
    attempt INTEGER NOT NULL, PRIMARY KEY(group_id,seq),
    FOREIGN KEY(group_id,seq) REFERENCES messages(group_id,seq),
    FOREIGN KEY(group_id,task_id,attempt) REFERENCES attempts(group_id,task_id,number)
);
PRAGMA user_version=1;

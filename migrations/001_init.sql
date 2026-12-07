PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS nodes (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    os              TEXT NOT NULL,
    arch            TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'online',
    capabilities    TEXT NOT NULL DEFAULT '[]',
    last_seen_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workspaces (
    id              TEXT PRIMARY KEY,
    node_id         TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    root_path       TEXT NOT NULL,
    read_only       INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id              TEXT PRIMARY KEY,
    default_node_id TEXT NOT NULL DEFAULT 'local',
    workspace_id    TEXT REFERENCES workspaces(id),
    title           TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS jobs (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id),
    node_id         TEXT NOT NULL,
    command         TEXT NOT NULL,
    cwd             TEXT NOT NULL,
    status          TEXT NOT NULL,
    exit_code       INTEGER,
    output_tail     TEXT NOT NULL DEFAULT '',
    artifact_id     TEXT,
    started_at      INTEGER NOT NULL,
    finished_at     INTEGER
);

CREATE TABLE IF NOT EXISTS tool_events (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id),
    node_id         TEXT NOT NULL,
    tool_name       TEXT NOT NULL,
    risk_level      TEXT NOT NULL,
    args_json       TEXT NOT NULL,
    result_summary  TEXT,
    artifact_id     TEXT,
    status          TEXT NOT NULL,
    duration_ms     INTEGER,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS artifacts (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL,
    kind            TEXT NOT NULL,
    mime_type       TEXT NOT NULL DEFAULT 'text/plain',
    byte_size       INTEGER NOT NULL,
    content_blob    BLOB NOT NULL,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS approvals (
    id              TEXT PRIMARY KEY,
    event_id        TEXT NOT NULL REFERENCES tool_events(id),
    session_id      TEXT NOT NULL,
    node_id         TEXT NOT NULL,
    reason          TEXT NOT NULL,
    decision        TEXT NOT NULL DEFAULT 'pending',
    decided_note    TEXT,
    created_at      INTEGER NOT NULL,
    decided_at      INTEGER
);

CREATE INDEX IF NOT EXISTS idx_events_session ON tool_events(session_id, created_at);
CREATE INDEX IF NOT EXISTS idx_jobs_session   ON jobs(session_id, status);
CREATE INDEX IF NOT EXISTS idx_approvals_pend ON approvals(decision, created_at);

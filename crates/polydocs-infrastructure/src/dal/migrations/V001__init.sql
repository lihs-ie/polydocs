CREATE TABLE IF NOT EXISTS libraries (
    name                   TEXT    NOT NULL,
    repo                   TEXT    NOT NULL,
    branch                 TEXT    NOT NULL DEFAULT 'main',
    docs_path              TEXT    NOT NULL DEFAULT 'docs',
    base_url               TEXT    NOT NULL DEFAULT '',
    last_synced_sha        TEXT,
    last_synced_at         TEXT,
    staleness_fresh_days   INTEGER NOT NULL DEFAULT 30,
    staleness_recent_days  INTEGER NOT NULL DEFAULT 180,
    staleness_stale_days   INTEGER NOT NULL DEFAULT 365,
    PRIMARY KEY (name)
) STRICT;

CREATE TABLE IF NOT EXISTS documents (
    id                  INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    library             TEXT    NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    path                TEXT    NOT NULL,
    chunk_index         INTEGER NOT NULL,
    title               TEXT    NOT NULL DEFAULT '',
    content             TEXT    NOT NULL,
    url                 TEXT    NOT NULL DEFAULT '',
    line_start          INTEGER NOT NULL DEFAULT 0,
    line_end            INTEGER NOT NULL DEFAULT 0,
    last_updated        TEXT    NOT NULL,
    function_signatures TEXT,
    CONSTRAINT uq_documents_chunk UNIQUE (library, path, chunk_index)
) STRICT;

CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts
USING fts5(
    title,
    content,
    library UNINDEXED,
    doc_id  UNINDEXED,
    content='documents',
    content_rowid='id'
);

CREATE VIRTUAL TABLE IF NOT EXISTS documents_vec
USING vec0(
    doc_id    INTEGER PRIMARY KEY,
    embedding FLOAT[384]
);

CREATE TABLE IF NOT EXISTS blame_cache (
    library    TEXT NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    file_path  TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    blame_json TEXT NOT NULL,
    cached_at  TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (library, file_path, commit_sha)
) STRICT;

CREATE TABLE IF NOT EXISTS metrics_events (
    id         INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    event_type TEXT    NOT NULL,
    library    TEXT,
    latency_ms INTEGER,
    status     TEXT    NOT NULL DEFAULT 'success',
    error_kind TEXT,
    detail     TEXT,
    timestamp  TEXT    NOT NULL DEFAULT (datetime('now'))
) STRICT;

CREATE INDEX IF NOT EXISTS idx_documents_library
ON documents (library);

CREATE INDEX IF NOT EXISTS idx_documents_library_staleness
ON documents (library, last_updated);

CREATE INDEX IF NOT EXISTS idx_libraries_last_synced_sha
ON libraries (name, last_synced_sha);

CREATE INDEX IF NOT EXISTS idx_metrics_events_timestamp
ON metrics_events (timestamp);

CREATE INDEX IF NOT EXISTS idx_metrics_events_event_type
ON metrics_events (event_type, timestamp);

CREATE TRIGGER IF NOT EXISTS documents_ai
AFTER INSERT ON documents
BEGIN
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_ad
AFTER DELETE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_au
AFTER UPDATE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;

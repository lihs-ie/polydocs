DROP INDEX IF EXISTS idx_metrics_events_timestamp;
DROP INDEX IF EXISTS idx_metrics_events_event_type;

CREATE TABLE metrics_events_v002 (
    id         INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    event_type TEXT    NOT NULL CHECK (
        event_type IN ('search', 'index', 'sync', 'error', 'auth', 'trust')
    ),
    library    TEXT,
    latency_ms INTEGER,
    status     TEXT    NOT NULL DEFAULT 'success',
    error_kind TEXT,
    detail     TEXT,
    timestamp  TEXT    NOT NULL DEFAULT (datetime('now'))
) STRICT;

INSERT INTO metrics_events_v002 (
    id,
    event_type,
    library,
    latency_ms,
    status,
    error_kind,
    detail,
    timestamp
)
SELECT
    id,
    CASE
        WHEN event_type IN ('search', 'index', 'sync', 'error', 'auth', 'trust')
            THEN event_type
        ELSE 'error'
    END,
    library,
    latency_ms,
    status,
    error_kind,
    detail,
    timestamp
FROM metrics_events;

DROP TABLE metrics_events;
ALTER TABLE metrics_events_v002 RENAME TO metrics_events;

CREATE INDEX IF NOT EXISTS idx_metrics_events_timestamp
ON metrics_events (timestamp);

CREATE INDEX IF NOT EXISTS idx_metrics_events_event_type
ON metrics_events (event_type, timestamp);

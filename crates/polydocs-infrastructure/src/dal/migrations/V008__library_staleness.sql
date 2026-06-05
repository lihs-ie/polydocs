-- Remote-freshness tracking for the `polydocs outdated` command.
--
-- These columns are populated by an explicit, user-triggered remote check
-- (origin HEAD vs the indexed `last_synced_sha`) and read back by the offline
-- search / read / list paths, so `is_latest` and `commits_behind` are honest
-- without any network access on the read side.
ALTER TABLE libraries ADD COLUMN commits_behind INTEGER NOT NULL DEFAULT 0;
ALTER TABLE libraries ADD COLUMN origin_head_sha TEXT;
ALTER TABLE libraries ADD COLUMN checked_at TEXT;

-- Backfill: an already-synced library was, at its last sync, at the remote
-- HEAD it recorded. Seed `origin_head_sha` from `last_synced_sha` so existing
-- rows read as up to date (is_latest = true, commits_behind = 0) until the
-- next `polydocs outdated` observes the remote advancing.
UPDATE libraries SET origin_head_sha = last_synced_sha WHERE last_synced_sha IS NOT NULL;

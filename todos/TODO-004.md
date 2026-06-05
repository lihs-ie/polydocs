# TODO-004: SQLite DB ファイルパス解決とマイグレーション基盤

**タイトル**: XDG Base Directory 準拠の DB パス解決と rusqlite_migration による schema versioning を実装する

**Why**: 全 infrastructure crate が SQLite を利用するため、DB 接続・PRAGMA 設定・migration を最初に共通基盤として確立する必要がある。後から変えると DAL 全体に影響する。

**関連仕様書 ref**: DB-設計書 §2.1 (XDG_DATA_HOME/polydocs/polydocs.db) / §2.3 (パス決定ロジック) / §8 (PRAGMA: WAL + NORMAL + busy_timeout=5000 + foreign_keys=ON) / §9 (rusqlite_migration) / ADR-003

**DoD**:
- `$POLYDOCS_DB_PATH` → `$XDG_DATA_HOME/polydocs/polydocs.db` → `~/.local/share/polydocs/polydocs.db` の優先順でパス決定されること
- `rusqlite_migration` による schema_version 管理 (migration 1: 全 6 テーブル DDL) が実行されること
- `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;` が接続時に設定されること
- `cargo test` の DB テストが `tempfile::tempdir()` で isolated DB を使い、並列実行できること

**依存 TODO**: TODO-001

**見積感**: M

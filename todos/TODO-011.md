# TODO-011: SQLite 6 テーブル DDL とトリガー実装

**タイトル**: `polydocs-infrastructure` (dal/ mod) に 6 テーブルの DDL・INDEX・FTS5 トリガーを rusqlite_migration で実装する

**Why**: 全 DAL impl の土台。DDL が確定していないと SqliteDocStore / SqliteVecStore の実装が始められない。FTS5 external content table + trigger による `documents` と `documents_fts` の自動同期はデータ整合性の要。

**関連仕様書 ref**: DB-設計書 §3〜§6 (6 テーブル DDL) / SD-005 §8 (INDEX 設計) / system-design.md §8 (FTS5 trigger 定義) / ADR-003 (sqlite-vec =0.1.9 厳格 pin)

**DoD**:
- `libraries` / `documents` / `documents_fts` / `documents_vec` / `blame_cache` / `metrics_events` の 6 テーブル DDL が `rusqlite_migration` **V001** migration として実装されること
- **V002** migration (`V002__metrics_event_type_expand.sql`): `metrics_events.event_type` に `auth` / `trust` 値を追加 (SEC-003 / database-design.md §9.3)
- 各テーブルが STRICT table として定義されていること
- `documents` の `UNIQUE(library, path, chunk_index)` 制約と `INDEX(library)` が定義されること
- `documents_ai` / `documents_au` / `documents_ad` の 3 trigger が documents_fts を自動同期すること
- `blame_cache` の PK が `(library, file_path, commit_sha)` の複合 PK であること
- `metrics_events` に `INDEX(timestamp)` が定義されること
- sqlite-vec `=0.1.9` が workspace root で厳格 pin され、`polydocs-infrastructure/Cargo.toml` が workspace dependency を参照していること
- `rusqlite = "0.39"` (`bundled` feature) が workspace root で明示 pin され、`polydocs-infrastructure/Cargo.toml` が workspace dependency を参照していること (HIGH-8 / system-design.md §4.3 SoT)
- `cargo test` の統合テストで tempfile DB に対して全テーブルが正常作成されること

**依存 TODO**: TODO-004

**見積感**: M

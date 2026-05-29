# TODO-014: SqliteWriter 実装 (`Writer` trait impl) と UoW 統合

**タイトル**: `Writer` trait の `SqliteWriter` と `UnitOfWork` trait の `SqliteUnitOfWork` を実装する

**Why**: AddLibrary / SyncLibrary の indexing pipeline の最終ステージ。`write_documents` が documents / documents_fts (trigger 経由) / documents_vec を 1 transaction にまとめる責務を持つ。`UnitOfWork` は Use Case がトランザクション境界を管理する抽象 (use-case.md §6.1)。

**関連仕様書 ref**: domain.md §9.2 `Writer` (DD-057) / `UnitOfWork` (DD-060) / use-case.md §6 トランザクション境界 / infrastructure.md §5 / system-design.md §8 (FTS5/sqlite-vec 同期戦略) / REQ-NF-011 (crash 時ロールバック保証)

**DoD**:
- `SqliteWriter::write_documents` が `documents` / `documents_fts` (trigger 経由) / `documents_vec` への書き込みを 1 DEFERRED transaction にまとめること
- `documents_fts` への直接 INSERT は禁止。FTS5 trigger (`documents_ai` / `documents_au` / `documents_ad`) 経由のみで同期すること (database-design.md §6.3 / system-design.md §8)
- `SqliteWriter::delete_documents_by_path` が実装されること
- `SqliteUnitOfWork::execute` が GAT + HRTB の `UnitOfWork` trait を impl し、内部エラー時に ROLLBACK されること
- `cargo test` の統合テストで transaction rollback シナリオが検証されること

**依存 TODO**: TODO-012 / TODO-013

**見積感**: M

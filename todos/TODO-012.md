# TODO-012: SqliteDocStore 実装 (`DocStore` trait impl)

**タイトル**: `polydocs-infrastructure` (dal/ mod) に `DocStore` trait の SQLite 実装 `SqliteDocStore` を作成する

**Why**: `SearchUseCase` / `AddLibraryUseCase` / `SyncLibraryUseCase` など全主要 Use Case が `DocStore` に依存する。FTS5 BM25 検索の実装と `DocStoreError::Fts5SyntaxError` ハンドリングは REQ-NF-030 (CLI エラー透過防止) の前提。

**関連仕様書 ref**: domain.md §9.2 `DocStore` trait (DD-051) / infrastructure.md §3 `SqliteDocStore` / DB-設計書 §3〜§6 / SD-005 (FTS5 BM25)

**DoD**:
- `upsert_document` / `fts5_search` / `fetch_documents` / `delete_by_path` / `get_library` / `upsert_library` / `list_libraries` / `delete_library` / `get_blame_entry` / `upsert_blame_entry` / `gc_blame_cache` の全メソッドが実装されること
- `fts5_search` が記号含む query (例: `Bun.serve`、`:>`) で `Fts5SyntaxError` を返し、呼び出し元 (SearchUseCase) が tokenize して再試行できること
- `cargo test` の統合テストで tempfile DB を用いた全メソッドの正常系・異常系が通ること

**依存 TODO**: TODO-011

**見積感**: L

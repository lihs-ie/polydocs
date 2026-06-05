# TODO-013: SqliteVecStore 実装 (`VectorStore` trait impl)

**タイトル**: `polydocs-infrastructure` (dal/ mod) に `VectorStore` trait の sqlite-vec 実装 `SqliteVecStore` を作成する

**Why**: Hybrid 検索の vector 側を担う。sqlite-vec は stable pin (=0.1.9) でも pre-v1.0 の API 変更リスクがあるため (ADR-003)、DAL trait で完全に隠蔽して Application / Domain コードから concrete 依存を排除する設計が必須。

**関連仕様書 ref**: domain.md §9.2 `VectorStore` trait (DD-050) / ADR-003 / SD-005 / system-design.md §4.4 DAL 抽象レイヤー / system-design.md §8 (documents_vec の Writer stage 明示書き込み方針)

**DoD**:
- `upsert` / `search` / `delete` / `delete_by_library` の全メソッドが実装されること
- sqlite-vec が利用不可な環境で `VectorStoreError::Unavailable` が返ること
- connection open 時に `CREATE VIRTUAL TABLE temp._vec_health_check USING vec0(val FLOAT[1])` + DROP で sqlite-vec availability を health check すること
- dim mismatch 時に `VectorStoreError::DimensionMismatch` が返ること
- `cargo test` の統合テストで tempfile DB を用いた vector upsert / search が通ること

**依存 TODO**: TODO-011

**見積感**: M

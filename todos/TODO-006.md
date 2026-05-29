# TODO-006: Entity 実装 (Library / Document / Chunk / BlameEntry / Preset)

**タイトル**: 4 集約根と Chunk 子エンティティの Rust struct を定義し不変条件を整備する

**Why**: Entity は Domain 層の中心的なデータ構造。Use Case・ドメインサービス・Infrastructure の全レイヤーがこれを参照する。早期に確定することで後工程の型エラーを防ぐ。

**関連仕様書 ref**: domain.md §4 集約設計 (AGG-001〜AGG-004) / §5 エンティティ (DD-010〜DD-014) / §5.1 Rust 定義

**DoD**:
- `Library` (AGG-001) / `Document` (AGG-002) / `Chunk` (AGG-002 子) / `BlameEntry` (AGG-003) / `Preset` (AGG-004) の Rust struct が実装されること
- Entity は infallible `new` (smart constructor は Value Object のみ)
- `Library::update_synced_sha` メソッドが実装されること
- CLAUDE.md のフィールド命名規則 (`identifier` / 他 entity 参照は entity 名のみ) に従うこと
- `cargo test` でユニットテストが通ること

**依存 TODO**: TODO-005

**見積感**: S

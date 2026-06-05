# TODO-007: Domain trait ポート全件定義 (polydocs-domain/src/port)

**タイトル**: `polydocs-domain` に 11 trait (DD-050〜DD-060) と per-trait error enum を定義する

**Why**: ADR-001 の Interface Ownership Rule に従い、全 trait は Domain が所有する必要がある。これが存在しないと Infrastructure crate が impl 先を持てず、DIP の恩恵 (mock DI によるテスト容易性・backend 差し替え) が得られない。

**関連仕様書 ref**: domain.md §9 trait 定義 (DD-050〜DD-060) / ADR-001 / ADR-003 (VectorStore trait 隠蔽)

**DoD**:
- `VectorStore` (DD-050) / `DocStore` (DD-051) / `Cloner` (DD-052) / `Parser` / `ParserRegistry` (DD-053/054) / `Chunker` (DD-055) / `Embedder` (DD-056) / `Writer` (DD-057) / `GitClient` (DD-058) / `PresetRegistry` (DD-059) / `UnitOfWork` (DD-060) の 11 trait が `polydocs-domain/src/port/mod.rs` に定義されること
- 各 trait に `thiserror 2.0` を用いた per-trait error enum (VectorStoreError / DocStoreError / ClonerError 等) が定義されること
- `UnitOfWork` は GAT (`type Repositories<'a>`) + HRTB (`for<'a>`) を使用した定義であること
- `polydocs-domain/Cargo.toml` に他の `polydocs-*` crate が含まれていないこと (DIP check)
- `UnitOfWork` 以外の 10 trait に `#[cfg_attr(feature = "mock", mockall::automock)]` 注釈が付与され、`UnitOfWork` は GAT/HRTB + boxed closure を維持した手書き `MockUnitOfWork` を `mock` feature で公開すること (test-spec §5.1 / §5.3)
- `cargo build -p polydocs-domain` が通ること

**依存 TODO**: TODO-006

**見積感**: M

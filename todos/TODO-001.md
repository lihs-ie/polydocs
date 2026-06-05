# TODO-001: Cargo workspace 初期セットアップ

**タイトル**: 4 crate Rust workspace の骨格を作成し開発環境を整備する

**Why**: 実装の出発点となる workspace 構造なしには何も実装できない。4 crate の依存方向 (Infrastructure → Domain 一方向) を Cargo.toml で正しく定義することで、ADR-001 (DIP) の機械的な強制を workspace 構成レベルで実現する。

**関連仕様書 ref**: SD-001〜SD-013 (§4.2 crate 一覧) / ADR-001 §決定 / REQ-NF-040 (Rust 1.75+, Edition 2021)

**DoD**:
- `workspace/Cargo.toml` に 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`) が列挙されていること
- `rust-toolchain.toml` が Rust 1.75 以上を指定していること
- `cargo build --workspace` が通ること (全 crate が `lib.rs` を持つ。`polydocs-presentation` は追加で `[[bin]]` × 2 を `src/cli/main.rs` + `src/mcp/main.rs` で宣言)
- `grep '^polydocs-' crates/polydocs-domain/Cargo.toml` が空行のみを返すこと (DIP チェック CI)
- `polydocs-domain/Cargo.toml` に `[features] mock = ["dep:mockall"]` が定義されていること (test-spec §5.1)
- `polydocs-use-case/Cargo.toml` の `[dev-dependencies]` に `polydocs-domain = { path = "../polydocs-domain", features = ["mock"] }` が追加されていること (test-spec §5.1)

**依存 TODO**: なし

**見積感**: S

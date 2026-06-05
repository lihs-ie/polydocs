# TODO-003: GitHub Actions PR CI matrix 初期構成

**タイトル**: PR CI (5 platform × stable) と nightly cron (fmt / clippy / test / coverage gate 80%) を設定する

**Why**: コントリビューターが安心して PR を送れる CI 環境を早期に整備することで、その後の TDD サイクルが CI で常に保護された状態で進む。coverage gate 80% は TST-020〜TST-022 の受入条件。

**関連仕様書 ref**: 08-infrastructure-design §3.1 INF-001 / REQ-NF-040 / REQ-NF-042 (macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64) / TST §2.2

**DoD**:
- `.github/workflows/ci.yml` が macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64 の 5 matrix で `cargo test --all` を実行すること
- `cargo-llvm-cov` による coverage が 80% 未満の場合に PR が block されること
- `cargo fmt --all --check` と `cargo clippy --all-targets -- -D warnings` が CI で実行されること
- `grep '^polydocs-' crates/polydocs-domain/Cargo.toml` DIP チェックが CI に含まれること

**依存 TODO**: TODO-001 / TODO-002

**見積感**: M

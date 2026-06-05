# TODO-002: pkfire (Taskfile.pkl) セットアップ

**タイトル**: pkfire で開発タスク (fmt / lint / test / build / eval) を管理する

**Why**: CLAUDE.md の指針に従い pkfire を第一候補とする。開発者が `pkf run test` 一発でフォーマット・lint・テストを通せる環境を整備することで、pre-commit verification (git-workflow.md §Pre-Commit Verification) の摩擦をゼロにする。

**関連仕様書 ref**: CLAUDE.md §ツール / REQ-NF-040 (cargo fmt / clippy / test)

**DoD**:
- `Taskfile.pkl` に `fmt` / `lint` / `test` / `build` / `eval` タスクが定義されていること
- `pkf run lint` が `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings` を実行すること
- `pkf run test` が `cargo test --all` を実行すること

**依存 TODO**: TODO-001

**見積感**: S

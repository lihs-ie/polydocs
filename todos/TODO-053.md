# TODO-053: polydocs auth subcommand + OS keychain (keyring crate) 統合

**タイトル**: `polydocs-presentation` (cli/ mod) に auth subcommand + OS キーチェーン (keyring crate) 統合を実装する

**Why**: [HIGH-3] api-spec §4.13 API-021 / security-design.md §4 SEC-004〜006 / REQ-NF-022 (Must)。GitHub token をプレーンテキストで設定ファイルに保存することなく OS 鍵ストア (macOS Keychain / Linux secret-tool / Windows DPAPI) に安全に保存・取得する。`GITHUB_TOKEN` 環境変数 fallback も維持する。

**関連仕様書 ref**: api-spec §4.13 API-021 `auth login/logout/status` / security-design.md §4 SEC-004 (keyring crate) / SEC-005 / SEC-006 / REQ-NF-022 (GITHUB_TOKEN は OS keychain または env var のみ)

**DoD**:
- `polydocs-presentation/Cargo.toml` に `keyring = "X.Y"` を追加すること (security-design.md SEC-005 参照、version は crates.io 最新 stable)
- `polydocs auth login` が GitHub token を対話入力し OS 鍵ストア (`keyring` crate) に保存すること
- `polydocs auth logout` が OS 鍵ストアから token を削除すること
- `polydocs auth status` が token の有無と取得元 (keychain / env) を表示すること
- token 取得優先順: OS keychain → `GITHUB_TOKEN` 環境変数の順で fallback すること
- `GITHUB_TOKEN` が設定ファイル (`~/.config/polydocs/config.toml`) にプレーンテキストで保存される API を提供しないこと (SEC-006)
- `cargo test` で unit test が通ること

**依存 TODO**: TODO-001

**見積感**: S

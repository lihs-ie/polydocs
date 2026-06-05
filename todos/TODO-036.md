# TODO-036: security テスト (subprocess argument injection / allowlist / token 管理)

**タイトル**: subprocess 引数 injection 防止・allowlist 境界・GITHUB_TOKEN 管理のセキュリティテストを実装する

**Why**: REQ-NF-020 (allowlist 外 URL の承認必須) / REQ-NF-022 (GitHub token をプレーンテキスト保存しない) のテスト。subprocess は `std::process::Command` 配列引数で呼ぶことで shell injection を防ぐ設計 (security-design.md §subprocess 引数 escape)。

**関連仕様書 ref**: security-design.md §4 (GitHub token 管理: keyring crate + env fallback / SEC-ID 設計判断 #14) / SD-011 / REQ-NF-020 / REQ-NF-022

**DoD**:
- allowlist 外 URL を `polydocs add --url` で指定した際に interactive 確認が表示されること
- `--ci` フラグ + allowlist 外 URL で非ゼロ exit code が返ること
- `GITHUB_TOKEN` が設定ファイルにプレーンテキストで保存されないこと
- subprocess (asciidoctor 等) に渡す引数が配列形式で渡されていること (shell injection 防止)

**依存 TODO**: TODO-027

**見積感**: M

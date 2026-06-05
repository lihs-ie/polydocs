# TODO-028: polydocs-presentation 11 subcommand 実装 (clap 4.6 derive)

**タイトル**: clap 4.6 derive を用いて **11 subcommand** (`add` / `remove` / `list` / `search` / `sync` / `setup` / `metrics` / `preset-validate` / `eval` / `trust` / **`auth`**) と `serve` を `polydocs-presentation` (cli/ mod) に実装する

**Why**: ユーザーが直接触れるインターフェース。各コマンドが対応する Use Case を呼び出し、エラーを use-case.md §9.2 の exit code に変換する。REQ-NF-030 (エラーメッセージ 3 行以内) と REQ-NF-032 (5 ステップ以内の初回 search) の達成に直結する。

**関連仕様書 ref**: system-design.md §6.1 CLI コマンド一覧 / use-case.md §9.2 exit code 変換テーブル (SoT) / api-spec §4.13 API-021 `auth login/logout/status` / REQ-NF-030 / REQ-NF-031 (MCP 設定自動生成) / REQ-NF-032

**DoD**:
- 全 **11 subcommand** と `serve` が clap derive で `polydocs-presentation/src/cli/` に定義され、`polydocs help <subcommand>` が動作すること
- 各コマンドが対応 Use Case を呼び出し、**use-case.md §9.2 を SoT** として exit code に変換すること: `1=NotFound` / `2=Clone系(network/auth)` / `3=UntrustedOrigin` / `4=Offline` / `5=Internal/Transaction` / `64=ConfigError`
- `polydocs list` の出力フォーマットが system-design.md §6.2 の表形式と一致すること
- `polydocs search` の出力フォーマットが system-design.md §6.2 の例と一致すること
- `polydocs help` に「手動 DB バックアップは `sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>` を実行してください」の案内を含めること (v1 は手動案内のみ。自動 backup は TODO-055 v1.1+)
- `cargo test` で CLI argument parsing の unit test が通ること

**依存 TODO**: TODO-027 / TODO-053

**見積感**: M

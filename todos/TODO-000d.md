# TODO-000d: [spec sync] system-design.md §4.2 / §6.1 を 11 subcommand + 4 エディタに同期する

**タイトル**: system-design.md §4.2 (polydocs-presentation 説明) と §6.1 (CLI コマンド一覧 + setup --editor 値域) を api-spec・TODO-027/028 と整合させる

**Why**: [HIGH-C] system-design.md §6.1 (L265) の `--editor {claude-code|cursor|cline}` で codex が欠落している (api-spec §4.7 は 4 エディタに更新済、TODO-027 は 4 エディタ要求)。system-design.md §6.1 (L256-270) と §4.2 (L176) が 10 subcommand のまま `polydocs auth` が未追加 (api-spec §1 は「11 + serve」、TODO-028 は 11 subcommand 要求)。さらに §6.1 L264 の `polydocs sync --schedule` を `--experimental-schedule` (Experimental 宣言付き) に修正する必要がある (TODO-025 と整合)。

**関連仕様書 ref**: system-design.md §4.2 (L176) / §6.1 (L256-270, L264, L265) / api-spec §1 (11 subcommand + serve) / api-spec §4.6 (--experimental-schedule) / api-spec §4.7 (4 エディタ: claude-code/cursor/cline/codex) / TODO-025 DoD / TODO-027 DoD / TODO-028 DoD

**DoD**:
- system-design.md §4.2 (polydocs-presentation 説明) が「11 subcommand + serve」に修正されていること (`auth` 追加)
- system-design.md §6.1 の CLI コマンド一覧に `polydocs auth login/logout/status` が追加されていること
- system-design.md §6.1 の `setup --editor` 値域が `{claude-code|cursor|cline|codex}` (4 エディタ) に修正されていること
- system-design.md §6.1 L264 の `polydocs sync --schedule '<crontab>'` が `polydocs sync --experimental-schedule '<crontab>'` (Experimental 宣言付きコメント) に修正されていること

**依存 TODO**: なし

**見積感**: XS

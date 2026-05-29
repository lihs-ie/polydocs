# TODO-039: README と MCP 設定ガイド (README.md + man page)

**タイトル**: OSS 公開用 README.md (インストール手順 / 5 ステップガイド / MCP 設定) と man page を作成する

**Why**: REQ-NF-032 (5 ステップ以内の初回 search) を README に記載することで新規ユーザーの onboarding 摩擦をゼロにする。man page は GitHub Release に同梱 (system-design.md §10.5)。

**関連仕様書 ref**: REQ-NF-031 (MCP 設定自動生成) / REQ-NF-032 (5 ステップ: brew install → add → setup → editor restart → search 確認) / system-design.md §10.5 (man polydocs man page 同梱)

**DoD**:
- README.md に 5 ステップの初回 search 手順が記載されること
- Claude Code / Cursor / Cline / **Codex** の 4 エディタ向けの MCP 設定方法が記載されること (TODO-027 SetupEditorUseCase の 4 エディタ拡張との整合)
- `man polydocs` 用の gzip man page が GitHub Release に同梱されること

**依存 TODO**: TODO-037

**見積感**: S

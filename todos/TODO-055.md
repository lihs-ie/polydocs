# TODO-055 (v1.1+): DB backup/recovery 実装 (`rusqlite::backup::Backup` API)

**タイトル**: `rusqlite::backup::Backup` API を用いたオンライン DB バックアップ機能を実装する

**Why**: [LOW-6] database-design.md §10 に `rusqlite::backup::Backup` API による backup 設計が記載されている。v1 は手動 `sqlite3 .backup` 案内のみとし、本実装は v1.1 以降。

**関連仕様書 ref**: database-design.md §10 (backup/recovery 設計)

**DoD (v1.1+ で定義)**:
- `polydocs backup <dest>` コマンドが `rusqlite::backup::Backup` API を用いてオンラインバックアップを実行すること
- v1 の `polydocs help` には「手動バックアップは `sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>` を使用してください」の案内のみ記載すること (TODO-028 DoD 注記として既に含む)

**依存 TODO**: TODO-029

**見積感**: S

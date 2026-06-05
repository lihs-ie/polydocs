# TODO-047 (v1.1+): multi-version 横断検索 (UC-006 / REQ-007)

**タイトル**: 同一 library の複数 version (例: nextjs-14 / nextjs-15) を DB 上で独立管理し `both-match` / `only-A` / `only-B` / `modified` の 4 分類タグで横断検索する

**Why**: REQ-007 (Should) は実装優先度が v1.1 以降。既存 index 構造 (`UNIQUE(library, path, chunk_index)`) は version タグ付きで拡張可能な設計だが、v1 では UX 設計を確定させてから実装する。

**関連仕様書 ref**: REQ-007 / SD-007 / UC-006 / system-design.md §SD-007 (4 分類: both-match/only-A/only-B/modified, Levenshtein 距離 > 0 を modified と判定)

**DoD (v1.1+ で定義)**:
- `polydocs add nextjs --version 14` と `--version 15` が独立して index できること
- `search --versions=all` で両 version の chunk が version タグ付きで返されること
- Levenshtein 距離 > 0 を `modified` と判定する差分タグが付与されること

**依存 TODO**: TODO-025

**見積感**: L

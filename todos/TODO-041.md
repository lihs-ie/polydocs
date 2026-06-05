# TODO-041 (v1.1+): tree-sitter 残り 4 言語 (Python / JavaScript / Go / Haskell)

**タイトル**: `function_signatures` 抽出対象を Python / JavaScript / Go / Haskell に拡張する

**Why**: REQ-008 の仕様では 6 言語対応だが、v1 scope cut で Rust + TypeScript の 2 言語のみ実装。残り 4 言語 (Haskell は `tree-sitter-haskell 0.23.1`) を追加することで Haskell エコシステム (servant 等) の引数シグネチャが参照可能になる。

**関連仕様書 ref**: REQ-008 (6 言語: Python/TypeScript/JavaScript/Rust/Go/Haskell) / SD-008 / system-design.md §4.3 (tree-sitter 0.26, tree-sitter-haskell 0.23.1) / REQ §9.1 (Kotlin/Swift/Java/C++/Ruby は v2 以降)

**DoD (v1.1+ で定義)**:
- `python` / `javascript` / `go` / `haskell` の言語タグに対して tree-sitter で関数定義シグネチャが抽出されること
- tree-sitter-haskell 0.23.1 を用いた Haskell 対応が含まれること

**依存 TODO**: TODO-031

**見積感**: M

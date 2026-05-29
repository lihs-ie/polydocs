# TODO-031: citation metadata 自動付与 (tree-sitter Rust + TypeScript — v1 scope)

**タイトル**: fenced code block から tree-sitter 0.26 で Rust / TypeScript の関数シグネチャを抽出し `function_signatures` に付与する

**Why**: REQ-008 の citation metadata 要件。agent が関数定義を直接参照できることで hallucination 低減に寄与する。v1 scope cut に従い Rust + TypeScript の 2 言語のみ実装 (残り 4 言語は TODO-041)。

**関連仕様書 ref**: SD-008 / REQ-008 / system-design.md §4.3 (tree-sitter 0.26) / REQ §9.1 制約条件 (v1: Rust + TypeScript 2 言語) / TODO.md L11 v1 scope cut #1

**DoD**:
- fenced code block の言語タグが `rust` または `typescript` の場合に tree-sitter で関数定義シグネチャを抽出し `function_signatures: Vec<FunctionSignature>` に格納されること
- それ以外の言語タグまたはタグなしの場合は `function_signatures` が空 Vec であること
- `cargo test` のユニットテストが Rust / TypeScript の代表的な関数定義で pass すること

**依存 TODO**: TODO-026

**見積感**: M

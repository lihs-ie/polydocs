# TODO-019: LhsParser 実装 (`Parser` trait impl — 自作 Bird-track + LaTeX scanner)

**タイトル**: `polydocs-infrastructure` (parsers/ mod) に Literate Haskell の Bird-track (`> ` 行) と LaTeX (`\begin{code}`) 両形式をサポートする `.lhs` パーサーを実装する

**Why**: Haskell エコシステム (servant / Yesod / persistent docs) は `.lhs` が多用される。library-docs が対応不可で gap を起こしていた形式。v1 scope に含まれる 3 形式のうちの 1 つ。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait / SD-001 / REQ-001 (Bird-track + LaTeX 両形式) / system-design.md §4.3 (LHS parser: 自作)

**DoD**:
- `LhsParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- Bird-track 形式 (`> ` 行) と LaTeX 形式 (`\begin{code}` 〜 `\end{code}`) の両方のコードブロックが抽出されること
- 散文部分が plain_text として、コードブロックが code_blocks として分離されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-017

**見積感**: M

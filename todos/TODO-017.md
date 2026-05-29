# TODO-017: MdParser 実装 (`Parser` trait impl — pulldown-cmark)

**タイトル**: `polydocs-infrastructure` (parsers/ mod) に pulldown-cmark 0.13.4 を用いた `.md` パーサーを実装する

**Why**: `.md` は最も多く使われるドキュメント形式。library-docs が既に対応しているが、polydocs は ParsedDocument DTO (title / headings / plain_text / code_blocks + line_start/end) を返す独自設計で実装する。REQ-001 の md 対応 Must 要件。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait (DD-053) / `ParsedDocument` DTO / SD-001 / REQ-001 / system-design.md §4.3 (pulldown-cmark 0.13.4)

**DoD**:
- `MdParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- `ParsedDocument` に title / headings / plain_text / code_blocks (language / content / line_start / line_end) が抽出されること
- `.md` サンプルファイル 10 件以上でタイトル・本文・コードブロック位置が正確に抽出されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-007

**見積感**: M

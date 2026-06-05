# TODO-018: MdxParser 実装 (`Parser` trait impl — mdxjs 1.0.4)

**タイトル**: `polydocs-infrastructure` (parsers/ mod) に mdxjs 1.0.4 を用いた `.mdx` パーサーを実装する

**Why**: Next.js / React 等のモダンなライブラリが `.mdx` を採用している。mdxjs は Rust native MDX サポートの唯一の選択肢 (基本設計書 §4.3)。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait / SD-001 / REQ-001 / system-design.md §4.3 (mdxjs 1.0.4)

**DoD**:
- `MdxParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- JSX 構文を含む `.mdx` ファイルでも title / plain_text / code_blocks が抽出されること
- `.mdx` サンプルファイル 10 件以上で正常 parse されること

**依存 TODO**: TODO-017

**見積感**: M

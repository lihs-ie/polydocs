# TODO-020: DefaultParserRegistry 実装 (拡張子 dispatch)

**タイトル**: 拡張子で適切な Parser を dispatch する `ParserRegistry` 実装を作成する

**Why**: 5-stage pipeline の Parser ステージが `ParserRegistry::get_parser(extension)` を呼んで形式ごとのパーサーを取得する。未対応拡張子は skip してログ記録し、エラーで停止しない (REQ-001 受入基準) 動作が必要。

**関連仕様書 ref**: domain.md §9.2 `ParserRegistry` trait (DD-054) / SD-001 / REQ-001

**DoD**:
- `DefaultParserRegistry` が md / mdx / lhs の 3 形式に対して適切な Parser を返すこと
- 未対応拡張子で `None` を返し、呼び出し元が skip してログ記録できること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-017 / TODO-018 / TODO-019

**見積感**: S

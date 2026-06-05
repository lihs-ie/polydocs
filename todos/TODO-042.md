# TODO-042 (v1.1+): rst parser (rst_parser 0.4.2 + docutils subprocess fallback)

**タイトル**: `.rst` パーサーを rst_parser 0.4.2 (主) + docutils Python subprocess (fallback) で実装する

**Why**: v1 scope cut で除外。rst は Haskell servant ドキュメントの一部 (servant-docs, hoogle) と Python エコシステムで使われる。v1 は `.lhs` で servant をカバーするが、`.rst` は v1.1 で追加する。

**関連仕様書 ref**: REQ-001 (.rst 対応) / SD-001 / system-design.md §4.3 (rst_parser 0.4.2, docutils subprocess BSD ライセンス) / RISK-005

**DoD (v1.1+ で定義)**:
- `RstParser` が rst_parser 0.4.2 でパースし、複雑な directive は docutils (BSD) Python subprocess で fallback 処理すること
- servant の `.rst` ドキュメント 39 件のうち 95% 以上が正常 chunk 化されること

**依存 TODO**: TODO-020

**見積感**: M

# TODO-043 (v1.1+): adoc parser (asciidoctor Ruby subprocess)

**タイトル**: `.adoc` パーサーを asciidoctor Ruby subprocess (MIT ライセンス) で実装する

**Why**: v1 scope cut で除外。GPL 汚染回避のため asciidoctor (MIT) を subprocess で呼ぶ設計 (RISK-005)。Ruby 3.0 以上が前提条件となる (REQ §10.1)。

**関連仕様書 ref**: REQ-001 (.adoc 対応) / SD-001 / system-design.md §4.3 (asciidoctor Ruby 3.x+) / RISK-005 / REQ §9.2 (GPL embed 禁止)

**DoD (v1.1+ で定義)**:
- `AdocParser` が asciidoctor Ruby subprocess を `std::process::Command` 配列引数で呼び出すこと
- subprocess 引数が shell injection safe であること
- `.adoc` サンプルファイル 10 件以上で正常 parse されること

**依存 TODO**: TODO-042

**見積感**: M

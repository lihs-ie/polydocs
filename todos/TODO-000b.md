# TODO-000b: [spec sync] rusqlite version を 0.39 に統一する

**タイトル**: database-design.md §8.3 / infrastructure-design.md §4.2 の rusqlite 0.31.0 表記を 0.39 に修正する

**Why**: [HIGH-8] system-design.md v1.3.0 では `rusqlite 0.39` が正として記載されているが、database-design.md §8.3 および infrastructure-design.md §4.2 には古い `0.31.0` 表記が残っている。実装者が混乱しないよう spec を揃える。

**関連仕様書 ref**: system-design.md §4.3 (rusqlite 0.39 — SoT) / database-design.md §8.3 / 08-infrastructure-design §4.2

**DoD**:
- database-design.md §8.3 および 08-infrastructure-design §4.2 の `rusqlite = "0.31.0"` が `rusqlite = "0.39"` に修正されていること
- system-design.md §4.3 と全 spec が `rusqlite 0.39` で一致していること

**依存 TODO**: なし

**見積感**: XS

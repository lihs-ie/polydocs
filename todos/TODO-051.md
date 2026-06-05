# TODO-051 (v1.1+): sqlite-vec stable 1.0 移行評価

**タイトル**: sqlite-vec 1.0 stable リリース時に eval harness で regression を確認してバージョン pin を更新する

**Why**: ADR-003 の段階的 stable 移行手順。`=0.1.10-alpha.4` の厳格 pin から stable へ移行する際は必ず内蔵 eval harness で top1 hit rate の regression がないことを確認する。

**関連仕様書 ref**: ADR-003 / system-design.md §4.3 (sqlite-vec =0.1.10-alpha.4 厳格 pin) / RISK-003

**DoD (v1.1+ で定義)**:
- sqlite-vec 1.0 stable リリース後に `polydocs eval` で 20 問 benchmark を実行し、hit rate の regression がないことを確認すること
- `polydocs-infrastructure/Cargo.toml` の pin を caret 記法 (`^1.0`) に更新すること

**依存 TODO**: TODO-032

**見積感**: S

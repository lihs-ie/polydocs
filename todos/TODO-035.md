# TODO-035: diff index 所要時間ベンチマーク (full rebuild の 20% 以下)

**タイトル**: diff index が 10% 変更時に full rebuild の 20% 以下の所要時間を達成することを確認するベンチマークを追加する

**Why**: REQ-NF-005 の検証。path-filtered diff + UNIQUE upsert skip の設計が性能目標を達成しているかを客観的に確認する。

**関連仕様書 ref**: REQ-NF-005 (**full rebuild の 20% 以下**) / SD-003

**DoD**:
- 60,000 chunk 規模の index に対して 10% 変更 (6,000 chunk 相当) の diff index 所要時間が full rebuild の 20% 以下であること

**依存 TODO**: TODO-025 / TODO-033

**見積感**: S

# TODO-000c: [spec sync] REQ-NF-006 / REQ-005 受入基準を v1 scope cut と整合させる

**タイトル**: requirements-specification.md の REQ-NF-006 と REQ-005 受入基準を「v1=FTS5only 比 +5pt 以上 / v1.1+=top1 95%+McNemar 検定」の二段化に修正する

**Why**: [HIGH-B] requirements-specification.md REQ-NF-006 (L555) は「95% 以上 (+10pt 改善)」、REQ-005 受入基準 (L440) は「(v1 必須) +10pt 以上の点推定改善 (95% 以上)」のまま。v1 scope cut #3 (L13) で FTS5only 比 +5pt 以上に格下げ合意済みにもかかわらず、REQ を読んだ実装者が「v1 で 95% 必須」と誤解する矛盾が残っている。api-spec §4.10 の eval exit code 閾値 (L460: `0=top1_hit_rate ≥ 0.95`) も v1 scope cut と連動して修正が必要。

**関連仕様書 ref**: requirements-specification.md REQ-NF-006 (L555) / REQ-005 受入基準 (L440) / TODO.md v1 scope cut #3 (L13) / api-spec §4.10 (L460)

**DoD**:
- requirements-specification.md REQ-NF-006 が「v1: FTS5only 比 +5pt 以上 (点推定) / v1.1+: 95% 以上 + McNemar 統計検定 p < 0.05」に修正されていること
- requirements-specification.md REQ-005 受入基準 (L440) が「v1 必須: FTS5only 比 +5pt 以上 / v1.1+ 必須: top1 hit rate 95% 以上 + McNemar 検定」に修正されていること
- api-spec §4.10 の eval 終了コード記述 (L460) が「v1: FTS5only baseline 比 +5pt 以上で exit 0 / v1.1+: top1_hit_rate ≥ 0.95 で exit 0」の動的判定に修正されていること

**依存 TODO**: なし

**見積感**: XS

# TODO-044 (v1.1+): top1 hit rate 95% 達成 (eval 60 問以上 + McNemar 検定)

**タイトル**: eval 質問を 60 問以上に拡大し、採点者 3 体 (Opus/Sonnet/Haiku 多数決) + McNemar test p < 0.05 で 95% 達成を統計的に確証する

**Why**: v1 scope cut で「FTS5 only 比 +5pt 以上の点推定」に格下げ。v1.1 では RISK-008 (サンプル数不足による statistical power 不足) を解消するために 60 問以上に拡大し McNemar 検定を実施する。

**関連仕様書 ref**: REQ-NF-006 (95% 以上 / v1: FTS5 only 比 +5pt 以上) / REQ-005 受入基準 v1.1 必須 / RISK-008

**DoD (v1.1+ で定義)**:
- `polydocs eval` が 60 問以上の質問セットを処理できること
- 採点者 3 体 (Opus / Sonnet / Haiku) の多数決で top1 hit rate が 95% 以上であること
- McNemar test p < 0.05 を満たすこと

**依存 TODO**: TODO-032

**見積感**: L

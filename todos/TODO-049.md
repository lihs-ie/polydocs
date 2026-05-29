# TODO-049 (v1.1+): staleness_band 閾値のカスタマイズ (library ごとの設定)

**タイトル**: `presets/<lib>.yaml` の `staleness_thresholds` で library 単位に staleness_band 閾値を上書き可能にする

**Why**: RISK-011 (安定 library での outdated 誤判定)。TypeScript 標準ライブラリ等の安定 library では 1 年経過しても outdated 判定が出ることで agent が混乱する可能性がある。コミュニティから「安定 library」一覧を募り preset に組み込む (v1.1)。

**関連仕様書 ref**: RISK-011 / REQ-013 (StalenessThresholds library 別上書き) / SD-013

**DoD (v1.1+ で定義)**:
- `presets/<lib>.yaml` の `staleness_thresholds` フィールドで fresh_days / recent_days / stale_days が上書き可能であること
- eval harness で false positive rate が 20% 以下であることを確認すること

**依存 TODO**: TODO-023 / TODO-008

**見積感**: S

# TODO-008: StalenessCalculator 実装 (Domain 内 impl — ADR-002)

**タイトル**: `StalenessCalculator` の純粋ロジック実装と時刻 DI による unit test を作成する

**Why**: ADR-002 の Domain 内 impl 例外 4 条件 (外部 IO 無し / 外部 crate 依存無し / stateless+deterministic / 200 行以下) を全て満たす。staleness 情報は REQ-013 の Must 要件であり、`search` response の全 chunk に付与される。時刻を DI で受け取る設計にすることで固定時刻テストが可能。

**関連仕様書 ref**: domain.md §7.2 StalenessCalculator / SD-013 / REQ-013 / ADR-002 / system-design.md §10.8 (staleness テスト方針: chrono::Utc::now を DI)

**DoD**:
- `StalenessCalculator::calculate(document, now, thresholds, library_last_synced_sha, origin_head_sha, commits_behind_count) -> StalenessInfo` が実装されること
- `StalenessBand` の閾値: fresh < 30d / recent 30-180d / stale 180-365d / outdated > 365d (StalenessThresholds のデフォルト値)
- `is_latest = library_last_synced_sha == origin_head_sha` の判定ロジックが正確であること
- `commits_behind = 0` when `is_latest = true`
- `commits_behind_count` は `SearchUseCase` が `GitClient::log_commits_behind` から取得して `StalenessCalculator` に注入すること (LOW-2)
- `now` を固定値で注入したユニットテストが各 `StalenessBand` 境界値 (29d/30d/179d/180d/364d/365d/366d) を網羅すること

**依存 TODO**: TODO-006 / TODO-007

**見積感**: S

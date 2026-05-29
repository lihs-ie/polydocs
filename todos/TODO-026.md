# TODO-026: SearchUseCase 実装 (UC-001)

**タイトル**: `SearchUseCase` の hybrid 検索 / FTS5 syntax error 自動 tokenize retry / staleness 情報付与を実装する

**Why**: polydocs の中核機能。MCP `search` tool と CLI `polydocs search` 両方が利用する。FTS5 syntax error の自動 tokenize retry (記号含む query でエラーを透過しない — REQ-NF-030) と staleness 情報 (REQ-013) の chunk 付与が必須。

**関連仕様書 ref**: use-case.md §10.1 DD-101 SearchUseCase / §9.1 SearchUseCaseError / §5.2 DTO / SD-005 / REQ-005 / REQ-013

**DoD**:
- `SearchUseCase::execute(SearchInput) -> Result<SearchOutput, SearchUseCaseError>` が実装されること
- limit の min(input.limit, 20) バリデーションが実装されること
- `DocStoreError::Fts5SyntaxError` 時に自動 tokenize して keyword モードで retry すること。retry の際、`metrics_events` に `event_type=search, status=degraded, error_kind=fts5_syntax` を 1 行記録すること (use-case.md §9.2 MEDIUM-9 注記)
- `EmbedderError::Unavailable` 時に FTS5 only にフォールバックし OK (exit code 0) を返すこと
- 各 `SearchResultItem` に `last_updated` / `age_days` / `staleness_band` / `is_latest` / `commits_behind` / `function_signatures` が含まれること
- rendered `content` フィールドの先頭に `[updated: <ISO date>, <age_days> days ago, <staleness_band>]` が付与されること
- `staleness_band` が stale / outdated の chunk に `⚠️` marker + `[WARNING: this doc is N days old, verify against upstream]` が付与されること

**依存 TODO**: TODO-010 / TODO-008 / TODO-012

**見積感**: M

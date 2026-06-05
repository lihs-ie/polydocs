# TODO-027: 残り Use Case 実装 (DD-104 / DD-106 / DD-107 / DD-108 / DD-109 / DD-110 / DD-111)

**タイトル**: ListLibrariesUseCase / SetupEditorUseCase / GetMetricsUseCase / ValidatePresetsUseCase / EvalRetrievalUseCase (eval harness 除く基盤) / ManageTrustUseCase / ReadDocumentUseCase を実装する

**Why**: CLI 10 subcommand と MCP 3 tools の完成に必要な残り Use Case。`polydocs list` の commits_behind / oldest_age_days 表示 (REQ-013) や `polydocs trust` の allowlist 管理 (REQ-011) が含まれる。

**関連仕様書 ref**: use-case.md §3.1 DD-104/106/107/108/109/110/111 / §5.2 全 DTO / §9.1 全エラー enum / SD-011 (trust allowlist) / REQ-012 (metrics JSON 出力) / REQ-013 (list の freshness summary)

**DoD**:
- `ListLibrariesUseCase`: `commits_behind > 0` の library に `Run 'polydocs sync <lib>' to update.` hint を出力すること
- `SetupEditorUseCase`: **claude-code / cursor / cline / codex の 4 エディタ**への設定自動追記が動作すること (api-spec §4.7 API-015 — editor 値域は 4 種)
- `GetMetricsUseCase`: search_count_24h / avg_latency_ms / p95_latency_ms / index_error_count_24h が JSON で出力されること。加えて library 別の `chunk_count` / `last_indexed` / `last_synced_sha` も出力すること (REQ-012 受入基準 / use-case.md §5.2 `GetMetricsOutput`)。v1 は JSON のみ、Prometheus は v1.1+ TODO-045。v1 で `--format prometheus` を渡された場合は `MetricsFormatDto::Prometheus` を accept しつつ「Not implemented in v1, see TODO-045」エラー (exit code 64 = ConfigError) を返すこと
- `ValidatePresetsUseCase`: GitHub API で docs_path / branch の現存確認が実装されること
- `ManageTrustUseCase`: `~/.polydocs/allowlist.yaml` への add / remove / list が動作すること
- `ReadDocumentUseCase`: doc_id または (library, path, chunk_index) で Document + staleness を返すこと
- 各 Use Case の per-UC error enum が use-case.md §9.1 に従い実装されること

**依存 TODO**: TODO-026 / TODO-023

**見積感**: L

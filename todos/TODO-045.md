# TODO-045 (v1.1+): Prometheus 互換 metrics 出力 (`--format prometheus`)

**タイトル**: `polydocs metrics --format prometheus` で Prometheus テキスト exposition format を出力する

**Why**: v1 scope cut で JSON 出力のみ。v1.1 で CI/CD からの polydocs 健全性監視を Prometheus 互換で実現する。

**関連仕様書 ref**: REQ-NF-052 / SD-012 / system-design.md §10.7 (`polydocs_search_total` / `polydocs_search_latency_ms_p95` / `polydocs_index_errors_total` / `polydocs_chunks_total{library}`)

**DoD (v1.1+ で定義)**:
- `polydocs metrics --format prometheus` が Prometheus テキスト exposition format を出力すること
- `polydocs_search_total` / `polydocs_search_latency_ms_p95` / `polydocs_index_errors_total` / `polydocs_chunks_total{library}` の 4 指標が含まれること

**依存 TODO**: TODO-027

**見積感**: S

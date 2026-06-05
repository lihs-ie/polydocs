# TODO-030: polydocs-presentation MCP server 実装 (3 tools — rmcp 1.7.0 stdio)

**タイトル**: rmcp 1.7.0 を用いて MCP stdio transport で `search` / `read` / `list_libraries` の 3 tools を `polydocs-presentation` (mcp/ mod) に実装する

**Why**: REQ-002 の Must 要件。Claude Code / Cursor / Cline が polydocs を MCP server として認識し tools/call できることで polydocs の主目的 (AI agent への docs context 提供) が達成される。MCP spec 2025-11-25 準拠が必要。

**関連仕様書 ref**: system-design.md §6.3 MCP Tool Response Schema / SD-002 / REQ-002 / REQ-NF-004 (600 req/min 以上) / REQ-NF-041 (MCP spec 2025-06-18 以降)

**DoD**:
- `polydocs serve` が stdio transport で起動し、`initialize` / `tools/list` / `tools/call` に応答すること
- `search` tool が system-design.md §6.3 の JSON schema と一致するレスポンスを返すこと
- `read` tool が対象ドキュメントの全 chunk + citation metadata を返すこと
- `list_libraries` tool が `libraries` 配列 + `commits_behind` を返すこと
- use case error → MCP error code 変換テーブルを完全実装すること。**mapping の SoT は use-case.md §9.2**、api-spec §5.2 は TODO-000e で同期予定。実装時の mapping: `LibraryNotFound/NotFound` → `1001` (RESOURCE_NOT_FOUND) / `DocumentNotFound` → `1002` (RESOURCE_NOT_FOUND) / `UntrustedOrigin` → `1003` (PERMISSION_DENIED) / `Clone::AuthenticationFailed` → `1004` (EXTERNAL_ERROR) / `OfflineModeActive` → `1005` (OFFLINE_MODE) / `EmbeddingUnavailable` → `DEGRADED` / `Transaction/Write` → `INTERNAL_ERROR` / Invalid params → `-32602` / storage failure → `-32603`。標準外エラーは `-32603` にフォールバックすること
- Claude Code の MCP 設定で `polydocs serve` が認識されること (手動または `polydocs setup` で設定)
- `cargo test` で MCP tool schema / response format の unit test が通ること

**依存 TODO**: TODO-029

**見積感**: M

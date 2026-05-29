# TODO-034: MCP throughput テスト (600 req/min)

**タイトル**: `search` tool の持続スループットが 600 req/min (10 req/s) を満たすことを検証するテストを追加する

**Why**: REQ-NF-004 の検証。MCP server は tokio multi-thread scheduler + SQLite WAL モード concurrent read で高スループットを実現する設計だが、実装後の計測で確認が必要。

**関連仕様書 ref**: REQ-NF-004 (**600 req/min 以上**) / SD-002 / system-design.md §10.1

**DoD**:
- `tests/mcp_throughput.rs` で `polydocs serve` プロセスに対して 10 req/s × 60 秒の持続 load をかけ、600 req/min 以上の応答が確認されること
- criterion または tokio-test を用いた測定が CI nightly に含まれること

**依存 TODO**: TODO-030

**見積感**: M

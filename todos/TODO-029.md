# TODO-029: composition root 実装 (concrete inject)

**タイトル**: `polydocs-presentation` の `cli/main.rs` と `mcp/main.rs` に concrete impl を `Arc<dyn Trait>` で inject する composition root を実装する

**Why**: ADR-001 の DIP: composition root は CLI / MCP の main 関数。`Arc<dyn VectorStore>` / `Arc<dyn DocStore>` 等をここで生成して Use Case に inject する。これが正しく実装されないと全レイヤーが結線されない。

**関連仕様書 ref**: system-design.md §9.5 DIP 遵守方針 (DI) / ADR-001

**DoD**:
- `SqliteDocStore` / `SqliteVecStore` / `SqliteUnitOfWork` / `Git2Cloner` / `Git2GitClient` / `CandleEmbedder` / `DefaultParserRegistry` / `YamlPresetRegistry` の concrete が `Arc::new(...)` で生成され Use Case に inject されること
- `rusqlite::Connection` を `Arc<tokio::sync::Mutex<Connection>>` 単一接続で生成すること。`r2d2` connection pool は採用しない (database-design.md §8.2)
- `tracing-subscriber` JSON logger を main 関数で初期化すること。`POLYDOCS_LOG=error|warn|info|debug|trace` (デフォルト `info`) と `POLYDOCS_LOG_FORMAT=text` 環境変数に対応すること。構造化ログの必須フィールド: `timestamp` / `level` / `library` (該当時) / `event_type` / `latency_ms` (search/index 時) (system-design.md §9.3 / REQ-NF-050)
- `~/.config/polydocs/config.toml` loader を実装すること。RRF α/β/k override + 一般設定、環境変数 fallback に対応すること (SD-005)
- `polydocs serve` と全 CLI subcommand が結線された状態で `polydocs add nextjs && polydocs search "routing"` が動作すること

**依存 TODO**: TODO-028 / TODO-053

**見積感**: M

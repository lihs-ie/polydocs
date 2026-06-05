# TODO.md — polydocs 実装計画 (index)

> 設計文書参照元: docs/01-requirements (v1.3.0) / docs/02-system-design (v1.3.0) / docs/03-detailed-design (v1.2.0) /
> docs/05-database-design (v1.2.0) / docs/07-test-specification (v1.2.0) / docs/08-infrastructure-design (v1.2.0) /
> docs/09-security-design (v1.2.0) / docs/11-adr (ADR-001〜003)

各 TODO の詳細 (タイトル / Why / 関連仕様書 ref / DoD / 依存 TODO / 見積感) は [`todos/`](todos/) 配下の個別ファイルを参照。

---

## v1 scope cut (合意済み)

1. **tree-sitter 関数シグネチャ抽出 (REQ-008 / SD-008)**: v1 は **Rust + TypeScript の 2 言語のみ**。残り 4 言語 (Python / JavaScript / Go / Haskell) は v1.1+ TODO に移動
2. **多形式 parser (REQ-001 / SD-001)**: v1 は **md / mdx / lhs の 3 形式のみ**。rst (rst_parser 0.4.2 + docutils subprocess) と adoc (asciidoctor Ruby subprocess) は v1.1+ TODO に移動 (subprocess fallback chain を v1 で抱えない)
3. **retrieval top1 hit rate (REQ-NF-006)**: v1 は **「FTS5 only 比 +5pt 以上」を目標**に格下げ。95% 達成主張は v1.1+ TODO へ (20 質問 eval では統計的に確証できないため)
4. **Prometheus 互換 metrics (REQ-NF-052)**: v1 は **JSON 出力のみ**。`--format prometheus` は v1.1+ TODO

---

## Phase 0: Bootstrap (Cargo workspace / CI / pkfire / 開発環境)

- [x] [TODO-000a: [spec sync] exit code 体系を use-case.md §9.2 に統一する](todos/TODO-000a.md)
- [x] [TODO-000b: [spec sync] rusqlite version を 0.39 に統一する](todos/TODO-000b.md)
- [x] [TODO-000c: [spec sync] REQ-NF-006 / REQ-005 受入基準を v1 scope cut と整合させる](todos/TODO-000c.md)
- [x] [TODO-000d: [spec sync] system-design.md §4.2 / §6.1 を 11 subcommand + 4 エディタに同期する](todos/TODO-000d.md)
- [x] [TODO-000e: [spec sync] api-spec §5.2 の MCP error code mapping を use-case.md §9.2 SoT に整合させる](todos/TODO-000e.md)
- [x] [TODO-001: Cargo workspace 初期セットアップ](todos/TODO-001.md)
- [x] [TODO-002: pkfire (Taskfile.pkl) セットアップ](todos/TODO-002.md)
- [x] [TODO-003: GitHub Actions PR CI matrix 初期構成](todos/TODO-003.md)
- [x] [TODO-004: SQLite DB ファイルパス解決とマイグレーション基盤](todos/TODO-004.md)

## Phase 1: Domain Foundation (polydocs-domain: Entity / VO / Trait / Domain 内 impl)

- [x] [TODO-005: 値オブジェクト (Value Object) 全件実装 + ユニットテスト](todos/TODO-005.md)
- [x] [TODO-006: Entity 実装 (Library / Document / Chunk / BlameEntry / Preset)](todos/TODO-006.md)
- [x] [TODO-007: Domain trait ポート全件定義 (polydocs-domain/src/port)](todos/TODO-007.md)
- [x] [TODO-008: StalenessCalculator 実装 (Domain 内 impl — ADR-002)](todos/TODO-008.md)
- [x] [TODO-009: ChunkingService 実装 (Domain 内 impl — ADR-002)](todos/TODO-009.md)
- [x] [TODO-010: HybridSearchService 実装 (polydocs-domain ドメインサービス)](todos/TODO-010.md)

## Phase 2: Infrastructure

- [x] [TODO-011: SQLite 6 テーブル DDL とトリガー実装](todos/TODO-011.md)
- [x] [TODO-012: SqliteDocStore 実装 (`DocStore` trait impl)](todos/TODO-012.md)
- [x] [TODO-013: SqliteVecStore 実装 (`VectorStore` trait impl)](todos/TODO-013.md)
- [x] [TODO-014: SqliteWriter 実装 (`Writer` trait impl) と UoW 統合](todos/TODO-014.md)
- [x] [TODO-015: Git2Cloner 実装 (`Cloner` trait impl — sparse checkout)](todos/TODO-015.md)
- [x] [TODO-016: Git2GitClient 実装 (blame amortize cache — `GitClient` trait impl)](todos/TODO-016.md)
- [x] [TODO-017: MdParser 実装 (`Parser` trait impl — pulldown-cmark)](todos/TODO-017.md)
- [ ] [TODO-018: MdxParser 実装 (`Parser` trait impl — mdxjs 1.0.4)](todos/TODO-018.md)
- [ ] [TODO-019: LhsParser 実装 (`Parser` trait impl — 自作 Bird-track + LaTeX scanner)](todos/TODO-019.md)
- [ ] [TODO-020: DefaultParserRegistry 実装 (拡張子 dispatch)](todos/TODO-020.md)
- [ ] [TODO-021: CandleEmbedder 実装 (all-MiniLM-L6-v2、384 dim)](todos/TODO-021.md)
- [ ] [TODO-022: HuggingFace モデルダウンロード実装](todos/TODO-022.md)

## Phase 3: UseCase (polydocs-use-case — 10 use case + DTO)

- [ ] [TODO-023: YamlPresetRegistry 実装 + preset YAML schema 初期セット](todos/TODO-023.md)
- [ ] [TODO-024: AddLibraryUseCase 実装 (UC-002 / UC-003)](todos/TODO-024.md)
- [ ] [TODO-025: SyncLibraryUseCase 実装 (UC-005)](todos/TODO-025.md)
- [ ] [TODO-026: SearchUseCase 実装 (UC-001)](todos/TODO-026.md)
- [ ] [TODO-027: 残り Use Case 実装 (DD-104 / DD-106 / DD-107 / DD-108 / DD-109 / DD-110 / DD-111)](todos/TODO-027.md)

## Phase 4: Presentation

- [ ] [TODO-028: polydocs-presentation 11 subcommand 実装 (clap 4.6 derive)](todos/TODO-028.md)
- [ ] [TODO-029: composition root 実装 (concrete inject)](todos/TODO-029.md)
- [ ] [TODO-053: polydocs auth subcommand + OS keychain (keyring crate) 統合](todos/TODO-053.md)
- [ ] [TODO-030: polydocs-presentation MCP server 実装 (3 tools — rmcp 1.7.0 stdio)](todos/TODO-030.md)
- [ ] [TODO-031: citation metadata 自動付与 (tree-sitter Rust + TypeScript — v1 scope)](todos/TODO-031.md)

## Phase 5: Quality Gate (TDD / eval harness / benchmark / coverage)

- [ ] [TODO-032: eval harness (polydocs eval) と 20 質問 benchmark 実装](todos/TODO-032.md)
- [ ] [TODO-033: criterion ベンチマーク (search latency / indexing throughput)](todos/TODO-033.md)
- [ ] [TODO-034: MCP throughput テスト (600 req/min)](todos/TODO-034.md)
- [ ] [TODO-035: diff index 所要時間ベンチマーク (full rebuild の 20% 以下)](todos/TODO-035.md)
- [ ] [TODO-036: security テスト (subprocess argument injection / allowlist / token 管理)](todos/TODO-036.md)

## Phase 6: Release (CI matrix / Homebrew / cargo install / SBOM / 文書)

- [ ] [TODO-037: cargo-dist によるリリースパイプライン設定](todos/TODO-037.md)
- [ ] [TODO-038: SBOM 生成と cargo-audit 設定](todos/TODO-038.md)
- [ ] [TODO-039: README と MCP 設定ガイド (README.md + man page)](todos/TODO-039.md)
- [ ] [TODO-040: preset validate weekly CI と preset registry メンテナンス手順](todos/TODO-040.md)

## v1.1+ Backlog (v1 cut 分 + 設計書記載の将来項目)

- [ ] [TODO-041 (v1.1+): tree-sitter 残り 4 言語 (Python / JavaScript / Go / Haskell)](todos/TODO-041.md)
- [ ] [TODO-042 (v1.1+): rst parser (rst_parser 0.4.2 + docutils subprocess fallback)](todos/TODO-042.md)
- [ ] [TODO-043 (v1.1+): adoc parser (asciidoctor Ruby subprocess)](todos/TODO-043.md)
- [ ] [TODO-044 (v1.1+): top1 hit rate 95% 達成 (eval 60 問以上 + McNemar 検定)](todos/TODO-044.md)
- [ ] [TODO-045 (v1.1+): Prometheus 互換 metrics 出力 (`--format prometheus`)](todos/TODO-045.md)
- [ ] [TODO-046 (v1.1+): MCP Streamable HTTP transport (v2 候補)](todos/TODO-046.md)
- [ ] [TODO-047 (v1.1+): multi-version 横断検索 (UC-006 / REQ-007)](todos/TODO-047.md)
- [ ] [TODO-048 (v1.1+): offline-only モード (`POLYDOCS_OFFLINE=1` / `--offline`)](todos/TODO-048.md)
- [ ] [TODO-049 (v1.1+): staleness_band 閾値のカスタマイズ (library ごとの設定)](todos/TODO-049.md)
- [ ] [TODO-050 (v1.1+): GitHub 以外のドキュメントホスト対応 (GitLab / S3 等)](todos/TODO-050.md)
- [ ] [TODO-051 (v1.1+): sqlite-vec stable 1.0 移行評価](todos/TODO-051.md)
- [ ] [TODO-052 (v1.1+): MCP spec changelog watcher と互換テスト自動化](todos/TODO-052.md)
- [ ] [TODO-054 (v1.1+): [spec sync] system-design.md §10.4 の SBOM ツール表記を cargo-cyclonedx に統一](todos/TODO-054.md)
- [ ] [TODO-055 (v1.1+): DB backup/recovery 実装 (`rusqlite::backup::Backup` API)](todos/TODO-055.md)

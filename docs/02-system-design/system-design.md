---
title: 基本設計書 — polydocs (docs context provider)
version: "1.4.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# 基本設計書 — polydocs (docs context provider)

## 1. はじめに

### 1.1 目的

本文書は、ローカル動作型ドキュメントコンテキストプロバイダー **polydocs** のシステム基本設計を定義する。要件定義書 v1.3.0 (approved) に記述された 13 の機能要件 (REQ-001〜REQ-013) および非機能要件 (REQ-NF-001〜052、計 18 件、6 カテゴリ) を実現するためのアーキテクチャ、技術スタック、機能構成、インターフェース、データモデルの概要を示す。

本文書は実装者がコードを書き始める前に全体設計を共有し、詳細設計書・API 仕様書・テスト仕様書の上位文書として機能することを目的とする。

### 1.2 対象読者

- **開発者 / コントリビューター**: polydocs の実装を担当するエンジニア。Rust 1.88+ (Edition 2024) の知識を前提とする
- **レビュアー**: 設計判断の妥当性を検証する。grill-me 台帳 16 論点 (#0〜#15) との整合確認が主目的
- **OSS コントリビューター**: preset 追加・parser 拡張など特定モジュールを貢献するエンジニア

### 1.3 関連文書

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md)
- [詳細設計書 domain.md v1.3.0](../03-detailed-design/domain.md) / [use-case.md v1.3.0](../03-detailed-design/use-case.md) / [infrastructure.md v1.3.0](../03-detailed-design/infrastructure.md) / [acl.md v1.3.0](../03-detailed-design/acl.md)
- [テスト仕様書 v1.3.0](../07-test-specification/test-specification.md)
- [API 仕様書 v1.3.0](../04-api-specification/api-specification.md)
- [DB 設計書 v1.3.0](../05-database-design/database-design.md)
- [インフラストラクチャ設計書 v1.3.0](../08-infrastructure-design/infrastructure-design.md)
- [セキュリティ設計書 v1.3.0](../09-security-design/security-design.md)
- [ADR-001 DIP 採用境界 v3.0.0](../11-adr/001-dip-adoption-boundary.md) / [ADR-002 Domain 内 impl 例外 v1.1.0](../11-adr/002-domain-inner-impl-exception.md) / [ADR-003 sqlite-vec pin 戦略 v2.0.0](../11-adr/003-sqlite-vec-pin-strategy.md)

---

## 2. システム概要

polydocs は、AI coding agent (Claude Code / Cursor / Codex / Cline 等) が利用するドキュメントコンテキストをローカルで提供する **Rust 製 OSS** である。GitHub リポジトリから 5 形式 (`.md` / `.mdx` / `.rst` / `.adoc` / `.lhs`) のドキュメントを sparse checkout で取得し、SQLite (FTS5 + sqlite-vec) に index する。検索は FTS5 BM25 + embedding vector の **Hybrid 検索 + Reciprocal Rank Fusion (RRF)** で行い、v1 では library-docs v0 FTS5 only baseline 比 +5pt 以上の top1 hit rate 改善を目標とする。

### 主要機能の概要

| 区分 | 内容 |
|---|---|
| CLI | `polydocs {add, remove, list, search, sync, setup, metrics, preset-validate, eval, trust, auth}` + `polydocs serve` の 11 subcommands + `serve` (設計判断 #10) |
| MCP server | stdio transport、`search` / `read` / `list_libraries` の 3 MCP tools (設計判断 #11) |
| 検索エンジン | FTS5 BM25 + all-MiniLM-L6-v2 (384 dim) vector 検索、RRF で統合 (設計判断 #3) |
| ドキュメント処理 | 5 stage indexing pipeline: Cloner → Parser → Chunker → Embedder → Writer (設計判断 #12) |
| 鮮度可視化 | git blame 由来の `last_updated` + `age_days` + `staleness_band` + `is_latest` + `commits_behind` を各 chunk に付与 (REQ-013) |
| 配布 | GitHub Release prebuilt binary (5 matrix) + Homebrew tap + cargo install (設計判断 #14) |

### Context7 / Deepcon との位置付け

| | polydocs | Context7 (Upstash) | Deepcon |
|---|---|---|---|
| 動作環境 | ローカル + オフライン | SaaS (network 必須) | SaaS (有料) |
| 対応形式 | md/mdx/rst/adoc/lhs | md 主体 | Py/JS/TS/Go/Rust のみ |
| latency | ~51ms (offline FTS5) | 数百 ms (network) | SaaS 依存 |
| プライバシー | ローカル完結 | cloud 送信 | cloud 送信 |
| eval harness | 同梱 | なし | なし |

---

## 3. システム構成図

### 3.1 レイヤードアーキテクチャ全体図

設計判断 #1 に従い、Presentation / UseCase / Domain / Infrastructure の **4 層 Layered Architecture** を採用する。

```mermaid
graph TB
  subgraph Presentation["Presentation Layer"]
    CLI["polydocs CLI<br>(polydocs-presentation cli/ mod)"]
    MCP["polydocs MCP Server<br>stdio transport<br>(polydocs-presentation mcp/ mod)"]
  end

  subgraph Application["UseCase Layer"]
    UC["Use Case Handlers<br>add / remove / list / search<br>sync / setup / metrics<br>(polydocs-use-case crate)"]
  end

  subgraph Domain["Domain Layer"]
    Pipeline["5-Stage Indexing Pipeline<br>Cloner → Parser → Chunker<br>→ Embedder → Writer<br>(polydocs-domain crate)"]
    Search["Hybrid Search Engine<br>FTS5 BM25 + Vector RRF<br>(polydocs-domain crate)"]
    Staleness["Staleness Calculator<br>age_days / staleness_band<br>is_latest / commits_behind"]
    VectorStoreTrait["VectorStore trait<br>(polydocs-domain)"]
    DocStoreTrait["DocStore trait<br>(polydocs-domain)"]
  end

  subgraph Infrastructure["Infrastructure Layer"]
    SqliteVec["SqliteVecStore<br>implements VectorStore<br>(polydocs-infrastructure dal/ mod)"]
    SqliteDoc["SqliteDocStore<br>implements DocStore<br>(polydocs-infrastructure dal/ mod)"]
    Parsers["Multi-Format Parsers<br>md/mdx/rst/adoc/lhs<br>(polydocs-infrastructure parsers/ mod)"]
    Embed["Embedder<br>candle + all-MiniLM-L6-v2<br>384 dim (polydocs-infrastructure embed/ mod)"]
    Git["Git Integration<br>git2 + blame cache<br>(polydocs-infrastructure git/ mod)"]
    SQLite[("SQLite<br>FTS5 + sqlite-vec<br>6 tables")]
  end

  subgraph External["External Systems"]
    GitHub["GitHub HTTPS<br>sparse checkout"]
    Asciidoctor["asciidoctor (Ruby)<br>subprocess"]
    Docutils["docutils (Python)<br>subprocess fallback"]
    MCPClient["MCP Clients<br>Claude Code / Cursor<br>Cline / Codex"]
  end

  CLI --> UC
  MCP --> UC
  MCPClient -->|"stdio JSON-RPC"| MCP
  UC --> Pipeline
  UC --> Search
  Search --> Staleness
  Pipeline --> Parsers
  Pipeline --> Embed
  Pipeline --> Git
  Pipeline --> SqliteDoc
  Pipeline --> SqliteVec
  Search --> SqliteDoc
  Search --> SqliteVec
  Staleness --> Git
  SqliteVec -..->|"implements"| VectorStoreTrait
  SqliteDoc -..->|"implements"| DocStoreTrait
  SqliteVec --> SQLite
  SqliteDoc --> SQLite
  Git -->|"HTTPS clone"| GitHub
  Parsers -.->|"subprocess"| Asciidoctor
  Parsers -.->|"subprocess fallback"| Docutils
```

### 3.2 クレート依存関係図

Rust workspace 内 4 crate の依存関係を示す (設計判断 #0、#1)。**DIP 準拠: `polydocs-infrastructure` は `polydocs-domain` に依存し、逆方向 (Domain → Infrastructure) は禁止。**

```mermaid
graph LR
  PRES["polydocs-presentation<br>(Presentation)<br>cli/ + mcp/ mod"]
  UC["polydocs-use-case<br>(UseCase)"]
  DOMAIN["polydocs-domain<br>(Domain)"]
  INFRA["polydocs-infrastructure<br>(Infrastructure)<br>dal/ + parsers/<br>embed/ + git/ mod"]

  PRES --> UC
  PRES --> DOMAIN
  UC --> DOMAIN
  INFRA --> DOMAIN
```

矢印の方向は依存方向を示す (`A --> B` は A が B に依存)。`polydocs-domain` (Domain) は他の crate に依存しない。`polydocs-infrastructure` は `polydocs-domain` の trait を import して実装する。

---

## 4. 技術スタック

### 4.1 言語・ランタイム (設計判断 #0)

| レイヤー | 技術 | バージョン | 選定理由 |
|---|---|---|---|
| 実装言語 | Rust | 1.88+ (Edition 2024) | single-binary 配布、メモリ安全性、高スループット。library-docs は fork せず参考のみ。`rmcp` 1.7.0 の proc-macro dependency に追従、 ADR-001 v3.0.0 参照 |
| ランタイム (end user) | なし (prebuilt binary) | — | Rust toolchain インストール不要で 5 ステップ以内の初回 search を達成 |

### 4.2 主要 crate 一覧

| crate | 責務 | 内部 mod (`src/` 配下) | 主要依存 |
|---|---|---|---|
| `polydocs-domain` | Domain: 全 trait 所有 (`VectorStore` / `DocStore` / `Cloner` / `Parser` / `Chunker` / `Embedder` / `Writer` / `GitClient`) + Entity + value object + Hybrid Search Engine + Staleness Calculator + Chunker 純粋ロジック実装 | — | tokio 1.52, rayon 1.12, thiserror 2.0 |
| `polydocs-infrastructure` | Infrastructure: `SqliteVecStore` / `SqliteDocStore` (dal/) / Parsers (parsers/) / Embedder (embed/) / Git Client (git/) の impl。trait 定義は polydocs-domain 所有 | `dal/` / `parsers/` / `embed/` / `git/` | rusqlite 0.39, sqlite-vec (=0.1.9 厳格 pin、 ADR-003 v2.0.0), pulldown-cmark 0.13, mdxjs 1.0, rst_parser 0.4.2, candle-core 0.10.2, tokenizers 0.23, git2 0.21, lru 0.18 |
| `polydocs-use-case` | UseCase: preset registry YAML loader + validator | — | serde_yaml_ng 0.10, validator 0.20 |
| `polydocs-presentation` | Presentation: CLI 11 subcommands + `serve` (cli/ mod、`[[bin]] name="polydocs"`) + MCP server (mcp/ mod、`[[bin]] name="polydocs-mcp"`) | `cli/` / `mcp/` | clap 4.6 (derive feature), rmcp 1.7.0 |

### 4.3 ライブラリ技術スタック詳細

| カテゴリ | 技術 | バージョン | 選定理由 |
|---|---|---|---|
| 非同期ランタイム | tokio | **1.52** | multi-thread scheduler、pipeline stage 間の mpsc channel (I/O-bound stage に使用) |
| 並列処理 | rayon | **1.12** | file 単位 concurrent indexing、CPU-bound な embedding 計算 (Embedder stage に使用) |
| SQLite バインディング | rusqlite | **0.39** | Infrastructure crate (polydocs-infrastructure) の SQLite アクセス基盤、FTS5 + sqlite-vec の host となる |
| Vector 検索 | sqlite-vec | **=0.1.9** (厳格 pin、 stable 最新) | SQLite 内蔵 vector 検索、RISK-003 対応で Infrastructure trait 背後に隠蔽 (設計判断 #2)。 stable 系列の version up 時 / alpha 系列への復帰時はそれぞれ ADR-003 v2.0.0 の trigger 手順で eval harness regression 検証必須。 旧 pin (`=0.1.10-alpha.4`) が crates.io packaging bug で build 不可となった経緯 (RISK-003 顕在化) は ADR-003 v2.0.0 を参照 |
| Embedding 推論 | candle-core | **0.10.2** | Rust native、GPU/CPU 両対応、Apache-2.0 ライセンス (設計判断 #3)。代替として `ort` (ONNX Runtime) も検討済みだが Apache-2.0 単独で完結する candle を採用 |
| Embedding tokenizer | tokenizers | **0.23.1** | HuggingFace 公式 Rust tokenizer。all-MiniLM-L6-v2 の入力 tokenize に使用 |
| Embedding モデル | all-MiniLM-L6-v2 | — | 384 dim、~80MB、Apache-2.0、高精度・軽量のバランス |
| Markdown parser | pulldown-cmark | **0.13.4** | Rust native、CommonMark 準拠 (設計判断 #8) |
| MDX parser | **mdxjs** | **1.0.4** | Rust native MDX サポート (crates.io 正式名: `mdxjs`、wooorm 製) |
| RST parser | **rst_parser** crate + docutils subprocess | **0.4.2** | Rust 実装が主 (crates.io 正式名: `rst_parser`、underscore 区切り)、複雑な directive は docutils Python fallback (設計判断 #8) |
| AsciiDoc parser | asciidoctor (Ruby subprocess) | 3.x+ | MIT ライセンス、GPL 汚染回避 (RISK-005、設計判断 #8) |
| LHS parser | 自作 (Bird-track + LaTeX scanner) | — | Bird-track (`> ` 行) と LaTeX (`\begin{code}`) 両形式対応 |
| Git 操作 | git2 | **0.21** | libgit2 バインディング、sparse checkout・blame 対応 |
| Blame キャッシュ | lru crate | **0.18** | in-memory LRU、1000 file 容量 (設計判断 #6)。1000 file = 平均 6 MB 程度のメモリフットプリント |
| エラー処理 | thiserror + anyhow | **thiserror 2.0** + **anyhow 1.0** | domain/infra は thiserror、Presentation/UseCase は anyhow (設計判断 #13)。thiserror 2.0 は 1.x から breaking change あり (`#[error(transparent)]` の挙動変更等)、新規実装着手のため 2.x ベースで設計 |
| CLI フレームワーク | clap (derive) | **4.6** | derive macro で型安全な CLI 定義 |
| MCP SDK | **rmcp** (GitHub: modelcontextprotocol/rust-sdk) | **1.7.0** | crates.io 公式 crate 名 `rmcp`、stdio transport v1 準拠 (設計判断 #4) |
| シリアライズ (JSON) | serde + serde_json | **serde 1.0** + **serde_json 1.0** | JSON 形式の MCP response / metrics 出力 |
| シリアライズ (YAML) | **serde_yaml_ng** | **0.10** | preset registry YAML loader。`serde_yaml` (dtolnay 製) は 2024 年に `0.9.34+deprecated` で archive されたため、 API ほぼ互換の `serde_yaml_ng` (acatton 製 fork) を採用 |
| バリデーション | validator | **0.20** | preset schema 検証 |
| ロギング | tracing + tracing-subscriber | **tracing 0.1** + **tracing-subscriber 0.3** | 構造化ログ、JSON 出力対応 |
| 関数シグネチャ抽出 | tree-sitter (+ 言語 grammar) | **0.26** | Python/TypeScript/JavaScript/Rust/Go/Haskell の 6 言語対応 (REQ-008)。`tree-sitter-haskell` は **0.23.1** |
| ベンチマーク | criterion | **0.8** (`[dev-dependencies]`) | latency / throughput 計測。開発時のみ使用するため `[dev-dependencies]` に配置 |

### 4.4 Infrastructure 抽象レイヤー (設計判断 #2)

`VectorStore` trait および `DocStore` trait を **`polydocs-domain` (Domain) crate に定義** し、`SqliteVecStore` implements `VectorStore` / `SqliteDocStore` implements `DocStore` / `DuckDbVssStore` / `ChromaStore` の切替を可能にする (DIP 準拠: Interface Ownership Rule — caller である Domain が trait を所有)。sqlite-vec は pre-v1.0 で breaking changes リスクがあるため (RISK-003)、crate version を **`=0.1.9`** (現時点 stable 最新) で厳格 pin し (workspace.dependencies で集中管理: `sqlite-vec = "=0.1.9"`)、 stable 系列の version up 時は内蔵 eval harness で regression 検証必須とする。**stable 採用 + 隠蔽の防壁**: sqlite-vec 1.0 stable リリース前は API 変更が発生する可能性があり、Infrastructure trait による隠蔽が変更の影響を吸収する防壁となる (RISK-003 対策)。 ADR-003 v2.0.0 で旧 alpha 採用 (`=0.1.10-alpha.4`) から stable 採用 (`=0.1.9`) へ転換した経緯と alpha 復帰 trigger の定義を参照。

---

## 5. 機能一覧

全 13 の機能要件 (REQ-001〜REQ-013) に対して SD-001〜SD-013 が 1:1 で対応する。各 SD には対応 REQ ID を明示する。

| ID | 機能名 | 概要 | 関連要件 | {#anchor} |
|---|---|---|---|---|
| SD-001 | 多形式ドキュメントパーサー | `.md`/`.mdx`/`.rst`/`.adoc`/`.lhs` の 5 形式を解析してテキスト・メタデータ (title/headings/code blocks) を抽出する。5-stage indexing pipeline の Parser ステージを構成 | [REQ-001](../01-requirements/requirements-specification.md#req-001) | {#sd-001} |
| SD-002 | MCP server インターフェース | MCP stdio transport で `search` / `read` / `list_libraries` の 3 tools を提供。modelcontextprotocol/rust-sdk を使用し、MCP spec 2025-11-25 以降に準拠 | [REQ-002](../01-requirements/requirements-specification.md#req-002) | {#sd-002} |
| SD-003 | 自動同期・差分 index | `polydocs sync` で git remote HEAD と `last_synced_sha` を比較し、docs_path path-filter diff で変更ファイルのみを再 index。sync 完了後に staleness 情報を再計算 | [REQ-003](../01-requirements/requirements-specification.md#req-003) | {#sd-003} |
| SD-004 | preset 管理・自動バリデーション | `presets/<lib>.yaml` 1 ファイル/library の preset registry。GitHub API で docs_path / branch 現存確認。`polydocs preset-validate` で全件週次 CI 検証 | [REQ-004](../01-requirements/requirements-specification.md#req-004) | {#sd-004} |
| SD-005 | ハイブリッド検索エンジン | FTS5 BM25 検索と sqlite-vec vector 検索を並行実行し、Reciprocal Rank Fusion (RRF) でスコアを統合。FTS5 syntax error は自動 tokenize で透過回避。`--no-embed` で FTS5 only モードに切替可。**RRF 計算式**: `score = α / (k + fts_rank + 1) + β / (k + vec_rank + 1)` (rank は 0-based)、デフォルト: α=1.0、β=1.0、k=60 (Cormack et al. 2009 古典推奨値)。α/β/k は `~/.config/polydocs/config.toml` または環境変数で override 可能。RRF score は [0,1] に正規化して `polydocs search` の `Score:` フィールドで出力。α/β/k の最適値は eval harness (SD-006) で 20 質問 benchmark に対して grid search して決定する | [REQ-005](../01-requirements/requirements-specification.md#req-005) | {#sd-005} |
| SD-006 | retrieval quality eval harness | `polydocs eval [--library <name>] [--questions <path>]` で top1/top3/top10 hit rate・p50/p95 latency・accuracy/hallucination/completeness スコアを計測。JSON および Markdown 表で出力。20 質問 benchmark を同梱し、LLM-as-judge (Anthropic API) または keyword overlap で採点。nightly cron で自動実行。**RRF パラメータ最適化**: `polydocs eval --grid-search` で α ∈ {0.5, 1.0, 2.0} × β ∈ {0.5, 1.0, 2.0} × k ∈ {30, 60, 120} の 27 通り grid search を実行し、top1 hit rate 最大の組み合わせを `~/.config/polydocs/config.toml` に書き出す | [REQ-006](../01-requirements/requirements-specification.md#req-006) | {#sd-006} |
| SD-007 | multi-version 並行管理 | 同一 library を version タグ付き独立 entry として DB 管理 (例: nextjs-14 / nextjs-15)。`search --versions=all` で横断検索し、chunk を `both-match` / `only-A` / `only-B` / `modified` の 4 分類タグで version 間差分表示 | [REQ-007](../01-requirements/requirements-specification.md#req-007) | {#sd-007} |
| SD-008 | citation metadata 自動付与 | 検索結果の各 chunk に title / source URL / `last_updated` (chunk 行範囲 git blame 由来 ISO 8601) / `function_signatures` (tree-sitter で 6 言語抽出) を自動付与 | [REQ-008](../01-requirements/requirements-specification.md#req-008) | {#sd-008} |
| SD-009 | コードブロック intact chunking | Hybrid chunking 戦略: heading-first (h1-h3) + token cap 512 + fenced code block boundary preserve。コードブロックを chunk 境界で分断しない。コードブロック途中での切断が発生しないことを保証 (設計判断 #5) | [REQ-009](../01-requirements/requirements-specification.md#req-009) | {#sd-009} |
| SD-010 | オフライン優先・offline-only モード | index 済み docs の検索はすべてローカル SQLite で完結。`POLYDOCS_OFFLINE=1` / `--offline` フラグで external アクセスを完全遮断。FTS5 only 時 p95 100ms 以下、hybrid 時 p95 200ms 以下 | [REQ-010](../01-requirements/requirements-specification.md#req-010) | {#sd-010} |
| SD-011 | 権限分離 (sandbox) | `~/.polydocs/allowlist.yaml` で trust origin を管理。preset 外 URL クローン時はユーザー承認必須。`polydocs trust <url>` で allowlist 追加。`--ci` フラグ付きで unknown origin は非ゼロ exit code | [REQ-011](../01-requirements/requirements-specification.md#req-011) | {#sd-011} |
| SD-012 | 可観測性 metrics endpoint | indexing 成否・search latency・cache hit rate を `metrics_events` table に記録。`polydocs metrics` で JSON 出力、`--format prometheus` で Prometheus 互換出力。`polydocs list` に library 別 `last_indexed` / `commits_behind` / 最古 `age_days` を表示 | [REQ-012](../01-requirements/requirements-specification.md#req-012) | {#sd-012} |
| SD-013 | ドキュメント鮮度の可視化 | 各 chunk に `last_updated` (chunk 行範囲 git blame 由来) / `age_days` / `staleness_band` (fresh/recent/stale/outdated) / `is_latest` / `commits_behind` の 5 フィールドを付与。stale/outdated chunk には `⚠️` marker + 警告注釈。blame は file 単位 `git blame --porcelain` キャッシュで amortize (設計判断 #6, #7) | [REQ-013](../01-requirements/requirements-specification.md#req-013) | {#sd-013} |

### 5.1 5-Stage Indexing Pipeline (SD-001 / 設計判断 #12)

5-stage trait pipeline を `polydocs-domain` (Domain) crate に定義し、各 stage の impl は `polydocs-infrastructure` crate 内の対応 mod に配置する (Chunker のみ純粋ロジックのため Domain 内 impl)。`tokio::sync::mpsc` で stage 間を連結する。file 単位の並列化は **stage ごとに使用する実行基盤を分けて最適化する**: CPU-bound な Embedder stage は `rayon` スレッドプール、I/O-bound な Cloner / Writer / git blame は `tokio` 非同期タスクプール。

全 trait (`Cloner` / `Parser` / `Chunker` / `Embedder` / `Writer`) は **polydocs-domain (Domain) が所有** し、Infrastructure crate は trait を import して `impl` のみを提供する (DIP: Interface Ownership Rule)。

| Stage | Trait (polydocs-domain 所有) | 責務 | impl crate (内部 mod) | 並列化 |
|---|---|---|---|---|
| 1. Cloner | `Cloner` | GitHub HTTPS sparse checkout | polydocs-infrastructure (git/ mod) | tokio (I/O-bound) |
| 2. Parser | `Parser` | 5 形式パース、メタデータ抽出 | polydocs-infrastructure (parsers/ mod) | tokio (subprocess 含む I/O-bound) |
| 3. Chunker | `Chunker` | heading-first + token cap + code block preserve | polydocs-domain (Domain 内 impl、外部 IO 無し純粋ロジック) | tokio (CPU 軽微、I/O に合わせる) |
| 4. Embedder | `Embedder` | all-MiniLM-L6-v2 推論 (candle)、`--no-embed` で skip | polydocs-infrastructure (embed/ mod) | **rayon** (CPU-bound) |
| 5. Writer | `Writer` | SQLite FTS5 + sqlite-vec + documents への書き込み (1 transaction) | polydocs-infrastructure (dal/ mod) | tokio (I/O-bound) |

各ステージのエラーは per-stage fallback で処理する: parse error = chunk 単位で隔離して継続 / blame timeout = git log fallback / embed fail = FTS5 only 継続 / sqlite-vec 未対応 = FTS5 only degraded モード。

---

## 6. 画面設計 (CLI / MCP インターフェース設計)

polydocs は Web UI を持たない (v1 スコープ外)。§6 では CLI 出力フォーマットと MCP tool response schema を定義する (設計判断 #10, #11)。

### 6.1 CLI コマンド一覧

| コマンド | 概要 | 主要オプション |
|---|---|---|
| `polydocs add <library>` | preset を使った一括 index | `--version <tag>`, `--url <repo>`, `--path <docs_path>` |
| `polydocs remove <library>` | library の index を削除 | `--version <tag>` |
| `polydocs list` | index 済み library 一覧を表示 | `--format json` |
| `polydocs search <query>` | CLI から直接検索 | `--library`, `--limit`, `--mode {hybrid\|keyword\|semantic}` |
| `polydocs sync [library]` | 差分 index の実行 | `--force`, `--experimental-schedule '<crontab>'` (Experimental) |
| `polydocs setup` | MCP 設定ファイルへの自動追記 | `--editor {claude-code\|cursor\|cline\|codex}` |
| `polydocs metrics` | 可観測性 metrics の出力 | `--format {json\|prometheus}` |
| `polydocs preset-validate` | preset registry の全件バリデーション | `--library <name>`, `--all` |
| `polydocs eval [library]` | retrieval quality eval harness の実行 (SD-006 / REQ-006) | `--library <name>`, `--questions <path>`, `--grid-search`, `--format {json\|table}` |
| `polydocs trust` | trust origin allowlist 管理 (SD-011 / REQ-011 / REQ-NF-020) | `add <origin>`, `list`, `remove <origin>` |
| `polydocs auth` | GitHub token 管理 (REQ-NF-022 / SEC-004〜SEC-006) | `login`, `logout`, `status` |
| `polydocs serve` | MCP server として起動 (stdio transport) | `--offline` |

### 6.2 CLI 標準出力フォーマット例

#### `polydocs list` の出力

```
Library             Version  Chunks   Last Indexed          Commits Behind  Oldest Doc
──────────────────  ───────  ──────   ──────────────────── ──────────────  ──────────
nextjs              15       6,234    2026-05-24T10:30:00Z  0               12 days
react               18       3,891    2026-05-20T08:15:00Z  3               45 days
servant             0.20     1,024    2026-05-22T14:00:00Z  0               230 days

Run 'polydocs sync react' to update.
```

#### `polydocs search` の出力 (テキスト形式)

```
[1] nextjs / app-router/routing.md (chunk 3)
    Title: App Router — Routing Fundamentals
    URL:   https://nextjs.org/docs/app/building-your-application/routing
    Updated: 2026-03-15 (70 days ago, recent)
    Score: 0.923

    ... chunk text ...

[2] nextjs / app-router/routing.md (chunk 5)
    ⚠️ [WARNING: this doc is 390 days old, verify against upstream]
    Title: Pages Router — Legacy Routing
    Updated: 2025-04-10 (390 days ago, outdated)
    ...
```

### 6.3 MCP Tool Response Schema

3 つの MCP tools の JSON schema を定義する (設計判断 #11)。`polydocs serve` の stdio transport で実行される MCP server (`polydocs-presentation` の mcp/ mod)。

**3 tool に絞った設計判断 (REQ-002 の `add` tool 除外理由)**: 要件定義書 REQ-002 の受入基準には `search` / `read` / `list_libraries` / `add` の 4 ツールが記載されているが、v1 MCP server では `add` を意図的に除外して 3 tool 構成とした。理由は以下の 3 点: (1) **tool 選択の誤り軽減**: Anthropic ガイドラインは agent が迷わない tool 数として 5 以下を推奨しており、runtime での `add` 呼出しが意図せず発動するリスクを減らす。(2) **責務の明確化**: `add` はユーザーが CLI で実行する indexing 操作であり、agent が runtime にドキュメントを追加 index する usecase は稀。agent 向け MCP tools は retrieval 専用に絞る設計が適切。(3) **副作用リスク**: `polydocs serve` 起動中に `add` を呼び出すとファイル書き込みが並行し、WAL モードでも意図しない index 中断やロック競合が生じやすい。v2 で需要が確認された場合に `add` tool の追加を検討するが、スコープ拡大によるロック競合・テスト複雑度の増大に注意が必要。

#### `search` tool

**入力スキーマ:**
```json
{
  "query": "string (必須)",
  "library": "string (省略可、省略時は全 library 検索)",
  "limit": "integer (省略可、デフォルト 5、最大 20)",
  "mode": "enum: hybrid | keyword | semantic (省略可、デフォルト hybrid)"
}
```

**レスポンス (MCP content の text フィールド内の JSON 構造):**
```json
{
  "results": [
    {
      "library": "nextjs",
      "path": "app-router/routing.md",
      "chunk_index": 3,
      "title": "App Router — Routing Fundamentals",
      "url": "https://nextjs.org/docs/app/building-your-application/routing",
      "content": "[updated: 2026-03-15, 70 days ago, recent]\n\n... chunk text ...",
      "last_updated": "2026-03-15",
      "age_days": 70,
      "staleness_band": "recent",
      "is_latest": true,
      "commits_behind": 0,
      "function_signatures": ["export default function Page({ params })"],
      "score": 0.923
    }
  ]
}
```

#### `read` tool

**入力スキーマ:**
```json
{
  "library": "string (必須)",
  "doc_id_or_title": "string (必須)"
}
```

**レスポンス:** 対象ドキュメントの全 chunk を結合したテキスト + citation metadata。

#### `list_libraries` tool

**入力スキーマ:** なし (引数不要)

**レスポンス:**
```json
{
  "libraries": [
    {
      "name": "nextjs",
      "version": "15",
      "chunk_count": 6234,
      "last_indexed": "2026-05-24T10:30:00Z",
      "commits_behind": 0
    }
  ]
}
```

---

## 7. 外部インターフェース

### 7.1 外部システム連携一覧

| ID | 連携先 | プロトコル | 方向 | 概要 |
|---|---|---|---|---|
| IF-001 | GitHub (HTTPS) | HTTPS + git protocol | 受信 | docs リポジトリの sparse checkout、`git ls-remote` によるリモート HEAD 取得 |
| IF-002 | MCP client (Claude Code / Cursor / Cline / Codex) | stdio JSON-RPC (MCP spec 2025-11-25+) | 双方向 | `initialize` ハンドシェイク → tools/list → tools/call の標準フロー |
| IF-003 | asciidoctor (Ruby subprocess) | `std::process::Command` | 呼出 (subprocess) | `.adoc` ファイルを XML/HTML に変換。MIT ライセンス、GPL 汚染回避 (RISK-005) |
| IF-004 | docutils (Python subprocess) | `std::process::Command` | 呼出 (subprocess) | `.rst` の複雑な directive を処理する fallback。BSD ライセンス |
| IF-005 | GitHub Release (配布) | HTTPS | 送信 (CI publish) | prebuilt binary の 5 matrix (macOS x86_64/arm64, Linux x86_64/arm64, Windows x86_64) を GitHub Actions で cross-compile して配布 |
| IF-006 | Homebrew tap (lihs-ie/polydocs) | Homebrew formula | 送信 (CI publish) | `brew install lihs-ie/polydocs/polydocs` でインストール |
| IF-007 | crates.io | cargo | 送信 (CI publish) | `cargo install polydocs` (dev 用途) |
| IF-008 | GitHub API (preset validate) | REST (HTTPS) | 送信 | `polydocs preset-validate` 時に docs_path / branch 現存確認。rate limit 対策で GITHUB_TOKEN 推奨 |
| IF-009 | Anthropic API (eval harness) | HTTPS REST | 送信 (オプション) | LLM-as-judge による eval 採点。API key 不要の keyword overlap 評価で代替可 |

### 7.2 search リクエスト フルフロー sequence

```mermaid
sequenceDiagram
  participant Client as MCP Client<br>(Claude Code / Cursor)
  participant MCPServer as polydocs MCP Server<br>(polydocs-presentation mcp/ mod)
  participant SearchHandler as Hybrid Search Handler<br>(polydocs-domain)
  participant DAL as DAL<br>(polydocs-infrastructure dal/ mod)
  participant FTS5 as SQLite FTS5
  participant VecStore as sqlite-vec<br>(VectorStore impl)
  participant Embedder as Embedder<br>(polydocs-infrastructure embed/ mod)
  participant Staleness as Staleness Calculator

  Client->>MCPServer: tools/call: search(query, library?, limit?, mode?)
  MCPServer->>SearchHandler: search_request(query, options)

  par FTS5 BM25 検索
    SearchHandler->>DAL: fts5_search(query, library?)
    DAL->>FTS5: SELECT ... USING fts5 WHERE ... MATCH ?
    FTS5-->>DAL: BM25 ranked results
    DAL-->>SearchHandler: [(doc_id, bm25_score)]
  and Vector 検索
    SearchHandler->>Embedder: embed(query) → vec[384]
    Embedder-->>SearchHandler: query_vector
    SearchHandler->>DAL: vector_search(query_vector, library?)
    DAL->>VecStore: SELECT doc_id, distance FROM documents_vec WHERE embedding MATCH ?
    VecStore-->>DAL: ANN results
    DAL-->>SearchHandler: [(doc_id, vector_score)]
  end

  SearchHandler->>SearchHandler: RRF fusion(bm25_results, vector_results) → top-N doc_ids
  SearchHandler->>DAL: fetch_chunks(top_N_doc_ids)
  DAL->>FTS5: SELECT * FROM documents WHERE id IN (...)
  FTS5-->>DAL: chunk records
  DAL-->>SearchHandler: chunks with metadata

  SearchHandler->>Staleness: calculate_staleness(chunks)
  Staleness->>DAL: get_last_synced_sha(library)
  DAL-->>Staleness: last_synced_sha
  Staleness-->>SearchHandler: age_days, staleness_band, is_latest, commits_behind per chunk

  SearchHandler-->>MCPServer: SearchResponse (chunks + metadata)
  MCPServer-->>Client: MCP tools/call response (JSON + rendered text with [updated: ...] prefix)
```

---

## 8. 概念 ER 図

6 テーブルの関係を示す。ER エンティティ ID は CONVENTIONS.md の `DB-` プレフィックスに従う。

```mermaid
erDiagram
  DB-LIBRARIES {
    TEXT name PK "library 識別子 (例: nextjs)"
    TEXT repo "GitHub リポジトリ URL"
    TEXT branch "対象 branch"
    TEXT docs_path "docs サブディレクトリ"
    TEXT base_url "ドキュメント URL ベース"
    TEXT last_synced_sha "前回 index 時 HEAD SHA"
    TIMESTAMP last_synced_at "前回 index 日時"
    INTEGER staleness_fresh_days "fresh 閾値 (デフォルト 30)"
    INTEGER staleness_recent_days "recent 閾値 (デフォルト 180)"
    INTEGER staleness_stale_days "stale 閾値 (デフォルト 365)"
  }

  DB-DOCUMENTS {
    INTEGER id PK "AUTOINCREMENT"
    TEXT library FK "→ DB-LIBRARIES.name"
    TEXT path "ファイルパス (docs_path 相対)"
    INTEGER chunk_index "chunk 連番 (0 origin)"
    TEXT title "chunk タイトル"
    TEXT content "chunk 本文"
    TEXT url "ドキュメント URL"
    INTEGER line_start "chunk 開始行 (blame 範囲)"
    INTEGER line_end "chunk 終了行 (blame 範囲)"
    TIMESTAMP last_updated "chunk 行範囲の git blame 由来"
    TEXT function_signatures "JSON array (nullable)"
  }

  DB-DOCUMENTS_FTS {
    TEXT title "FTS5 indexed"
    TEXT content "FTS5 indexed"
    TEXT library "UNINDEXED"
    INTEGER doc_id "UNINDEXED → DB-DOCUMENTS.id"
  }

  DB-DOCUMENTS_VEC {
    INTEGER doc_id PK "→ DB-DOCUMENTS.id"
    FLOAT_384 embedding "all-MiniLM-L6-v2 384 dim vector"
  }

  DB-BLAME_CACHE {
    TEXT library PK "→ DB-LIBRARIES.name (複合 PK)"
    TEXT file_path PK "ファイルパス (複合 PK)"
    TEXT commit_sha PK "cache 時点のファイル HEAD SHA (複合 PK)"
    TEXT blame_json "JSON: {line_number: {sha, author_time}}"
    TIMESTAMP cached_at "キャッシュ日時"
  }

  DB-METRICS_EVENTS {
    INTEGER id PK "AUTOINCREMENT"
    TEXT event_type "search / index / sync / error"
    TEXT library "対象 library (nullable)"
    INTEGER latency_ms "処理時間 (ms)"
    TEXT status "success / error / fallback"
    TEXT error_kind "エラー種別 (nullable)"
    TIMESTAMP timestamp "記録日時 (DEFAULT CURRENT_TIMESTAMP)"
  }

  DB-LIBRARIES ||--o{ DB-DOCUMENTS : "has chunks"
  DB-DOCUMENTS ||--|| DB-DOCUMENTS_FTS : "FTS5 index (trigger sync)"
  DB-DOCUMENTS ||--o| DB-DOCUMENTS_VEC : "vector index (Writer explicit)"
  DB-LIBRARIES ||--o{ DB-BLAME_CACHE : "caches blame for"
  DB-LIBRARIES ||--o{ DB-METRICS_EVENTS : "records events for"
```

**FTS5 / sqlite-vec / documents の同期戦略**: FTS5 virtual table と sqlite-vec virtual table は documents への INSERT/UPDATE/DELETE で自動同期されない。v1 では以下の 2 段構えで同期する:

1. **documents_fts の同期 (SQLite trigger)**: documents への INSERT/UPDATE/DELETE をトリガーにして documents_fts を自動同期する。FTS5 external content table 構成で trigger を定義する:
   ```sql
   CREATE TRIGGER documents_ai AFTER INSERT ON documents BEGIN
     INSERT INTO documents_fts(rowid, title, content, library, doc_id)
     VALUES (new.id, new.title, new.content, new.library, new.id);
   END;
   CREATE TRIGGER documents_ad AFTER DELETE ON documents BEGIN
     INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
     VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
   END;
   ```
2. **documents_vec の同期 (Writer stage 明示書き込み)**: sqlite-vec は FTS5 と異なり trigger 内での INSERT をサポートしないため、Infrastructure trait `DocStore::write(chunk, embedding)` (polydocs-infrastructure dal/ mod で impl) が `documents` / `documents_fts` (trigger 経由) / `documents_vec` への書き込みを **1 transaction** にまとめる形で明示的に呼び出す。Writer stage のみが vec table を更新し、他からの直接書き込みは行わない。

### 8.1 インデックス設計

| テーブル | INDEX / TRIGGER | 用途 |
|---|---|---|
| `documents` | `UNIQUE(library, path, chunk_index)` | 重複 chunk 防止、upsert キー |
| `documents` | `INDEX(library)` | library 絞り込み検索 |
| `documents_fts` | FTS5 自動 index (title, content) | BM25 全文検索 |
| `documents_fts` | AFTER INSERT/DELETE trigger on `documents` | documents_fts を documents と自動同期 (external content table 構成) |
| `documents_vec` | sqlite-vec 自動 ANN index | vector 近似最近傍検索 |
| `blame_cache` | `PRIMARY KEY(library, file_path, commit_sha)` | O(1) キャッシュ lookup |
| `metrics_events` | `INDEX(timestamp)` | 時系列集計 |

### 8.2 blame_cache の設計方針 (設計判断 #6, #7)

`git blame` を chunk 単位で呼ぶ naive 実装は `100 chunks/sec` (REQ-NF-003) を満たせない。file 単位で `git blame --porcelain --line-porcelain <file>` を 1 回実行し、全行の `{sha, author_time}` を `blame_json` に保存する **amortize 実装**を採用する。

- **DB 永続キャッシュ**: `blame_cache` table (PK: library, file_path, commit_sha) に保存
- **in-memory LRU キャッシュ**: `lru` crate で 1000 file 容量を保持し、DB アクセスを削減
- **staleness 計算 timing**: `last_updated` (chunk 行範囲の最終編集 commit) は index/sync 時に DB に永続保存。`age_days` / `staleness_band` / `is_latest` / `commits_behind` は search 時に動的計算 (sub-ms オーバーヘッド) (設計判断 #7)
- **blame timeout**: file あたり 10 秒の timeout を設定し、timeout 時は `last_updated` を file の最新 commit (git log) にフォールバックして `metrics_events` に記録
- **blame_cache GC 戦略**: PK が `(library, file_path, commit_sha)` であるため、同一ファイルの commit 進行で行が単調増加する。`polydocs sync` 完了時に **最新の commit_sha 以外の古い行を削除**する (`DELETE FROM blame_cache WHERE library = ? AND file_path = ? AND commit_sha != ?`) ことでストレージ肥大化を防ぐ。GC は sync 完了トランザクション内で実行し、in-memory LRU は sync 完了時に invalidate する。

---

## 9. 共通処理方針

### 9.1 認証・認可

polydocs はローカル tool として動作するため、認証機能は持たない。ただし以下の制御を行う:

- **GitHub token**: `GITHUB_TOKEN` 環境変数または OS キーチェーンから取得。設定ファイルにプレーンテキストで保存しない (REQ-NF-022)
- **origin allowlist**: `~/.polydocs/allowlist.yaml` で trust origin を管理。preset registry に登録済みの origin はデフォルトで allowlist に含まれる (SD-011)
- **ローカルデータ境界**: index 済みドキュメントデータを外部 API / cloud に送信しない。embedding 計算はローカルモデルのみ (REQ-NF-021)

### 9.2 エラーハンドリング (設計判断 #13)

**二層エラーモデル**を採用する:

| レイヤー | crate | ライブラリ | 方針 |
|---|---|---|---|
| Domain / Infrastructure | polydocs-domain / polydocs-infrastructure | `thiserror` | 型安全な domain error enum。エラー種別を明示 |
| Presentation / UseCase | polydocs-presentation / polydocs-use-case | `anyhow` | ユーザー向けコンテキスト付きエラーメッセージ |

**Per-stage fallback 方針:**

| 障害 | fallback |
|---|---|
| parse error | chunk 単位で隔離して継続。失敗ファイルを `metrics_events` に `error` として記録 |
| blame timeout (10 秒) | `last_updated` を file の最新 commit (git log) で代替。metrics に `fallback` を記録 |
| embedding model ロード失敗 | FTS5 only 検索で自動継続 (REQ-NF-012)。`staleness_band` には影響なし |
| sqlite-vec 未対応環境 | `polydocs serve` 起動時 health check で `CREATE VIRTUAL TABLE _vec_health_check USING vec0(val FLOAT[1])` を試行し、失敗した場合に FTS5 only degraded モードで起動。WARN ログ出力 + `polydocs list` に `[vector: unavailable]` を表示 |
| FTS5 syntax error | 記号を自動 tokenize して再実行。エラーをユーザーに透過しない (REQ-NF-030) |

**CLI エラーメッセージ方針**: エラー発生時に原因・影響範囲・推奨アクションを 3 行以内で表示する (REQ-NF-030)。

### 9.3 ロギング (設計判断 #3 関連)

- **ライブラリ**: `tracing` + `tracing-subscriber`
- **フォーマット**: JSON 構造化ログ (デフォルト)。`POLYDOCS_LOG_FORMAT=text` でヒューマンリーダブル切替
- **ログレベル**: `POLYDOCS_LOG=error|warn|info|debug|trace` 環境変数で制御 (デフォルト `info`)
- **必須フィールド**: `timestamp` / `level` / `library` (該当時) / `event_type` / `latency_ms` (search/index 時)
- **search リクエスト**: 全 search の latency を `metrics_events` table にも記録 (REQ-NF-050)
- **indexing 失敗**: ファイル名・エラー種別付きで記録 (REQ-NF-051)

### 9.4 バリデーション

- **preset schema**: `serde_yaml_ng` + `validator` crate で preset YAML を検証。必須フィールド (repo / branch / docs_path) が欠落した場合はロード失敗
- **CLI 入力**: `clap` の型安全 derive で invalid argument を起動時に検出
- **MCP ツール引数**: `serde_json` でスキーマ検証。invalid argument は MCP error response として返却
- **URL バリデーション**: allowlist 外 URL のクローン前にユーザー確認を必須とする (SD-011、REQ-NF-020)

### 9.5 DIP 遵守方針

polydocs は Dependency Inversion Principle (DIP) を全 crate 間で厳守する。

**Interface Ownership Rule**

trait (interface) は caller (Domain) が所有し、implementor (Infrastructure) は trait を import して `impl` のみを提供する。`polydocs-domain` (Domain) が全 trait を所有し、Infrastructure crate (`polydocs-infrastructure`) は自分の実装モジュールを定義するだけである。

| trait | 所有 crate (Domain) | impl crate (Infrastructure) / mod |
|---|---|---|
| `VectorStore` | polydocs-domain | polydocs-infrastructure (dal/ mod) |
| `DocStore` | polydocs-domain | polydocs-infrastructure (dal/ mod) |
| `Cloner` | polydocs-domain | polydocs-infrastructure (git/ mod) |
| `Parser` | polydocs-domain | polydocs-infrastructure (parsers/ mod) |
| `Chunker` | polydocs-domain | polydocs-domain 内 impl (純粋ロジック、外部 IO 無し) |
| `Embedder` | polydocs-domain | polydocs-infrastructure (embed/ mod) |
| `Writer` | polydocs-domain | polydocs-infrastructure (dal/ mod) |
| `GitClient` | polydocs-domain | polydocs-infrastructure (git/ mod) |

**依存方向**

Infrastructure → Domain の一方向のみ許可。Domain crate (`polydocs-domain`) から Infrastructure crate (`polydocs-infrastructure`) への依存は禁止。§3.2 クレート依存関係図の矢印方向がこれを表す。

**DI (Dependency Injection)**

composition root である `polydocs-presentation` (cli/ mod / mcp/ mod) の main 関数で concrete impl を生成し、`Arc<dyn VectorStore>` / `Arc<dyn DocStore>` 等として UseCase / Domain レイヤーへ inject する。UseCase / Domain のコードは trait 越しにのみ Infrastructure と通信し、concrete 型を直接参照しない。

**テスト容易性**

各 Infrastructure trait に対して `tests/` ディレクトリに mock impl を実装可能。Domain / UseCase のユニットテストは concrete の SQLite / git / candle に依存せず、mock impl を inject して高速に実行できる。

---

## 10. 非機能設計方針

### 10.1 性能 (REQ-NF-001〜REQ-NF-006)

性能目標は 60,000 chunk 規模 (10 library × 6,000 chunks/library) を基準とする。

| 指標 | 目標値 | 実現手段 |
|---|---|---|
| search latency p95 (FTS5 only) | **100ms 以下** (REQ-NF-001) | SQLite FTS5 BM25 の高速 inverted index、WAL モード、`blame_cache` による staleness sub-ms 計算 |
| search latency p95 (hybrid) | **200ms 以下** (REQ-NF-002) | FTS5 + sqlite-vec の並行実行、RRF は O(N log N) でスコア統合 |
| index throughput | **100 chunks/sec 以上** (REQ-NF-003) | 5-stage pipeline の file 単位並列実行 (rayon)、file 単位 `git blame --porcelain` amortize キャッシュ (chunk 単位 blame は禁止) |
| MCP search throughput | **600 req/min 以上** (REQ-NF-004) | tokio multi-thread scheduler、SQLite WAL モードによる concurrent read |
| diff index 所要時間 | full rebuild の **20% 以下** (REQ-NF-005) | path-filter diff で変更ファイルのみ再 index、未変更ファイルは `UNIQUE(library, path, chunk_index)` で upsert skip |
| retrieval top1 hit rate | v1: FTS5 only baseline 比 **+5pt 以上** / v1.1+: **95% 以上** (REQ-NF-006) | Hybrid 検索 (FTS5 BM25 + all-MiniLM-L6-v2 vector) + RRF。v1 は点推定改善を確認し、95% 以上の達成主張は v1.1+ の拡張 benchmark に延期 |

**embedding モデル初回ロード**: all-MiniLM-L6-v2 (~80MB) は初回 `polydocs serve` または `polydocs add` 時にダウンロード・キャッシュ。`--no-embed` フラグで FTS5 only モードを明示的に有効化し、embedding なし環境でも動作保証 (RISK-002)。embedding はローカルで実行され、cloud への送信はない (REQ-NF-021)。

### 10.2 スケーラビリティ

polydocs はローカル single-process tool のため、水平スケールは設計対象外。以下の垂直スケール対応を行う:

- **並列度**: OS の論理 CPU 数まで rayon スレッドプールをスケールアップ
- **大規模 repo**: sparse checkout (docs_path のみ) で clone コストを最小化 (RISK-010 対応)
- **blame I/O**: file 単位 LRU キャッシュ (1000 file) + DB 永続キャッシュで git I/O を削減
- **SQLite 上限目安**: 60,000 chunk 規模を主要ターゲット。100,000 chunk 以上では search latency の degradation が想定されるため、eval harness で計測して次版で対処

### 10.3 可用性

polydocs はローカル tool のため SLA 設定は不要。以下の degraded mode 設計で継続可用性を確保する:

| 障害シナリオ | degraded mode |
|---|---|
| embedding model 読み込み失敗 | FTS5 only モードで search 継続 (REQ-NF-012) |
| sqlite-vec 未対応環境 | FTS5 only degraded モードで起動 |
| github.com 接続断 | 既存 index で offline 検索継続 (`--offline` フラグ) |
| MCP server プロセス異常終了 | systemd / launchd 設定ドキュメントを提供。再起動後 30 秒以内に search 応答可能 (REQ-NF-010) |
| index 途中クラッシュ | SQLite トランザクション + WAL モードでロールバック保証。部分破損 index は残らない (REQ-NF-011) |

### 10.4 セキュリティ設計方針 (REQ-NF-020〜029)

| 要件 | 設計手段 | 関連 SD |
|---|---|---|
| REQ-NF-020: 任意 URL クローン時のユーザー承認 | `~/.polydocs/allowlist.yaml` に trust origin を管理。preset registry 登録済み origin はデフォルト allowlist 追加。`polydocs trust add <origin>` コマンドで allowlist 管理 (SD-011) | SD-011 |
| REQ-NF-021: ローカルデータ境界の保持 | index 済みドキュメントを外部 API / cloud に送信しない。embedding 計算はローカルモデル (all-MiniLM-L6-v2、polydocs-infrastructure embed/ mod で実行) のみ実行。`--offline` フラグで外部アクセスを完全遮断 (SD-010) | SD-010, SD-005 |
| REQ-NF-022: GitHub token 管理 | `GITHUB_TOKEN` 環境変数または OS キーチェーン (`security` / `secret-tool` 経由) からのみ取得。設定ファイル (`~/.config/polydocs/config.toml`) にプレーンテキストで保存する API は提供しない | SD-011 |
| subprocess 引数 escape | asciidoctor / docutils subprocess 呼び出し時は `std::process::Command` に引数をシェル文字列ではなく配列で渡し、shell injection を防止 (polydocs-infrastructure parsers/ mod で実装) | SD-001 |
| SBOM 生成 | `cargo sbom` または `cargo cyclonedx` で SBOM を GitHub Release に添付し、依存ライブラリの license / CVE 追跡を可能にする | SD-002 |
| ライセンス境界 | Cargo 依存は MIT / Apache-2.0 / BSD / MPL-2.0 系のみ。GPL 系は subprocess 限定 (RISK-005) | SD-001 |

### 10.5 ユーザビリティ設計方針 (REQ-NF-030〜039)

| 要件 | 設計手段 | 関連 SD |
|---|---|---|
| REQ-NF-030: CLI エラーメッセージの明確性 | エラー発生時に原因・影響範囲・推奨アクションを 3 行以内で表示。`anyhow::Context` で context を連結しユーザー向けメッセージを整形。FTS5 syntax error は透過せず自動 tokenize で再実行 | SD-005, SD-009 |
| REQ-NF-031: MCP 設定自動生成 | `polydocs setup --editor <claude-code\|cursor\|cline\|codex>` が各エディタの MCP 設定ファイル (`.claude/settings.json` 等) に `polydocs serve` (polydocs-presentation mcp/ mod) エントリを自動追記 | SD-002 |
| REQ-NF-032: インストール完了から初回 search まで 5 ステップ以内 | (1) `brew install lihs-ie/polydocs/polydocs` または prebuilt binary DL → (2) `polydocs add nextjs` (polydocs-presentation cli/ mod) → (3) `polydocs setup --editor claude-code` → (4) エディタ再起動 → (5) Claude Code で `@polydocs search Next.js routing` 確認。Rust toolchain インストールは不要 (prebuilt binary) | SD-002, SD-004 |
| verbose / quiet モード | `POLYDOCS_LOG=debug` で詳細ログ、`--quiet` フラグで最小出力。`polydocs search` (polydocs-presentation cli/ mod) の `--format json` で機械可読出力を提供 | SD-005, SD-012 |
| man page / CLI help | `polydocs help <subcommand>` で各コマンドのインラインヘルプ表示。`man polydocs` 用 man page を GitHub Release に同梱 (gzip) | SD-002 |

### 10.6 互換性設計方針 (REQ-NF-040〜049)

| 要件 | 設計手段 | 関連 SD |
|---|---|---|
| REQ-NF-040: Rust 1.88+ (dev) / end user 無依存 | dev: `rust-toolchain.toml` で Rust 1.88+ を固定 (`rmcp` 1.7.0 の proc-macro dependency に追従、 ADR-001 v3.0.0)。end user: prebuilt binary を直接実行 (Homebrew / GitHub Release / cargo install 経由、polydocs-presentation + polydocs-use-case + polydocs-domain + polydocs-infrastructure workspace、 全 crate `publish = false`) | SD-002 |
| REQ-NF-041: MCP プロトコル 2025-06-18 以降対応 | `rmcp` 1.7.0 で MCP spec 2025-11-25 (現行) に準拠。polydocs-presentation mcp/ mod で実装。設定ファイルに `mcp_spec_version` を明記し、spec 更新時に互換 test を CI で実行 | SD-002 |
| REQ-NF-042: OS matrix | macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64 の 5 matrix で CI cross-compile。**Windows**: systemd / launchd が存在しないため、プロセス常駐は Windows Task Scheduler または Service Control Manager (SCM) を使った設定ドキュメントを別途提供する (REQ-NF-010 の Windows 対応)。バイナリ: `polydocs` (cli/ mod) / `polydocs-mcp` (mcp/ mod) | SD-002 |
| MCP Streamable HTTP | v2 以降で検討。v1 は stdio transport のみ実装 | SD-002 |

### 10.7 可観測性設計方針 (REQ-NF-050〜059)

| 要件 | 設計手段 | 関連 SD |
|---|---|---|
| REQ-NF-050: search latency logging | 全 search の latency を `metrics_events` table に記録 (event_type='search', latency_ms, status)。`polydocs metrics` (polydocs-presentation cli/ mod) で参照可能 | SD-012 |
| REQ-NF-051: indexing failure tracking | parse 失敗・ネットワークエラーをファイル名・エラー種別付きで `metrics_events` に記録 (event_type='index', status='error', error_kind)。`polydocs metrics` の JSON 出力に含める。polydocs-infrastructure parsers/ / git/ mod でエラー記録 | SD-012 |
| REQ-NF-052: Prometheus 互換 metrics 出力 | `polydocs metrics --format prometheus` で Prometheus テキスト exposition format を出力。`metrics_events` table から集計した以下の指標を exposition: `polydocs_search_total`、`polydocs_search_latency_ms_p95`、`polydocs_index_errors_total`、`polydocs_chunks_total{library}` | SD-012 |
| 構造化ログ (tracing) | `tracing` crate で JSON 構造化ログを出力。`POLYDOCS_LOG_FORMAT=text` でヒューマンリーダブル切替。必須フィールド: timestamp / level / library / event_type / latency_ms | SD-012, §9.3 |

### 10.8 テスト戦略 (設計判断 #15)

**方針**: TDD 厳守 (Red-Green-Refactor 100%) + 80%+ coverage。

| テストレベル | ツール | 対象 | 実行タイミング |
|---|---|---|---|
| ユニットテスト | `cargo test` (`#[cfg(test)]`) | domain logic / parser / chunker / staleness 計算 | 毎コミット (CI) |
| 統合テスト | `tests/` ディレクトリ | 5-stage pipeline E2E / SQLite 実 DB / MCP server 応答 | 毎コミット (CI) |
| eval harness (benchmark) | `polydocs eval` (内蔵) | 20 質問 × 5 library の top1 hit rate / latency | nightly cron、PR マージ前に手動実行 |
| ベンチマーク | criterion | search latency p95 / indexing throughput | nightly cron |

eval harness は REQ-005 (top1 hit rate 95%+) および REQ-NF-001/002 (latency) の達成確認に使用する。詳細なテストケース設計は 07-test-specification (別文書) に委譲する。

**staleness 計算のテスト方針 (REQ-013)**: staleness 計算は `chrono::Utc::now()` による現在時刻比較を含むため、unit test では時刻依存が問題となる。`#[cfg(test)]` モジュール内で `chrono` の時刻を dependency injection (関数引数または trait injection) で差し込み、固定時刻で staleness_band / age_days を検証する設計を採用する。

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review HIGH 8 + MEDIUM 5 反映 → iter 2 review approve: [HIGH-1] crate 名修正 (mdxjs-rs→mdxjs 1.0.4, rst-parser→rst_parser 0.4.2, MCP SDK は rmcp 1.7.0) + 全 crate に確定 version 併記 (candle-core 0.10.2, pulldown-cmark 0.13.4, tree-sitter-haskell 0.23.1, git2 0.21, lru 0.18, sqlite-vec =0.1.10-alpha.4)。[HIGH-2] §10 に 10.4 セキュリティ / 10.5 ユーザビリティ / 10.6 互換性 / 10.7 可観測性 設計方針セクションを新規追加 (REQ-NF-020〜052 trace 拡充)。[HIGH-3] FTS5/sqlite-vec/documents 同期戦略を §8 ER 図注釈 + §8.1 INDEX 表に明記 (trigger + Writer 明示呼出)。[HIGH-4] SD-005 に RRF 計算式 `score = α/(k+fts_rank) + β/(k+vec_rank)` + α=1.0/β=1.0/k=60 default + SD-006 grid search 手順追加。[HIGH-5] CLI 表に `polydocs eval` 追加。[HIGH-6] CLI 表に `polydocs trust` 追加 (計 10 commands + serve)。[HIGH-7] §1.1 の REQ-NF 番号表記を「REQ-NF-001〜052、計 18 件、6 カテゴリ」に修正。[HIGH-8] §6.3 に 3 MCP tool に絞った設計判断 rationale 段落追加 (REQ-002 の add tool 除外理由)。MEDIUM: §3.2 polydocs-mcp→polydocs-preset 依存削除 (MEDIUM-3)、sqlite-vec alpha 採用リスク注記 (MEDIUM-1)、rayon/tokio stage 別分担明示 (MEDIUM-4)、§8.2 blame_cache GC 戦略追加 (MEDIUM-6)、sqlite-vec 未対応環境 health check 検出方法明記 (MEDIUM-7)。iter 2 reviewer 判定: CRITICAL/HIGH 0 / MEDIUM 3 / LOW 4 (PR fix 吸収可) で approve。status: review → approved |
| 1.2.0 | 2026-05-24 | lihs | DIP audit (layered-architecture-dip skill) で発見した違反 3 件を反映: [DIP-1] VectorStore / DocStore 等の DAL trait を polydocs-dal (Infrastructure) → polydocs-core (Domain) に所有移動 (§3.1 構成図 / §4.2 crate 表 / §4.4 DAL 抽象レイヤーを更新)、impl のみ polydocs-dal に残置。[DIP-2] §5.1 5-stage pipeline 表で trait 所有を polydocs-core (Domain) に統一、impl crate を明示 (Cloner→polydocs-git / Parser→polydocs-parsers / Chunker→polydocs-core 内 / Embedder→polydocs-embed / Writer→polydocs-dal)。[DIP-3] §3.2 crate 依存図の矢印を「Infrastructure → Domain」方向に統一 (Domain は他 crate に依存しない)、DIP 準拠注記を明記。[追加] §9.5 「DIP 遵守方針」セクション新規追加 (Interface Ownership Rule / 依存方向 / DI / テスト容易性)。status: approved → review → approved (iter 3 reviewer 判定: DIP audit checklist 全 check Pass、 CRITICAT/HIGH 0、 MEDIUM 2 / LOW 3 は PR fix 吸収可、 approve 確定) |
| 1.3.0 | 2026-05-25 | lihs | 技術スタックの最新版反映 (crates.io 2026-05-25 時点調査ベース): [VER-1] §4.2 crate 表 / §4.3 詳細表で minor 表記 (1.x / 0.x) を具体的な minor まで確定: tokio 1.52 / rayon 1.12 / clap 4.6 / validator 0.20 / tracing 0.1 / tracing-subscriber 0.3 / tree-sitter 0.26 / criterion 0.8。[VER-2] thiserror 1.x → **2.0** にメジャーアップ (新規実装着手のため breaking change のコスト無し、 §4.3 詳細表 + §9.2 二層エラーモデル表記更新)。[VER-3] serde_yaml が dtolnay によって `0.9.34+deprecated` で archive されたため、 API ほぼ互換の **serde_yaml_ng 0.10** (acatton 製 fork) に置換 (§4.2 polydocs-preset の依存欄 + §4.3 詳細表 + §9.4 バリデーション)。[VER-4] §4.2 / §4.3 に **rusqlite 0.39** と **tokenizers 0.23.1** を明示追加 (polydocs-dal の SQLite アクセス基盤 / polydocs-embed の tokenizer は既に依存していたが version 未記載だった)。[VER-5] sqlite-vec は ADR-003 の `=0.1.10-alpha.4` 厳格 pin を維持 (crates.io 上 alpha.4 が依然最新の alpha 系列、 stable は 0.1.9 にとどまる)。[VER-6] candle-core 0.10.2 / pulldown-cmark 0.13.4 / mdxjs 1.0.4 / rst_parser 0.4.2 / rmcp 1.7.0 / git2 0.21 / lru 0.18 / tree-sitter-haskell 0.23.1 は最新と一致のため変更なし。 status: approved (技術スタックの version 表記更新のみで設計判断・REQ trace に影響なし、 review 不要で direct approved 維持) |
| 1.4.0 | 2026-05-25 | lihs | crate 命名を Layer 名と統一: 8 crate → **4 crate** (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。[RENAME-1] crate 統合: `polydocs-cli` + `polydocs-mcp` → `polydocs-presentation` (内部 mod: `cli/` + `mcp/`、[[bin]] × 2: `polydocs` / `polydocs-mcp`)。[RENAME-2] `polydocs-preset` → `polydocs-use-case` (Layer 名に統一)。[RENAME-3] `polydocs-core` → `polydocs-domain` (DIP ADR-001 v2.0.0 と整合)。[RENAME-4] `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git` → `polydocs-infrastructure` の内部 mod (`dal/` / `parsers/` / `embed/` / `git/`)。§3.1 構成図・§3.2 依存図（4 ノード化）/ §4.2 crate 表（4 行化、内部 mod カラム追加）/ §4.4 Infrastructure 抽象レイヤー / §5.1 5-stage pipeline 表 (impl crate に内部 mod 併記) / §6.1 CLI コマンド表 / §6.3 MCP server 注記 / §7.2 sequence diagram / §8.2 Writer trait / §9.2 エラーハンドリング (polydocs-domain/infrastructure で統一) / §9.5 DIP 遵守方針 (trait 所有表を 4 行化、impl crate に mod 併記) に修正。DIP CI check 対象を `grep '^polydocs-' crates/polydocs-domain/Cargo.toml` に変更。ADR-001 v2.0.0 / ADR-002 v1.1.0 / ADR-003 v1.0.1 と整合。status: approved (Layer 名と crate 名の統一で命名規則が明快化、試験作成時のファイル・mod path が domain.rs/use_case.rs/infrastructure.rs のように自然になり、保守性向上) |

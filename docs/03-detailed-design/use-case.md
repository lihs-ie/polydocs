---
title: 詳細設計書 — use-case (polydocs)
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# 詳細設計書 — ユースケース層 (polydocs)

## 1. はじめに

### 1.1 目的

本文書は、polydocs の Application 層 (`polydocs-use-case` crate を中心とした Use Case 群) の詳細設計を定義する。Domain 層のビジネスロジック (trait + service) を組み合わせて 10 の User-facing Use Case を実現し、Presentation 層 (CLI および MCP server、`polydocs-presentation` crate) と Domain 層の仲介を担う。

### 1.2 設計判断台帳 v2 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 4 | Domain event 無し | §8 イベントディスパッチ |
| 5 | Partial DMMF (illegal states + ROP) | §5 DTO, §9 エラーハンドリング |
| 6 | CLI command 1:1 = 10 UC | §3 ユースケースカタログ |
| 7 | Per-UC error enum | §9 エラーハンドリング + 変換テーブル |
| 8 | Use Case が UnitOfWork を握る | §6 トランザクション境界 |

### 1.3 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) | REQ-001〜REQ-013、UC-001〜UC-010 |
| 上流 | [基本設計書 v1.4.0](../02-system-design/system-design.md) | SD-001〜SD-013 |
| 上流 | [ドメイン層設計書](./domain.md) | Entity / trait / value object 定義 |
| 同層 | [インフラストラクチャ層設計書](./infrastructure.md) | trait 実装 |
| 同層 | [ACL 設計書](./acl.md) | Adapter 詳細 |

---

## 2. 設計方針

### 2.1 レイヤー位置づけ

```mermaid
graph LR
    subgraph Presentation["Presentation Layer (polydocs-presentation)"]
        CLI["cli/ subcommand\n10 commands"]
        MCP["mcp/ stdio JSON-RPC\n3 MCP tools"]
    end

    subgraph Application["Application Layer (polydocs-use-case)"]
        UC["Use Case Handlers\n10 UC"]
        DTO["Input/Output DTOs"]
        UoW["UnitOfWork"]
    end

    subgraph Domain["Domain Layer (polydocs-domain)"]
        Traits["trait ports\nVectorStore / DocStore\nCloner / Parser ...\nUnitOfWork"]
        Services["Domain Services\nHybridSearchService\nStalenessCalculator\nChunkingService"]
        Entities["Entities\nLibrary / Document\nChunk / BlameEntry / Preset"]
    end

    CLI -->|Input DTO| UC
    MCP -->|Input DTO| UC
    UC --> Traits
    UC --> Services
    UC --> Entities
    UC --> UoW
    UC -->|Output DTO| CLI
    UC -->|Output DTO| MCP
    UoW -.->|実装| Traits
```

### 2.2 ユースケース粒度方針 (論点 6)

- CLI command 1:1 = 10 UC の原則
- MCP tools (`search` / `read` / `list_libraries`) は Use Case を **再利用** (新規 UC ではない)
- 各 Use Case は単一の public `execute` async fn のみを持つ
- 共通処理は Domain Service に委譲

### 2.3 Command/Query 分離方針

| 種別 | UC 数 | 方針 |
|---|---|---|
| Command | 6 | 状態変更あり。戻り値は最小限 (identifier / count)。`UnitOfWork` 必須 |
| Query | 4 | 状態変更なし。ドメインモデル経由または直接 DTO を返す。`UnitOfWork` 不要 |

Command: `AddLibrary` / `AddLibraryManual` / `SyncLibrary` / `SetupEditor` / `ManageTrust` / `ValidatePresets`
Query: `ListLibraries` / `Search` / `GetMetrics` / `EvalRetrieval`

---

## 3. ユースケースカタログ

### 3.1 ユースケース一覧

> **CRITICAL-1 対応**: UC ID は [要件定義書 v1.3.0 §5](../01-requirements/requirements-specification.md) の正規 source に従う。
> 「対応 UC (REQ trace)」列は各 Use Case Handler が **カバーする要件定義書 UC** を示す (複数可)。
> DD-101〜DD-111 は本設計書固有の詳細設計 ID。

| ID (DD) | 対応 UC (REQ trace) | 名前 | アクター | 種別 | 入力 DTO | 出力 DTO | 関連要件 |
|---|---|---|---|---|---|---|---|
| DD-101 | UC-001 ドキュメント検索 | `SearchUseCase` | OSS ユーザー / MCP Client | Query | `SearchInput` | `SearchOutput` | [REQ-005](../01-requirements/requirements-specification.md#req-005), [REQ-008](../01-requirements/requirements-specification.md#req-008), [REQ-013](../01-requirements/requirements-specification.md#req-013) |
| DD-102 | UC-002 preset 一括 index | `AddLibraryUseCase` | OSS ユーザー | Command | `AddLibraryInput` | `AddLibraryOutput` | [REQ-001](../01-requirements/requirements-specification.md#req-001), [REQ-004](../01-requirements/requirements-specification.md#req-004) |
| DD-103 | UC-002, UC-003 手動 index | `AddLibraryManualUseCase` | OSS ユーザー | Command | `AddLibraryInput` (url 必須) | `AddLibraryOutput` | [REQ-001](../01-requirements/requirements-specification.md#req-001), [REQ-011](../01-requirements/requirements-specification.md#req-011) |
| DD-104 | UC-004 MCP server 統合, UC-010 metrics | `ListLibrariesUseCase` | OSS ユーザー / MCP Client | Query | `ListLibrariesInput` | `ListLibrariesOutput` | [REQ-002](../01-requirements/requirements-specification.md#req-002), [REQ-012](../01-requirements/requirements-specification.md#req-012), [REQ-013](../01-requirements/requirements-specification.md#req-013) |
| DD-105 | UC-005 自動同期 | `SyncLibraryUseCase` | CI/CD / OSS ユーザー | Command | `SyncLibraryInput` | `SyncLibraryOutput` | [REQ-003](../01-requirements/requirements-specification.md#req-003) |
| DD-106 | UC-004 MCP server 統合 | `SetupEditorUseCase` | OSS ユーザー | Command | `SetupEditorInput` | `SetupEditorOutput` | [REQ-002](../01-requirements/requirements-specification.md#req-002) |
| DD-107 | UC-007 eval, UC-010 metrics | `GetMetricsUseCase` | OSS ユーザー | Query | `GetMetricsInput` | `GetMetricsOutput` | [REQ-006](../01-requirements/requirements-specification.md#req-006), [REQ-012](../01-requirements/requirements-specification.md#req-012) |
| DD-108 | UC-008 preset 生成・検証 | `ValidatePresetsUseCase` | OSS メンテナ / CI | Command | `ValidatePresetsInput` | `ValidatePresetsOutput` | [REQ-004](../01-requirements/requirements-specification.md#req-004) |
| DD-109 | UC-007 eval, UC-009 offline | `EvalRetrievalUseCase` | OSS ユーザー / コントリビューター | Query | `EvalRetrievalInput` | `EvalRetrievalOutput` | [REQ-006](../01-requirements/requirements-specification.md#req-006) |
| DD-110 | UC-003 手動 index (REQ-011 trust 管理) | `ManageTrustUseCase` | OSS ユーザー | Command | `ManageTrustInput` | `ManageTrustOutput` | [REQ-011](../01-requirements/requirements-specification.md#req-011) |
| DD-111 | UC-001, UC-004 MCP read tool | `ReadDocumentUseCase` | OSS ユーザー / MCP Client | Query | `ReadDocumentInput` | `ReadDocumentOutput` | [REQ-002](../01-requirements/requirements-specification.md#req-002), [REQ-008](../01-requirements/requirements-specification.md#req-008) |

> **HIGH-11 対応**: MCP `read` tool は `ReadDocumentUseCase` (DD-111) が担当する。
> `polydocs-presentation` (mcp/) は `search` / `read` / `list_libraries` の 3 tools を提供し、
> それぞれ DD-101 (SearchUseCase) / DD-111 (ReadDocumentUseCase) / DD-104 (ListLibrariesUseCase) を再利用する。
> `add` tool は MCP v1 では除外 (基本設計書 §6.3)。

### 3.2 ユースケース依存関係図

```mermaid
graph LR
    subgraph CommandUC["Command Use Cases (DD)"]
        UC102["DD-102\nAddLibrary\n(UC-002 preset)"]
        UC103["DD-103\nAddLibraryManual\n(UC-002/003 手動)"]
        UC105["DD-105\nSyncLibrary\n(UC-005)"]
        UC106["DD-106\nSetupEditor\n(UC-004)"]
        UC108["DD-108\nValidatePresets\n(UC-008)"]
        UC110["DD-110\nManageTrust\n(UC-003 REQ-011)"]
    end

    subgraph QueryUC["Query Use Cases (DD)"]
        UC101["DD-101\nSearch\n(UC-001)"]
        UC104["DD-104\nListLibraries\n(UC-004/010)"]
        UC107["DD-107\nGetMetrics\n(UC-007/010)"]
        UC109["DD-109\nEvalRetrieval\n(UC-007/009)"]
        UC111["DD-111\nReadDocument\n(UC-001/004 MCP read)"]
    end

    subgraph DomainPorts["Domain Ports (polydocs-domain traits)"]
        DocStore["DocStore"]
        VectorStore["VectorStore"]
        Cloner["Cloner"]
        Parser["Parser/ParserRegistry"]
        Chunker["Chunker"]
        Embedder["Embedder"]
        Writer["Writer"]
        GitClient["GitClient"]
        PresetReg["PresetRegistry"]
        UoW["UnitOfWork"]
    end

    subgraph DomainSvc["Domain Services"]
        Search["HybridSearchService"]
        Staleness["StalenessCalculator"]
        Chunking["ChunkingService"]
    end

    UC101 --> Search
    UC101 --> Staleness
    UC102 --> Cloner
    UC102 --> Parser
    UC102 --> Chunking
    UC102 --> Embedder
    UC102 --> Writer
    UC102 --> GitClient
    UC102 --> PresetReg
    UC102 --> UoW
    UC103 --> Cloner
    UC103 --> Parser
    UC103 --> Chunking
    UC103 --> Embedder
    UC103 --> Writer
    UC103 --> GitClient
    UC103 --> UoW
    UC104 --> DocStore
    UC104 --> Staleness
    UC105 --> Cloner
    UC105 --> Parser
    UC105 --> Chunking
    UC105 --> Embedder
    UC105 --> Writer
    UC105 --> GitClient
    UC105 --> UoW
    UC106 --> DocStore
    UC107 --> DocStore
    UC108 --> PresetReg
    UC109 --> Search
    UC110 --> DocStore
    UC111 --> DocStore
    UC111 --> Staleness
```

---

## 4. Command/Query 設計

### 4.1 Command ユースケース一覧

| DD ID | 名前 | 対応 UC | 副作用 | UnitOfWork |
|---|---|---|---|---|
| DD-102 | `AddLibraryUseCase` | UC-002 preset 一括 index | Library 追加、docs clone・parse・chunk・embed・write | 要 |
| DD-103 | `AddLibraryManualUseCase` | UC-002, UC-003 手動 index | Library 追加、trust チェック (REQ-011)、docs clone・parse・chunk・embed・write | 要 |
| DD-105 | `SyncLibraryUseCase` | UC-005 | 差分 index + last_synced_sha 更新 + blame_cache GC | 要 |
| DD-106 | `SetupEditorUseCase` | UC-004 MCP 設定生成 | エディタ設定ファイルへの polydocs serve エントリ追記 | 不要 (FS 操作のみ) |
| DD-108 | `ValidatePresetsUseCase` | UC-008 | preset registry バリデーション (副作用: WARN ログ) | 不要 |
| DD-110 | `ManageTrustUseCase` | UC-003 手動 index (REQ-011 trust 管理) | allowlist.yaml 更新 | 不要 (FS 操作のみ) |

### 4.2 Query ユースケース一覧

| DD ID | 名前 | 対応 UC | キャッシュ可否 | ページネーション |
|---|---|---|---|---|
| DD-101 | `SearchUseCase` | UC-001 ドキュメント検索 | 不可 (real-time) | 有 (limit 最大 20) |
| DD-104 | `ListLibrariesUseCase` | UC-004 MCP 統合, UC-010 metrics | 不可 (staleness 動的計算) | 無 (全件) |
| DD-107 | `GetMetricsUseCase` | UC-007 eval, UC-010 metrics | 不可 (metrics_events テーブル参照) | 無 |
| DD-109 | `EvalRetrievalUseCase` | UC-007 eval, UC-009 offline | 不可 | 無 |
| DD-111 | `ReadDocumentUseCase` | UC-001, UC-004 MCP read tool | 不可 (real-time) | 無 (単一 document) |

---

## 5. 入出力 DTO (境界オブジェクト)

### 5.1 DTO 一覧

| ID | 名前 | 対応 UC (DD) | 種別 |
|---|---|---|---|
| DTO-001 | `SearchInput` | DD-101 | Input |
| DTO-002 | `SearchOutput` | DD-101 | Output |
| DTO-003 | `AddLibraryInput` | DD-102 | Input |
| DTO-004 | `AddLibraryOutput` | DD-102 | Output |
| DTO-005 | `AddLibraryInput` (url 必須) | DD-103 | Input (DD-102 と共用、url フィールドが必須) |
| DTO-006 | `AddLibraryOutput` | DD-103 | Output (DD-102 と共用) |
| DTO-007 | `ListLibrariesInput` | DD-104 | Input |
| DTO-008 | `ListLibrariesOutput` | DD-104 | Output |
| DTO-009 | `SyncLibraryInput` | DD-105 | Input |
| DTO-010 | `SyncLibraryOutput` | DD-105 | Output |
| DTO-011 | `SetupEditorInput` | DD-106 | Input |
| DTO-012 | `SetupEditorOutput` | DD-106 | Output |
| DTO-013 | `GetMetricsInput` | DD-107 | Input |
| DTO-014 | `GetMetricsOutput` | DD-107 | Output |
| DTO-015 | `ValidatePresetsInput` | DD-108 | Input |
| DTO-016 | `ValidatePresetsOutput` | DD-108 | Output |
| DTO-017 | `EvalRetrievalInput` | DD-109 | Input |
| DTO-018 | `EvalRetrievalOutput` | DD-109 | Output |
| DTO-019 | `ManageTrustInput` | DD-110 | Input |
| DTO-020 | `ManageTrustOutput` | DD-110 | Output |
| DTO-021 | `ReadDocumentInput` | DD-111 | Input |
| DTO-022 | `ReadDocumentOutput` | DD-111 | Output |

### 5.2 DTO Rust 型定義

```rust
// polydocs-use-case/src/dto/mod.rs

use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────
// UC-001: SearchUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SearchInput {
    pub query: String,
    pub library: Option<String>,       // None = 全 library 検索
    pub limit: Option<usize>,          // default 5、最大 20
    pub mode: Option<SearchModeDto>,   // default Hybrid
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchModeDto { Hybrid, Keyword, Semantic }

#[derive(Debug, Serialize)]
pub struct SearchOutput {
    pub results: Vec<SearchResultItem>,
}

#[derive(Debug, Serialize)]
pub struct SearchResultItem {
    pub library: String,
    pub path: String,
    pub chunk_index: u32,
    pub title: String,
    pub url: String,
    pub content: String,
    pub last_updated: String,       // ISO 8601
    pub age_days: u64,
    pub staleness_band: String,     // "fresh" | "recent" | "stale" | "outdated"
    pub is_latest: bool,
    pub commits_behind: u64,
    pub function_signatures: Vec<String>,
    pub score: f64,
}

// ─────────────────────────────────────────────
// UC-002: AddLibraryUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct AddLibraryInput {
    /// CLI `<library>` 引数から受け取るライブラリ識別子。
    /// 省略した場合は preset_name を使用する。
    pub library_identifier: Option<String>,
    /// preset 名 OR --url 指定時は None
    pub preset_name: Option<String>,
    /// 手動指定リポジトリ URL (preset 未使用時に必須)
    pub url: Option<String>,
    pub branch: Option<String>,
    pub docs_path: Option<String>,
    pub base_url: Option<String>,
    pub version: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub no_embed: bool,
}

#[derive(Debug, Serialize)]
pub struct AddLibraryOutput {
    pub library_identifier: String,
    pub indexed_doc_count: u64,
    pub elapsed_ms: u64,
}

// ─────────────────────────────────────────────
// DD-103: AddLibraryManualUseCase
// AddLibraryInput / AddLibraryOutput を DD-102 と共用。
// url フィールドが必須 (preset_name は None)。
// 独立した DTO 型は定義せず、DD-102 の AddLibraryInput を再利用する。
// ─────────────────────────────────────────────

// ─────────────────────────────────────────────
// UC-004: ListLibrariesUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct ListLibrariesInput {
    pub format: Option<OutputFormatDto>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormatDto { Text, Json }

#[derive(Debug, Serialize)]
pub struct ListLibrariesOutput {
    pub libraries: Vec<LibrarySummaryItem>,
}

#[derive(Debug, Serialize)]
pub struct LibrarySummaryItem {
    pub name: String,
    pub version: Option<String>,
    pub chunk_count: u64,
    pub last_indexed: Option<String>,  // ISO 8601
    pub commits_behind: u64,
    pub oldest_age_days: Option<u64>,
}

// ─────────────────────────────────────────────
// UC-005: SyncLibraryUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SyncLibraryInput {
    pub library_name: Option<String>,  // None = 全 library sync
    pub force: bool,                   // force full rebuild
    pub no_embed: bool,
}

#[derive(Debug, Serialize)]
pub struct SyncLibraryOutput {
    pub synced_libraries: Vec<LibrarySyncResult>,
}

#[derive(Debug, Serialize)]
pub struct LibrarySyncResult {
    pub library: String,
    pub changed_file_count: u64,
    pub added_chunk_count: i64,
    pub removed_chunk_count: i64,
    pub new_sha: String,
    pub elapsed_ms: u64,
}

// ─────────────────────────────────────────────
// UC-006: SetupEditorUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SetupEditorInput {
    pub editor: EditorDto,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EditorDto { ClaudeCode, Cursor, Cline }

#[derive(Debug, Serialize)]
pub struct SetupEditorOutput {
    pub modified_config_path: String,
    pub message: String,
}

// ─────────────────────────────────────────────
// UC-007: GetMetricsUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct GetMetricsInput {
    pub format: Option<MetricsFormatDto>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MetricsFormatDto { Json, Prometheus }

#[derive(Debug, Serialize)]
pub struct GetMetricsOutput {
    pub search_count_24h: u64,
    pub avg_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub index_error_count_24h: u64,
    pub library_stats: Vec<LibraryMetricItem>,
}

#[derive(Debug, Serialize)]
pub struct LibraryMetricItem {
    pub library: String,
    pub chunk_count: u64,
    pub last_indexed: Option<String>,
    pub last_synced_sha: Option<String>,
}

// ─────────────────────────────────────────────
// UC-008: ValidatePresetsUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct ValidatePresetsInput {
    pub library_name: Option<String>,  // None = 全件
    pub all: bool,
}

#[derive(Debug, Serialize)]
pub struct ValidatePresetsOutput {
    pub total: u64,
    pub valid: u64,
    pub invalid: u64,
    pub results: Vec<PresetValidationResult>,
}

#[derive(Debug, Serialize)]
pub struct PresetValidationResult {
    pub preset_name: String,
    pub valid: bool,
    pub issues: Vec<String>,
}

// ─────────────────────────────────────────────
// UC-009: EvalRetrievalUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct EvalRetrievalInput {
    pub library_name: Option<String>,
    pub questions_path: Option<std::path::PathBuf>,
    pub grid_search: bool,
    pub format: Option<OutputFormatDto>,
}

#[derive(Debug, Serialize)]
pub struct EvalRetrievalOutput {
    pub top1_hit_rate: f64,
    pub top3_hit_rate: f64,
    pub top10_hit_rate: f64,
    pub p50_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub question_count: u64,
    pub best_rrf_params: Option<RrfParamsDto>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RrfParamsDto {
    pub alpha: f64,
    pub beta: f64,
    pub k: f64,
}

// ─────────────────────────────────────────────
// UC-010: ManageTrustUseCase
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ManageTrustInput {
    pub subcommand: TrustSubcommand,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TrustSubcommand {
    Add { origin: String },
    Remove { origin: String },
    List,
}

#[derive(Debug, Serialize)]
pub struct ManageTrustOutput {
    pub action: String,
    pub origins: Vec<String>,
    pub message: String,
}

// ─────────────────────────────────────────────
// DD-111: ReadDocumentUseCase (HIGH-11: MCP `read` tool 担当)
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ReadDocumentInput {
    /// doc_id (DB AUTOINCREMENT)、または library + path + chunk_index の組み合わせ
    pub doc_id: Option<i64>,
    pub library: Option<String>,
    pub path: Option<String>,
    pub chunk_index: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct ReadDocumentOutput {
    pub library: String,
    pub path: String,
    pub chunk_index: u32,
    pub title: String,
    pub url: String,
    pub content: String,
    pub last_updated: String,    // ISO 8601
    pub age_days: u64,
    pub staleness_band: String,  // "fresh" | "recent" | "stale" | "outdated"
    pub is_latest: bool,
    pub commits_behind: u64,
    pub function_signatures: Vec<String>,
}
```

---

## 6. トランザクション境界管理 (論点 8)

### 6.1 トランザクション方針

- トランザクション境界は **Use Case 単位** で設定する
- `UnitOfWork` trait (domain.md §9.1 DD-060) を Use Case が注入されて使用する
- Command Use Case は `uow.execute(Box::new(|repos| Box::pin(async { ... })))` のクロージャ内で全 DB 操作を実行する
- Query Use Case は `UnitOfWork` を使用しない (読み取り専用)

### 6.2 トランザクション境界一覧

| DD ID | UC 名 | トランザクション範囲 | SQLite 分離レベル | ロールバック条件 |
|---|---|---|---|---|
| DD-102 | AddLibraryUseCase | Library INSERT + documents bulk INSERT + blame_cache + documents_vec | DEFERRED (WAL mode) | clone 失敗 / write 失敗 / validation 失敗 |
| DD-103 | AddLibraryManualUseCase | Library INSERT + documents bulk INSERT + blame_cache + documents_vec | DEFERRED | clone 失敗 / write 失敗 / trust 検証失敗 |
| DD-105 | SyncLibraryUseCase | 変更ファイル documents UPDATE/INSERT + Library.last_synced_sha UPDATE + blame_cache GC | DEFERRED | fetch 失敗 / write 失敗 |
| DD-110 | ManageTrustUseCase | allowlist.yaml FS 書き込み (非 DB、transaction 対象外) | N/A | FS 書き込みエラー |

### 6.3 SyncLibraryUseCase のトランザクション詳細

`SyncLibraryUseCase` は最も複雑なトランザクション境界を持つ (論点 8 の中心事例):

```rust
// polydocs-use-case/src/use_case/sync_library.rs (概要)

pub struct SyncLibraryUseCase<UoW: UnitOfWork, C: Cloner, G: GitClient, ...> {
    uow: Arc<UoW>,
    cloner: Arc<C>,
    git_client: Arc<G>,
    // ...
}

impl<...> SyncLibraryUseCase<...> {
    pub async fn execute(&self, input: SyncLibraryInput) -> Result<SyncLibraryOutput, SyncLibraryError> {
        // 1. remote HEAD 取得 (transaction 外)
        let new_sha = self.cloner.fetch_head_sha(&library.repo, &library.branch).await?;

        // 2. no-op チェック
        if library.last_synced_sha.as_ref() == Some(&new_sha) && !input.force {
            return Ok(SyncLibraryOutput::no_op(library.identifier.as_str()));
        }

        // 3. sparse checkout 更新 + diff 取得 (transaction 外 I/O)
        let changed_paths = self.cloner.diff_paths(...).await?;

        // 4. parse + chunk + embed (transaction 外 CPU/I/O)
        let new_documents = self.process_files(&changed_paths, ...).await?;

        // 5. 1 transaction: documents UPDATE + last_synced_sha UPDATE + blame_cache GC
        let result = self.uow.execute(Box::new(move |repos| {
            Box::pin(async move {
                repos.writer().write_documents(&library_id, &new_documents).await?;
                repos.doc_store().upsert_library(&updated_library).await?;
                for path in &deleted_paths {
                    repos.writer().delete_documents_by_path(&library_id, path).await?;
                }
                // blame_cache GC (論点 9)
                for path in &changed_paths {
                    repos.doc_store().gc_blame_cache(&library_id, path, &new_sha).await?;
                }
                Ok(SyncResult { /* ... */ })
            })
        })).await?;

        Ok(SyncLibraryOutput { synced_libraries: vec![result] })
    }
}
```

---

## 7. 認可制御

polydocs は **single user CLI / MCP** のため認証・認可機構は持たない。

認可マトリクス: **N/A** (全 Use Case が単一ユーザーによる実行)

ただし `ManageTrustUseCase` (DD-110) は preset origin allowlist を管理し、以下のセキュリティ制御を実施する (REQ-011):

| 制御 | 内容 |
|---|---|
| preset registry 登録済み origin | allowlist にデフォルト追加 (trust 操作不要) |
| unknown origin クローン | interactive confirmation が必須 (CLI prompt) |
| `--ci` フラグ + unknown origin | 非ゼロ exit code で即時失敗 |
| `polydocs trust add <url>` | allowlist.yaml に origin を追記 |

---

## 8. イベントディスパッチ

**論点 4 の決定: v1 では Domain Event を使用しない。**

| UC | イベント発行 | 代替手段 |
|---|---|---|
| 全 UC | 無し | fn return の `Output` DTO で状態変化を伝達 |
| AddLibrary / SyncLibrary | 無し | `tracing::info!` 構造化ログ + `metrics_events` table に `event_type='index'` 記録 |

イベントディスパッチャーは存在しない。将来 v2 で plugin / saga 拡張が必要になった場合に `LibraryIndexed` 等のイベントを導入して再設計する。

---

## 9. エラーハンドリング戦略

### 9.1 Per-UC error enum 一覧 (論点 5 + 論点 7)

**論点 5 (Partial DMMF) の Application 層への適用**: illegal state を型で排除するため、Use Case の入出力 DTO は `Option<T>` を明示的に使用し、バリデーション失敗は `Result<T, Error>` で表現する (Railway-Oriented Programming)。`Ok` path は正常 DTO、`Err` path は Per-UC error enum を返す。

各 Use Case は専用の error enum を持つ。Presentation 層 (CLI/MCP) でパターンマッチして exit code / MCP error に変換する。

```rust
// polydocs-use-case/src/error/mod.rs
// CRITICAL-5: Per-UC error enum は全件 `XxxUseCaseError` 命名で統一

/// DD-101 SearchUseCase — CRITICAL-5 対応: 旧 SearchError から rename
/// Domain service の HybridSearchError とは別型
#[derive(Debug, thiserror::Error)]
pub enum SearchUseCaseError {
    #[error("library not found: {name}")]
    LibraryNotFound { name: String },
    /// Domain Service (HybridSearchService) から伝播するエラーを wrap
    #[error("search failed: {0}")]
    Search(#[from] crate::domain::service::HybridSearchError),
    #[error("embedding unavailable — running in FTS5-only mode")]
    EmbeddingUnavailable,
    #[error("query syntax error (auto-tokenized and retried)")]
    Fts5SyntaxError,
    #[error("db error: {0}")]
    Store(#[from] crate::domain::port::DocStoreError),
}

/// DD-102 AddLibraryUseCase / DD-103 AddLibraryManualUseCase (共通 error enum)
#[derive(Debug, thiserror::Error)]
pub enum AddLibraryUseCaseError {
    #[error("preset not found: {name}")]
    PresetNotFound { name: String },
    #[error("library already exists: {identifier}")]
    AlreadyExists { identifier: String },
    #[error("clone failed: {0}")]
    Clone(#[from] crate::domain::port::ClonerError),
    #[error("parse failed: {0}")]
    Parse(#[from] crate::domain::port::ParserError),
    #[error("write failed: {0}")]
    Write(#[from] crate::domain::port::WriterError),
    #[error("unknown origin — user approval required: {url}")]
    UntrustedOrigin { url: String },
    #[error("validation failed: {reason}")]
    Validation { reason: String },
    #[error("transaction failed: {0}")]
    Transaction(#[from] crate::domain::port::UnitOfWorkError),
}

/// DD-104 ListLibrariesUseCase
#[derive(Debug, thiserror::Error)]
pub enum ListLibrariesUseCaseError {
    #[error("db error: {0}")]
    Store(#[from] crate::domain::port::DocStoreError),
}

/// DD-105 SyncLibraryUseCase
#[derive(Debug, thiserror::Error)]
pub enum SyncLibraryUseCaseError {
    #[error("library not found: {name}")]
    NotFound { name: String },
    #[error("network error: {0}")]
    Network(#[from] crate::domain::port::ClonerError),
    #[error("parse failed: {0}")]
    Parse(#[from] crate::domain::port::ParserError),
    #[error("write failed: {0}")]
    Write(#[from] crate::domain::port::WriterError),
    #[error("transaction failed: {0}")]
    Transaction(#[from] crate::domain::port::UnitOfWorkError),
    #[error("offline mode: sync requires network access")]
    OfflineModeActive,
}

/// DD-106 SetupEditorUseCase
#[derive(Debug, thiserror::Error)]
pub enum SetupEditorUseCaseError {
    #[error("unsupported editor: {editor}")]
    UnsupportedEditor { editor: String },
    #[error("config file not writable: {path}")]
    ConfigNotWritable { path: String },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// DD-107 GetMetricsUseCase
#[derive(Debug, thiserror::Error)]
pub enum GetMetricsUseCaseError {
    #[error("db error: {0}")]
    Store(#[from] crate::domain::port::DocStoreError),
}

/// DD-108 ValidatePresetsUseCase
#[derive(Debug, thiserror::Error)]
pub enum ValidatePresetsUseCaseError {
    #[error("preset registry load failed: {0}")]
    RegistryLoad(#[from] crate::domain::port::PresetError),
    #[error("network error during validation: {0}")]
    Network(String),
}

/// DD-109 EvalRetrievalUseCase
#[derive(Debug, thiserror::Error)]
pub enum EvalRetrievalUseCaseError {
    #[error("library not found: {name}")]
    LibraryNotFound { name: String },
    #[error("questions file not found: {path}")]
    QuestionsNotFound { path: String },
    #[error("search failed: {0}")]
    Search(#[from] SearchUseCaseError),
}

/// DD-110 ManageTrustUseCase (HIGH-2 対応: 旧 DD-010 表記を DD-110 に統一)
#[derive(Debug, thiserror::Error)]
pub enum ManageTrustUseCaseError {
    #[error("invalid origin URL: {url}")]
    InvalidUrl { url: String },
    #[error("origin not in allowlist: {url}")]
    NotInAllowlist { url: String },
    #[error("allowlist file error: {0}")]
    FileError(#[from] std::io::Error),
}

/// DD-111 ReadDocumentUseCase (HIGH-11: MCP `read` tool 担当)
#[derive(Debug, thiserror::Error)]
pub enum ReadDocumentUseCaseError {
    #[error("document not found: doc_id={doc_id:?}")]
    NotFound { doc_id: Option<i64> },
    #[error("db error: {0}")]
    Store(#[from] crate::domain::port::DocStoreError),
    #[error("invalid input: {reason}")]
    InvalidInput { reason: String },
}
```

### 9.2 CLI exit code / MCP error 変換テーブル

| UC error variant | CLI exit code | MCP error code | ユーザー向けメッセージ (3 行以内) |
|---|---|---|---|
| `XxxUseCaseError::NotFound` / `LibraryNotFound` / `PresetNotFound` | 1 | `RESOURCE_NOT_FOUND` | "Library '{name}' is not indexed.\nRun 'polydocs add {name}' to add it." |
| `AddLibraryUseCaseError::AlreadyExists` | 1 | `ALREADY_EXISTS` | "Library '{name}' is already indexed.\nRun 'polydocs sync {name}' to update." |
| `AddLibraryUseCaseError::Clone(ClonerError::AuthenticationFailed)` | 2 | `EXTERNAL_ERROR` | "GitHub authentication failed.\nSet GITHUB_TOKEN env var and retry." |
| `AddLibraryUseCaseError::Clone(ClonerError::NotFound)` | 2 | `EXTERNAL_ERROR` | "Repository not found: {url}\nCheck the URL and your access rights." |
| `AddLibraryUseCaseError::UntrustedOrigin` | 3 | `PERMISSION_DENIED` | "Origin not in allowlist: {url}\nRun 'polydocs trust add {url}' to permit." |
| `SyncLibraryUseCaseError::OfflineModeActive` | 4 | `OFFLINE_MODE` | "Offline mode is active. Sync requires network access.\nUnset POLYDOCS_OFFLINE to sync." |
| `SearchUseCaseError::EmbeddingUnavailable` | 0 (warn) | `DEGRADED` | "Embedding model unavailable. Running in FTS5-only mode.\n(search continues in FTS5-only mode)" |
| `SearchUseCaseError::Fts5SyntaxError` | 0 (warn) | N/A (auto-retry) | 透過しない (自動 tokenize して再実行)。MEDIUM-9: metrics_events に degraded 記録 |
| `XxxUseCaseError::Transaction(*)` / `Write(*)` | 5 | `INTERNAL_ERROR` | "Database error. Run 'polydocs metrics' to check index health." |
| その他 unexpected | 5 | `INTERNAL_ERROR` | "Unexpected error. See logs for details." |

---

## 10. ユースケース詳細

### 10.1 DD-101: SearchUseCase (UC-001)

| 項目 | 内容 |
|---|---|
| ID | DD-101 |
| 名前 | SearchUseCase |
| アクター | OSS ユーザー / MCP Client (Claude Code / Cursor / Cline) |
| 種別 | Query |
| 関連要件 | REQ-005, REQ-008, REQ-013 |

**事前条件:** 対象 library が index 済みであること。polydocs serve が起動していること (MCP 経由の場合)。

**事後条件:** 関連 chunk が citation metadata + staleness 情報付きで上位 N 件返される。

#### シーケンス図 (SearchUseCase full flow)

```mermaid
sequenceDiagram
    participant Caller as CLI / MCP Server
    participant UC as SearchUseCase
    participant Search as HybridSearchService
    participant Embedder as Embedder
    participant DocStore as DocStore
    participant VectorStore as VectorStore
    participant Staleness as StalenessCalculator

    Caller->>UC: execute(SearchInput)
    UC->>UC: validate input (limit ≤ 20)

    alt mode = Hybrid (default)
        par FTS5 BM25 検索
            UC->>Search: search(query, library?, limit, Hybrid)
            Search->>DocStore: fts5_search(query, library?, limit*2)
            DocStore-->>Search: [(doc_id, bm25_score)]
        and Vector 検索
            Search->>Embedder: embed(query)
            Embedder-->>Search: query_embedding: Embedding
            Search->>VectorStore: search(query_embedding, library?, limit*2)
            VectorStore-->>Search: [(doc_id, vec_score)]
        end
        Search->>Search: rrf_fuse(fts5, vector) → ScoredDocument[]
        Search-->>UC: ScoredDocument[]
    else mode = Keyword
        UC->>Search: search(query, library?, limit, Keyword)
        Search->>DocStore: fts5_search(...)
        Search-->>UC: ScoredDocument[]
    else mode = Semantic
        UC->>Search: search(query, library?, limit, Semantic)
        Search->>Embedder: embed(query)
        Search->>VectorStore: search(...)
        Search-->>UC: ScoredDocument[]
    end

    UC->>DocStore: fetch_documents(top_N_doc_ids)
    DocStore-->>UC: Document[]

    loop for each Document
        UC->>Staleness: calculate(document, now, thresholds, ...)
        Staleness-->>UC: StalenessInfo
    end

    UC->>UC: build SearchResultItem[] with staleness info
    UC-->>Caller: SearchOutput
```

#### 擬似コード

```rust
// polydocs-use-case/src/use_case/search.rs

use std::sync::Arc;

use crate::domain::port::{DocStore, VectorStore, DocStoreError, Embedder};
use crate::domain::service::{HybridSearchService, HybridSearchError, SearchMode, StalenessCalculator};
use crate::domain::value_object::{DocumentIdentifier, LibraryIdentifier};
use crate::dto::{SearchInput, SearchModeDto, SearchOutput, SearchResultItem};
use crate::error::SearchUseCaseError;

pub struct SearchUseCase<S, V, E>
where
    S: DocStore + ?Sized,
    V: VectorStore + ?Sized,
    E: Embedder + ?Sized,
{
    hybrid_search: HybridSearchService<Arc<S>, Arc<V>, Arc<E>>,
    doc_store: Arc<S>,
    staleness_calculator: StalenessCalculator,
    default_thresholds: StalenessThresholds,
}

impl<S, V, E> SearchUseCase<S, V, E>
where
    S: DocStore + ?Sized,
    V: VectorStore + ?Sized,
    E: Embedder + ?Sized,
{
    pub async fn execute(&self, input: SearchInput) -> Result<SearchOutput, SearchUseCaseError> {
        let limit = input.limit.unwrap_or(5).min(20);
        let mode: SearchMode = input.mode.unwrap_or(SearchModeDto::Hybrid).into();

        // library 名 → LibraryIdentifier 変換 (HIGH-7: 曖昧なプレースホルダを除去)
        let library_id: Option<LibraryIdentifier> = input.library
            .as_deref()
            .map(LibraryIdentifier::new)
            .transpose()
            .map_err(|_| SearchUseCaseError::LibraryNotFound {
                name: input.library.clone().unwrap_or_default(),
            })?;

        // FTS5 syntax error は自動 tokenize → keyword retry (transparent to caller)
        // CRITICAL-2: DocStoreError::Fts5SyntaxError が domain.md に定義済みのため利用可能
        let scored = match self.hybrid_search
            .search(&input.query, library_id.as_ref(), limit, mode)
            .await
        {
            Err(HybridSearchError::DocStore(DocStoreError::Fts5SyntaxError { .. })) => {
                let tokenized = tokenize_query(&input.query);
                self.hybrid_search
                    .search(&tokenized, library_id.as_ref(), limit, SearchMode::Keyword)
                    .await
                    .map_err(SearchUseCaseError::Search)?
            }
            // Embedder / VectorStore 失敗は HybridSearchService 内で FTS5-only degraded mode に落とす。
            // metrics_events への degraded 記録は concrete composition 側で扱う。
            other => other.map_err(SearchUseCaseError::Search)?,
        };

        let document_identifiers: Vec<DocumentIdentifier> =
            scored.iter().map(|s| s.document).collect();
        let documents = self.doc_store
            .fetch_documents(&document_identifiers)
            .await
            .map_err(SearchUseCaseError::Store)?;
        let now = chrono::Utc::now();

        // MEDIUM-5: From<SearchModeDto> for SearchMode の impl は use-case.md §5.2 付近で定義
        let results: Vec<SearchResultItem> = documents
            .into_iter()
            .zip(scored)
            .map(|(doc, scored_doc)| {
                let staleness = self.staleness_calculator.calculate(
                    &doc,
                    now,
                    &self.default_thresholds,
                    None, // library_last_synced_sha: caller が別途設定
                    None, // origin_head_sha: 同上
                    0,
                );
                build_search_result_item(doc, staleness, scored_doc.score)
            })
            .collect();

        Ok(SearchOutput { results })
    }
}

/// MEDIUM-5: SearchModeDto → SearchMode 変換
impl From<SearchModeDto> for SearchMode {
    fn from(dto: SearchModeDto) -> Self {
        match dto {
            SearchModeDto::Hybrid => SearchMode::Hybrid,
            SearchModeDto::Keyword => SearchMode::Keyword,
            SearchModeDto::Semantic => SearchMode::Semantic,
        }
    }
}
```

---

### 10.2 DD-105: SyncLibraryUseCase (UC-005)

| 項目 | 内容 |
|---|---|
| ID | DD-105 |
| 名前 | SyncLibraryUseCase |
| アクター | CI/CD / OSS ユーザー |
| 種別 | Command |
| 関連要件 | REQ-003, REQ-013 |

**事前条件:** library が index 済み、`last_synced_sha` が記録されていること。

**事後条件:** 変更ファイルのみ再 index され、`last_synced_sha` が最新 HEAD SHA に更新。blame_cache の古い commit_sha 行が GC される。

#### 代替フロー

| 条件 | 処理 |
|---|---|
| `last_synced_sha` == origin HEAD | no-op (0 changes) で即時完了 |
| `--force` 指定 | 全ファイルを強制 re-index (full rebuild) |
| `--no-embed` 指定 | Embedder skip、FTS5 only index |

#### 例外フロー

| 条件 | エラー | 処理 |
|---|---|---|
| network 接続失敗 | `SyncLibraryError::Network` | 既存 index を保持し retry hint を返す |
| index 途中失敗 | `SyncLibraryError::Write` | UnitOfWork が rollback |
| `POLYDOCS_OFFLINE=1` | `SyncLibraryError::OfflineModeActive` | exit code 4 |

---

#### SyncLibraryUseCase における UnitOfWork 利用パターン

```mermaid
sequenceDiagram
    participant Caller as CLI
    participant UC as SyncLibraryUseCase
    participant UoW as UnitOfWork (SqliteUnitOfWork)
    participant Cloner as Cloner
    participant Writer as Writer (repos.writer())
    participant DocStore as DocStore (repos.doc_store())

    Caller->>UC: execute(SyncLibraryInput)

    Note over UC,Cloner: transaction 外 I/O (ネットワーク)
    UC->>Cloner: fetch_head_sha(repo_url, branch)
    Cloner-->>UC: new_sha: CommitSha

    UC->>UC: no-op check (last_synced_sha == new_sha?)

    UC->>Cloner: diff_paths(repo_path, old_sha, new_sha, docs_path)
    Cloner-->>UC: changed_paths: Vec<DocsPath>

    Note over UC: transaction 外 CPU/I/O (parse + chunk + embed)
    UC->>UC: process_files(changed_paths) → new_documents

    Note over UC,DocStore: UnitOfWork: DEFERRED transaction 開始
    UC->>UoW: execute(Box::new(|repos| Box::pin(async move { ... })))
    UoW->>UoW: BEGIN DEFERRED

    UC->>Writer: write_documents(library, new_documents)
    Writer-->>UC: doc_count

    UC->>DocStore: upsert_library(updated_library with new_sha)
    DocStore-->>UC: OK

    loop for each changed_path
        UC->>DocStore: gc_blame_cache(library, path, new_sha)
        DocStore-->>UC: deleted_count
    end

    alt 全操作成功
        UoW->>UoW: COMMIT
        UoW-->>UC: Ok(SyncResult)
    else いずれか失敗
        UoW->>UoW: ROLLBACK
        UoW-->>UC: Err(UnitOfWorkError)
    end

    UC-->>Caller: SyncLibraryOutput
```

### 10.3〜10.11 UC-002〜UC-010 概要

各 Use Case は §3.1 のカタログと §5.2 の DTO 定義、§9 のエラー enum に従い実装する。主要処理フローは上記 SearchUseCase / SyncLibraryUseCase と同じパターンで:

- **AddLibraryUseCase (DD-102)**: PresetRegistry から設定取得 → trust チェック → Cloner → ParserRegistry (async Parser) → ChunkingService → Embedder → UnitOfWork.execute(Writer + DocStore)。error: `AddLibraryUseCaseError`
- **AddLibraryManualUseCase (DD-103)**: trust チェック必須 (REQ-011) → Cloner → ParserRegistry (async Parser) → ChunkingService → Embedder → UnitOfWork.execute(Writer + DocStore)。error: `AddLibraryUseCaseError`
- **ListLibrariesUseCase (DD-104)**: DocStore.list_libraries → StalenessCalculator で commits_behind / oldest_age_days 計算。error: `ListLibrariesUseCaseError`
- **SetupEditorUseCase (DD-106)**: FS 書き込み (`.claude/settings.json` 等)。UnitOfWork 不要。error: `SetupEditorUseCaseError`
- **GetMetricsUseCase (DD-107)**: `metrics_events` table 集計 → MetricsOutput。error: `GetMetricsUseCaseError`
- **ValidatePresetsUseCase (DD-108)**: PresetRegistry.all() → GitHub API で docs_path / branch 現存確認 → WARN 出力。error: `ValidatePresetsUseCaseError`
- **EvalRetrievalUseCase (DD-109)**: 質問セット YAML ロード → SearchUseCase 繰り返し → hit rate / latency 集計 → `--grid-search` 時は α/β/k grid search。error: `EvalRetrievalUseCaseError`
- **ManageTrustUseCase (DD-110)**: allowlist.yaml read/write。`Add` / `Remove` / `List` subcommand (HIGH-2 対応: DD-010 表記を DD-110 に統一)。error: `ManageTrustUseCaseError`
- **ReadDocumentUseCase (DD-111)**: doc_id または (library, path, chunk_index) で単一 Document を取得し staleness 情報を付与して返す。MCP `read` tool が利用する。error: `ReadDocumentUseCaseError`

> **embed_batch 利用箇所**: MEDIUM-2 対応。AddLibrary / SyncLibrary の chunk 生成フローで `Embedder::embed_batch` を使用する。
> 各 chunk を個別 `embed()` で呼ぶと N 回の推論になるため、chunking 完了後にコンテンツ文字列配列を `embed_batch(&texts)` に渡して一括 embed し、`Embedding` vec を取得する。

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review 反映: CRITICAL-1 (§3.1 UC ID 列を「対応 UC (REQ trace)」に変更し要件定義書 v1.3.0 と整合)、CRITICAL-5 (全 Per-UC error enum を XxxUseCaseError 命名に統一: SearchUseCaseError / AddLibraryUseCaseError / ListLibrariesUseCaseError / SyncLibraryUseCaseError / SetupEditorUseCaseError / GetMetricsUseCaseError / ValidatePresetsUseCaseError / EvalRetrievalUseCaseError / ManageTrustUseCaseError / ReadDocumentUseCaseError)、HIGH-2 (ManageTrustUseCase の DD-010 → DD-110 統一)、HIGH-7 (SearchUseCase 擬似コード修正: プレースホルダ除去、library 変換、HybridSearchError 参照)、HIGH-11 (ReadDocumentUseCase DD-111 追加)、MEDIUM-2 (embed_batch 利用箇所を明記)、MEDIUM-3 (实装→実装)、MEDIUM-5 (From<SearchModeDto> for SearchMode 追加)、MEDIUM-9 (EmbeddingUnavailable 時の metrics 記録方針明記) |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review NEW-CRITICAL 1 + NEW-HIGH 2 + 残 HIGH 1 反映: [NEW-CRITICAL-1] DD-103 / UC rename 漏れを 7 箇所で整合 — §2.3 Command list を AddLibraryManual に修正、§3.1 / §4.1 の DD-110 から UC-011 参照を除去し UC-003 + REQ-011 に統一、§3.2 Mermaid 図修正、§5.1 DTO-005/006 を RemoveLibrary から AddLibraryManual (DD-102 共用) に修正、§5.2 RemoveLibraryInput/Output を削除し AddLibraryManualUseCase 共用説明に置換、§6.2 DD-103 transaction を RemoveLibrary から AddLibraryManual に修正。[NEW-HIGH-1] UC-011 参照 3 箇所を削除/書き換え (§3.1 L112 / §4.1 L208 / §10.3 heading)。[NEW-MEDIUM-1] SearchUseCase use 文に Embedder / EmbedderError を追加。status: review (iter 3 reviewer 待ち)。 |
| 1.3.0 | 2026-05-25 | lihs | crate 命名を Layer 名と統一: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 旧 crate (`polydocs-core` / `polydocs-preset` / `polydocs-cli` / `polydocs-mcp` / `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git`) を Layer crate + 内部 mod に集約。 ADR-001 v2.0.0 と整合 |

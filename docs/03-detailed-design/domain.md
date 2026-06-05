---
title: 詳細設計書 — domain (polydocs)
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# 詳細設計書 — ドメイン層 (polydocs)

## 1. はじめに

### 1.1 目的

本文書は、polydocs の Domain 層 (`polydocs-domain` crate) の詳細設計を定義する。DDD の戦略的・戦術的パターンに基づき、境界づけられたコンテキスト、集約、エンティティ、値オブジェクト、ドメインサービス、ドメインイベント、リポジトリインターフェース (trait) の設計を記述する。

本文書は詳細設計書 4 file (domain / use-case / infrastructure / acl) の最初の文書であり、他 3 file が参照する trait 名・Entity 名・値オブジェクト名の定義根拠となる。

### 1.2 設計判断台帳 v2 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 1 | Smart constructor 採用は value object のみ (`Result<Self, ValidationError>`) | §6 値オブジェクト |
| 2 | Mixed sync/async (I/O は `#[async_trait]`、pure は sync) | §9 trait 定義 |
| 3 | Per-trait error enum (thiserror で個別定義) | §9 trait 定義 |
| 4 | Domain event 無し (v1 では fn return のみ) | §8 |
| 5 | Partial DMMF (illegal states unrepresentable + ROP) | §6, §5 |

論点 6〜12 は以下の file で展開している: use-case.md (論点 6・7・8)、infrastructure.md (論点 8・9・10)、acl.md (論点 11・12)。

### 1.3 関連文書

**上流文書:**

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) — REQ-001〜REQ-013
- [基本設計書 v1.4.0](../02-system-design/system-design.md) — SD-001〜SD-013、設計判断 #0〜#15

**同層文書:**

- [ユースケース層設計書](./use-case.md) — Application 層、UC-001〜UC-010
- [インフラストラクチャ層設計書](./infrastructure.md) — trait 実装
- [ACL 設計書](./acl.md) — Adapter 詳細

---

## 2. 境界づけられたコンテキスト

### 2.1 コンテキストマップ

polydocs v1 は単一プロダクトのため **Document Indexing** 1 bounded context で構成される。ただし内部に 4 sub-domain を持つ。

```mermaid
graph TD
    subgraph DocumentIndexingContext["Document Indexing Context (polydocs-domain)"]
        IndexingSubDomain["Indexing Sub-domain\nLibrary / Document / Chunk\nCloner / Parser / Chunker / Embedder / Writer"]
        SearchSubDomain["Search Sub-domain\nHybridSearchService\nFTS5 + Vector + RRF"]
        StalenessSubDomain["Staleness Sub-domain\nStalenessCalculator\nBlameEntry / StalenessBand"]
        PresetSubDomain["Preset Sub-domain\nPreset / PresetRegistry"]
    end

    subgraph ExternalSystems["外部システム (ACL 経由)"]
        GitHub["GitHub HTTPS"]
        Asciidoctor["asciidoctor subprocess"]
        Docutils["docutils subprocess"]
        HuggingFace["HuggingFace model API"]
    end

    IndexingSubDomain --> SearchSubDomain
    IndexingSubDomain --> StalenessSubDomain
    PresetSubDomain --> IndexingSubDomain
    IndexingSubDomain -.->|"ACL"| GitHub
    IndexingSubDomain -.->|"ACL"| Asciidoctor
    IndexingSubDomain -.->|"ACL"| Docutils
    IndexingSubDomain -.->|"ACL"| HuggingFace
```

### 2.2 コンテキスト定義

| ID | コンテキスト名 | 責務 | sub-domain |
|---|---|---|---|
| DD-001 | Document Indexing Context | GitHub docs の取得・パース・chunk・embed・索引 + hybrid 検索 + staleness 可視化 + preset 管理 | Indexing / Search / Staleness / Preset |

---

## 3. ユビキタス言語

| 用語 | 英語名 | 定義 | 関連要件 |
|---|---|---|---|
| ライブラリ | Library | index 対象の docs リポジトリを識別する集約根。kebab-case の識別子を持つ | [REQ-001](../01-requirements/requirements-specification.md#req-001) |
| ドキュメント | Document | Library 内の 1 ファイルに対応する子集約根。複数 Chunk を持つ | [REQ-001](../01-requirements/requirements-specification.md#req-001) |
| チャンク | Chunk | index・retrieval の最小単位。heading-first + token cap 512 で分割 | [REQ-009](../01-requirements/requirements-specification.md#req-009) |
| 埋め込みベクトル | Embedding | all-MiniLM-L6-v2 が生成する 384 次元 float32 ベクトル。dim 不変 | [REQ-005](../01-requirements/requirements-specification.md#req-005) |
| 鮮度バンド | StalenessBand | chunk の鮮度を 4 段階で表す enum (Fresh / Recent / Stale / Outdated) | [REQ-013](../01-requirements/requirements-specification.md#req-013) |
| 最終同期 SHA | LastSyncedSha | 前回 sync 時の HEAD commit hash。diff index の基準 | [REQ-003](../01-requirements/requirements-specification.md#req-003) |
| git blame 由来の更新日 | last_updated | chunk 行範囲の最終編集 commit の author-time (ISO 8601) | [REQ-008](../01-requirements/requirements-specification.md#req-008) |
| Reciprocal Rank Fusion | RRF | FTS5 + vector 検索スコアを統合するアルゴリズム。α=1.0/β=1.0/k=60 | [REQ-005](../01-requirements/requirements-specification.md#req-005) |
| プリセット | Preset | library ごとの repo URL・docs_path・branch・base_url を定義した設定 | [REQ-004](../01-requirements/requirements-specification.md#req-004) |
| チャンクコンテンツ | ChunkContent | chunk の本文テキスト。空文字列不可 | [REQ-001](../01-requirements/requirements-specification.md#req-001) |
| 関数シグネチャ | FunctionSignature | tree-sitter が抽出したコード関数定義文字列 | [REQ-008](../01-requirements/requirements-specification.md#req-008) |
| Blame エントリ | BlameEntry | file 単位 git blame の 1 行分キャッシュ (sha, author_time) | [SD-013](../02-system-design/system-design.md#sd-013) |

---

## 4. 集約設計

### 4.1 集約一覧

| ID | 集約名 | 集約根 | 不変条件 | 関連要件 |
|---|---|---|---|---|
| AGG-001 | Library 集約 | `Library` | identifier が kebab-case であること。documents は Library 経由でのみ操作 | [REQ-001](../01-requirements/requirements-specification.md#req-001), [REQ-003](../01-requirements/requirements-specification.md#req-003) |
| AGG-002 | Document 集約 | `Document` | `content` / `chunk_index` が 1 indexed chunk を表すこと。library フィールドで Library と関連 | [REQ-001](../01-requirements/requirements-specification.md#req-001) |
| AGG-003 | BlameCache 集約 | `BlameEntry` | (library, file_path, commit_sha) が複合 PK で一意 | [SD-013](../02-system-design/system-design.md#sd-013) |
| AGG-004 | Preset 集約 | `Preset` | identifier が kebab-case、repo が有効 HTTPS URL | [REQ-004](../01-requirements/requirements-specification.md#req-004) |

### 4.2 集約構造図

```mermaid
classDiagram
    class Library {
        <<AggregateRoot>>
        +identifier: LibraryIdentifier
        +name: LibraryName
        +repo: BaseUrl
        +branch: String
        +docs_path: DocsPath
        +base_url: BaseUrl
        +last_synced_sha: Option~CommitSha~
        +last_synced_at: Option~DateTime~
        +staleness_thresholds: StalenessThresholds
        +new(identifier, name, repo, branch, docs_path, base_url) Library
    }

    class Document {
        <<AggregateRoot>>
        +identifier: DocumentIdentifier
        +library: LibraryIdentifier
        +path: DocsPath
        +chunk_index: u32
        +title: Title
        +content: ChunkContent
        +url: Url
        +line_start: u32
        +line_end: u32
        +last_updated: DateTime
        +function_signatures: Vec~FunctionSignature~
        +embedding: Option~Embedding~
        +new(fields...) Document
    }

    class Chunk {
        <<Entity>>
        +chunk_index: u32
        +content: ChunkContent
        +line_start: u32
        +line_end: u32
        +title: Title
        +function_signatures: Vec~FunctionSignature~
    }

    class BlameEntry {
        <<AggregateRoot>>
        +library: LibraryIdentifier
        +file_path: DocsPath
        +commit_sha: CommitSha
        +blame_lines: HashMap~u32, BlameLineInfo~
        +cached_at: DateTime
    }

    class BlameLineInfo {
        +sha: CommitSha
        +author_time: DateTime
    }

    class Preset {
        <<AggregateRoot>>
        +identifier: PresetIdentifier
        +name: LibraryName
        +repo: BaseUrl
        +branch: String
        +docs_path: DocsPath
        +base_url: BaseUrl
        +extensions: Vec~String~
        +new(fields...) Preset
    }

    Library "1" ..> "0..*" Document : references (別集約根)
    Document "1" ..> "1" Chunk : uses same chunk fields
    BlameEntry "1" *-- "1..*" BlameLineInfo : maps
```

### 4.3 集約詳細

#### AGG-001: Library 集約

| No. | 不変条件 | 検証タイミング | 違反時の振る舞い |
|---|---|---|---|
| 1 | identifier が kebab-case パターンに合致すること | LibraryIdentifier 生成時 | ValidationError を返す |
| 2 | repo が有効な HTTPS URL であること | BaseUrl 生成時 | ValidationError を返す |
| 3 | docs_path が空でないこと | DocsPath 生成時 | ValidationError を返す |

トランザクション境界: Library への操作は UnitOfWork を通じて SyncLibraryUseCase で単一 transaction に包まれる。

#### AGG-002: Document 集約

`Document` は storage / retrieval の 1 row に対応し、1 indexed chunk を `chunk_index` / `content` / `line_start` / `line_end` として flat に保持する。`Chunk` は parser / chunker 境界で使う子 Entity で、永続化時は `Document` の同名フィールドへ materialize される。

| No. | 不変条件 | 検証タイミング | 違反時の振る舞い |
|---|---|---|---|
| 1 | content が空文字列でないこと | Document 生成時 | ChunkContent smart constructor で弾く |
| 2 | line_start ≤ line_end であること | Document 生成前 (Parser / ChunkingService 境界) | 不正 chunk を生成しない。Entity `new` は infallible |
| 3 | embedding の dim が 384 であること (Some 時) | Embedding 生成時 | ValidationError |

---

## 5. エンティティ

| ID | 名前 | 所属集約 | 識別子型 | ライフサイクル |
|---|---|---|---|---|
| DD-010 | `Library` | AGG-001 (集約根) | `LibraryIdentifier` | 追加 → 更新 (sync) → 削除 |
| DD-011 | `Document` | AGG-002 (集約根) | `DocumentIdentifier` | index → 更新 (sync) → 削除 |
| DD-012 | `Chunk` | AGG-002 (子) | 無し (Document + chunk_index で識別) | Document に従属 |
| DD-013 | `BlameEntry` | AGG-003 (集約根) | `(LibraryIdentifier, DocsPath, CommitSha)` | sync 時に生成・GC |
| DD-014 | `Preset` | AGG-004 (集約根) | `PresetIdentifier` | YAML ロード → バリデーション → 使用 |

### 5.1 エンティティ Rust 定義

```rust
// polydocs-domain/src/entity/library.rs

pub struct Library {
    pub identifier: LibraryIdentifier,
    pub name: LibraryName,
    pub repo: BaseUrl,
    pub branch: String,
    pub docs_path: DocsPath,
    pub base_url: BaseUrl,
    pub last_synced_sha: Option<CommitSha>,
    pub last_synced_at: Option<chrono::DateTime<chrono::Utc>>,
    pub staleness_thresholds: StalenessThresholds,
}

impl Library {
    /// Entity は infallible new (論点 1: Entity は smart constructor 不要)
    pub fn new(
        identifier: LibraryIdentifier,
        name: LibraryName,
        repo: BaseUrl,
        branch: String,
        docs_path: DocsPath,
        base_url: BaseUrl,
    ) -> Self { /* ... */ }

    pub fn update_synced_sha(&mut self, sha: CommitSha, synced_at: chrono::DateTime<chrono::Utc>) {
        self.last_synced_sha = Some(sha);
        self.last_synced_at = Some(synced_at);
    }
}

// polydocs-domain/src/entity/document.rs

pub struct Document {
    pub identifier: DocumentIdentifier,
    /// 自身を示す識別子以外は entity 名をフィールド名とする (AGENTS.md global rule)
    pub library: LibraryIdentifier,
    pub path: DocsPath,
    pub chunk_index: u32,
    pub title: Title,
    pub content: ChunkContent,
    pub url: Url,
    pub line_start: u32,
    pub line_end: u32,
    pub last_updated: chrono::DateTime<chrono::Utc>,
    pub function_signatures: Vec<FunctionSignature>,
    pub embedding: Option<Embedding>,
}

// polydocs-domain/src/entity/blame_entry.rs

pub struct BlameEntry {
    pub library: LibraryIdentifier,
    pub file_path: DocsPath,
    pub commit_sha: CommitSha,
    pub blame_lines: std::collections::HashMap<u32, BlameLineInfo>,
    pub cached_at: chrono::DateTime<chrono::Utc>,
}

pub struct BlameLineInfo {
    pub sha: CommitSha,
    pub author_time: chrono::DateTime<chrono::Utc>,
}

// polydocs-domain/src/entity/preset.rs

pub struct Preset {
    pub identifier: PresetIdentifier,
    pub name: LibraryName,
    pub repo: BaseUrl,
    pub branch: String,
    pub docs_path: DocsPath,
    pub base_url: BaseUrl,
    pub extensions: Vec<String>,
}
```

---

## 6. 値オブジェクト

論点 1: **value object のみ smart constructor** (`Result<Self, ValidationError>`) を採用する。Entity は infallible `new`。

| ID | 名前 | バリデーションルール | 所属 sub-domain |
|---|---|---|---|
| DD-020 | `LibraryIdentifier` | kebab-case パターン `^[a-z][a-z0-9-]*$`、空文字列不可 | Indexing |
| DD-021 | `LibraryName` | 1〜100 文字、空白トリム後に非空 | Indexing |
| DD-022 | `DocsPath` | 空文字列不可、パストラバーサル (`..`) 不可 | Indexing |
| DD-023 | `BaseUrl` | `https://` で始まる有効 URL | Indexing |
| DD-024 | `CommitSha` | 7〜64 文字の hex 文字列 | Indexing / Staleness |
| DD-025 | `ChunkContent` | 空文字列不可、最大 65536 バイト | Indexing |
| DD-026 | `Title` | 最大 512 文字 (空文字列許容) | Indexing |
| DD-027 | `Url` | 有効な URL 文字列 | Indexing |
| DD-028 | `FunctionSignature` | 空文字列不可 | Indexing |
| DD-029 | `Embedding` | `Vec<f32>` で **dim = 384 不変** | Search |
| DD-030 | `StalenessBand` | enum (Fresh / Recent / Stale / Outdated) | Staleness |
| DD-031 | `PresetIdentifier` | kebab-case、空文字列不可 | Preset |
| DD-032 | `DocumentIdentifier` | i64 (DB AUTOINCREMENT 由来) | Indexing |
| DD-033 | `StalenessThresholds` | fresh_days > 0、recent_days > fresh_days、stale_days > recent_days | Staleness |

### 6.1 値オブジェクト Rust 定義

```rust
// polydocs-domain/src/value_object/mod.rs

use std::borrow::Cow;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("invalid format: {field} — {reason}")]
    InvalidFormat { field: Cow<'static, str>, reason: String },
    #[error("value out of range: {field}")]
    OutOfRange { field: Cow<'static, str> },
    #[error("empty value not allowed: {field}")]
    EmptyValue { field: Cow<'static, str> },
}

// --- LibraryIdentifier ---

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LibraryIdentifier(String);

impl LibraryIdentifier {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        let re = regex::Regex::new(r"^[a-z][a-z0-9-]*$").unwrap();
        if value.is_empty() {
            return Err(ValidationError::EmptyValue { field: "LibraryIdentifier".into() });
        }
        if !re.is_match(&value) {
            return Err(ValidationError::InvalidFormat {
                field: "LibraryIdentifier".into(),
                reason: "must be kebab-case".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- LibraryName ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryName(String);

impl LibraryName {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(ValidationError::EmptyValue { field: "LibraryName".into() });
        }
        if trimmed.len() > 100 {
            return Err(ValidationError::OutOfRange { field: "LibraryName".into() });
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- DocsPath ---

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DocsPath(String);

impl DocsPath {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.is_empty() {
            return Err(ValidationError::EmptyValue { field: "DocsPath".into() });
        }
        if value.contains("..") {
            return Err(ValidationError::InvalidFormat {
                field: "DocsPath".into(),
                reason: "path traversal (..) is not allowed".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- BaseUrl ---

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct BaseUrl(String);

impl BaseUrl {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if !value.starts_with("https://") {
            return Err(ValidationError::InvalidFormat {
                field: "BaseUrl".into(),
                reason: "must start with https://".into(),
            });
        }
        // URL 構造の簡易検証
        url::Url::parse(&value).map_err(|_| ValidationError::InvalidFormat {
            field: "BaseUrl".into(),
            reason: "not a valid URL".into(),
        })?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- Title ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Title(String);

impl Title {
    /// 空文字列は許容 (タイトルなしドキュメントが存在する)
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.len() > 512 {
            return Err(ValidationError::OutOfRange { field: "Title".into() });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

impl Default for Title {
    fn default() -> Self { Self(String::new()) }
}

// --- Url ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Url(String);

impl Url {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        url::Url::parse(&value).map_err(|_| ValidationError::InvalidFormat {
            field: "Url".into(),
            reason: "not a valid URL".into(),
        })?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

impl Default for Url {
    fn default() -> Self { Self(String::new()) }
}

// --- FunctionSignature ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FunctionSignature(String);

impl FunctionSignature {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(ValidationError::EmptyValue { field: "FunctionSignature".into() });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- PresetIdentifier ---

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PresetIdentifier(String);

impl PresetIdentifier {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        let re = regex::Regex::new(r"^[a-z][a-z0-9-]*$").unwrap();
        if value.is_empty() {
            return Err(ValidationError::EmptyValue { field: "PresetIdentifier".into() });
        }
        if !re.is_match(&value) {
            return Err(ValidationError::InvalidFormat {
                field: "PresetIdentifier".into(),
                reason: "must be kebab-case".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- DocumentIdentifier ---

/// i64 (DB AUTOINCREMENT 由来)。smart constructor は不要だが From<i64> を実装
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DocumentIdentifier(i64);

impl DocumentIdentifier {
    pub fn as_i64(&self) -> i64 { self.0 }
}

impl From<i64> for DocumentIdentifier {
    fn from(v: i64) -> Self { Self(v) }
}

// --- Embedding (dim=384 invariant) ---

#[derive(Debug, Clone, PartialEq)]
pub struct Embedding(Vec<f32>);

impl Embedding {
    pub const DIM: usize = 384;

    pub fn new(values: Vec<f32>) -> Result<Self, ValidationError> {
        if values.len() != Self::DIM {
            return Err(ValidationError::OutOfRange { field: "Embedding.dim" });
        }
        Ok(Self(values))
    }

    pub fn as_slice(&self) -> &[f32] { &self.0 }
}

// --- StalenessBand ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StalenessBand {
    Fresh,    // < 30 days
    Recent,   // 30–180 days
    Stale,    // 180–365 days
    Outdated, // > 365 days
}

impl StalenessBand {
    pub fn is_warning(&self) -> bool {
        matches!(self, Self::Stale | Self::Outdated)
    }
}

// --- ChunkContent ---

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChunkContent(String);

impl ChunkContent {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(ValidationError::EmptyValue { field: "ChunkContent" });
        }
        if value.len() > 65536 {
            return Err(ValidationError::OutOfRange { field: "ChunkContent" });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- CommitSha ---

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct CommitSha(String);

impl CommitSha {
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if !(7..=64).contains(&value.len()) || !value.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ValidationError::InvalidFormat {
                field: "CommitSha",
                reason: "must be 7-64 hex chars".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

// --- StalenessThresholds ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalenessThresholds {
    pub fresh_days: u32,  // default 30
    pub recent_days: u32, // default 180
    pub stale_days: u32,  // default 365
}

impl StalenessThresholds {
    pub fn new(fresh_days: u32, recent_days: u32, stale_days: u32) -> Result<Self, ValidationError> {
        if fresh_days == 0 || recent_days <= fresh_days || stale_days <= recent_days {
            return Err(ValidationError::OutOfRange { field: "StalenessThresholds" });
        }
        Ok(Self { fresh_days, recent_days, stale_days })
    }

    pub fn default_thresholds() -> Self {
        Self { fresh_days: 30, recent_days: 180, stale_days: 365 }
    }
}
```

---

## 7. ドメインサービス

| ID | 名前 | 責務 | 関連集約 | sync/async |
|---|---|---|---|---|
| DD-040 | `HybridSearchService` | FTS5 BM25 + Vector 検索を RRF (α=1.0/β=1.0/k=60) で統合 | Document | async (I/O 依存の trait 呼び出し) |
| DD-041 | `StalenessCalculator` | age_days / staleness_band / is_latest / commits_behind を計算 | Library / Document | sync (純粋計算 + 現在時刻) |
| DD-042 | `ChunkingService` | heading-first + token cap 512 + code block intact chunking | Document | sync (純粋ロジック、外部 I/O 無し) |

### 7.1 HybridSearchService

```rust
// polydocs-domain/src/service/hybrid_search_service.rs

use crate::domain::port::{DocStore, DocStoreError, Embedder, EmbedderError, VectorStore, VectorStoreError};
use crate::domain::value_object::{DocumentIdentifier, LibraryIdentifier};

/// RRF パラメータ (SD-005 で確定した default 値)
pub struct RrfParameters {
    pub alpha: f64, // default 1.0
    pub beta: f64,  // default 1.0
    pub k: f64,     // default 60.0
}

impl Default for RrfParameters {
    fn default() -> Self {
        Self { alpha: 1.0, beta: 1.0, k: 60.0 }
    }
}

impl RrfParameters {
    pub fn fuse(
        &self,
        fts5_results: Vec<(DocumentIdentifier, f64)>,
        vector_results: Vec<(DocumentIdentifier, f64)>,
        limit: usize,
    ) -> Vec<ScoredDocument> {
        // RRF score = weight / (k + 0-based rank + 1)
        // 実装は score desc + document asc の stable tie-break と f64::total_cmp を使う。
        /* implementation omitted */
    }
}

pub struct HybridSearchService<D: DocStore, V: VectorStore, E: Embedder> {
    doc_store: D,
    vector_store: V,
    embedder: E,
    rrf: RrfParameters,
}

impl<D: DocStore, V: VectorStore, E: Embedder> HybridSearchService<D, V, E> {
    pub fn new(doc_store: D, vector_store: V, embedder: E, rrf: RrfParameters) -> Self {
        Self { doc_store, vector_store, embedder, rrf }
    }

    /// FTS5 BM25 + Vector の並行検索 → RRF 統合
    pub async fn search(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
        mode: SearchMode,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        match mode {
            SearchMode::Keyword => self.keyword(query, library, limit).await,
            SearchMode::Semantic => self.semantic(query, library, limit).await,
            SearchMode::Hybrid => self.hybrid(query, library, limit).await,
        }
    }

    async fn hybrid(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        // FTS5 と semantic branch (embed → vector search) を並行実行する。
        let search_limit = limit.saturating_mul(2);
        let keyword = self.doc_store.fts5_search(query, library, search_limit);
        let semantic = async {
            let embedding = self.embedder.embed(query).await?;
            self.vector_store
                .search(&embedding, library, search_limit)
                .await
                .map_err(HybridSearchError::from)
        };
        let (fts5_results, vector_results) = tokio::join!(keyword, semantic);

        let fts5_results = fts5_results.map_err(HybridSearchError::from)?;
        // Embedder / VectorStore 失敗時は FTS5-only degraded mode として継続する。
        Ok(self.rrf.fuse(fts5_results, vector_results.unwrap_or_default(), limit))
    }
}

pub struct ScoredDocument {
    pub document: DocumentIdentifier,
    pub score: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Hybrid,
    Keyword,
    Semantic,
}

/// Domain Service レベルの検索エラー (Per-UC error の `SearchUseCaseError` とは別)
#[derive(Debug, thiserror::Error)]
pub enum HybridSearchError {
    #[error("doc store error: {0}")]
    DocStore(#[from] crate::domain::port::DocStoreError),
    #[error("vector store error: {0}")]
    VectorStore(#[from] crate::domain::port::VectorStoreError),
    #[error("embedder error: {0}")]
    Embedder(#[from] crate::domain::port::EmbedderError),
}
```

### 7.2 StalenessCalculator

```rust
// polydocs-domain/src/service/staleness_calculator.rs

use crate::domain::entity::Document;
use crate::domain::value_object::{StalenessBand, StalenessThresholds};

pub struct StalenessInfo {
    pub age_days: u64,
    pub staleness_band: StalenessBand,
    pub is_latest: bool,
    pub commits_behind: u64,
}

pub struct StalenessCalculator;

impl StalenessCalculator {
    /// now は DI で受け取り (テスト容易性: 設計判断 #15)
    pub fn calculate(
        document: &Document,
        now: chrono::DateTime<chrono::Utc>,
        thresholds: &StalenessThresholds,
        library_last_synced_sha: Option<&crate::domain::value_object::CommitSha>,
        origin_head_sha: Option<&crate::domain::value_object::CommitSha>,
        commits_behind_count: u64,
    ) -> StalenessInfo {
        let age_days = (now - document.last_updated).num_days().max(0) as u64;
        let staleness_band = Self::band(age_days, thresholds);
        let is_latest = library_last_synced_sha
            .zip(origin_head_sha)
            .map(|(synced, head)| synced == head)
            .unwrap_or(false);

        StalenessInfo {
            age_days,
            staleness_band,
            is_latest,
            commits_behind: if is_latest { 0 } else { commits_behind_count },
        }
    }

    fn band(age_days: u64, thresholds: &StalenessThresholds) -> StalenessBand {
        if age_days < thresholds.fresh_days as u64 {
            StalenessBand::Fresh
        } else if age_days < thresholds.recent_days as u64 {
            StalenessBand::Recent
        } else if age_days <= thresholds.stale_days as u64 {
            StalenessBand::Stale
        } else {
            StalenessBand::Outdated
        }
    }
}
```

### 7.3 ChunkingService

```rust
// polydocs-domain/src/service/chunking_service.rs
// 純粋ロジック: 外部 I/O 無し → sync (論点 2)

use crate::domain::entity::Chunk;
use crate::domain::port::{Chunker, ChunkerError, ParsedDocument};
use crate::domain::value_object::{ChunkContent, DocsPath, Title};

/// heading-first + token cap 512 + code block intact (REQ-009, SD-009)
pub struct ChunkingService {
    pub token_cap: usize, // default 512
}

impl Default for ChunkingService {
    fn default() -> Self { Self { token_cap: 512 } }
}

impl ChunkingService {
    /// content をパース済みテキストから chunk 列を生成する。
    /// コードブロック (```...```) は必ず同一 chunk 内に収める。
    /// ChunkerError は §9.2 の port/mod.rs で 1 箇所定義 (CRITICAL-4 対応)。
    pub fn chunk(&self, content: &str, base_line: u32) -> Result<Vec<Chunk>, crate::domain::port::ChunkerError> {
        // heading-first split → code intact re-merge → token cap split。
        // token は ADR-002 の外部依存なし制約に合わせ、whitespace token として近似する。
        // fenced code block が token_cap を超える場合は code block intact を優先して cap 超過を許容する。
        // NUL byte は SplitFailed として拒否する。
        // 実装詳細は polydocs-domain 内 impl (Chunker trait と同一パッケージ)。
        /* implementation omitted: see polydocs-domain/src/service/chunking_service.rs */
    }
}

impl Chunker for ChunkingService {
    fn chunk(&self, document: &ParsedDocument, _path: &DocsPath) -> Result<Vec<Chunk>, ChunkerError> {
        self.chunk_with_title(&document.plain_text, 1, document.title.as_deref())
    }
}
```

---

## 8. ドメインイベント

**論点 4 の決定: v1 では Domain Event を採用しない。**

Use Case の fn return 値で状態変化を伝達し、metrics は `tracing` + `metrics_events` table で記録する。

将来 v2 で plugin / saga 拡張 (例: index 完了後の Webhook 通知) が必要になった場合に `LibraryIndexed` / `LibrarySynced` 等のイベントを導入して再検討する。

v1 の代替手段:
- `AddLibraryUseCase::execute` は `AddLibraryOutput { library_identifier, indexed_doc_count }` を返す
- `tracing::info!(event = "library_indexed", library = ?, count = ?)` で構造化ログを出力
- `metrics_events` table に `event_type = 'index'` として記録

---

## 9. リポジトリインターフェース (trait)

**DIP 準拠**: 全 trait は `polydocs-domain` (Domain) が所有し、実装は Infrastructure crate に委ねる (Interface Ownership Rule、基本設計書 §9.5)。

論点 2: I/O を伴う trait は `#[async_trait]`、pure は `sync`。
論点 3: Per-trait error enum を `thiserror` で個別定義。

### 9.1 trait 一覧

| ID | trait 名 | sync/async | error 型 | 所有 crate | impl crate |
|---|---|---|---|---|---|
| DD-050 | `VectorStore` | async | `VectorStoreError` | polydocs-domain | polydocs-infrastructure (dal/) |
| DD-051 | `DocStore` | async | `DocStoreError` | polydocs-domain | polydocs-infrastructure (dal/) |
| DD-052 | `Cloner` | async | `ClonerError` | polydocs-domain | polydocs-infrastructure (git/) |
| DD-053 | `Parser` | async | `ParserError` | polydocs-domain | polydocs-infrastructure (parsers/) |
| DD-054 | `ParserRegistry` | sync | `ParserError` | polydocs-domain | polydocs-infrastructure (parsers/) |
| DD-055 | `Chunker` | sync | `ChunkerError` | polydocs-domain | polydocs-domain (内 impl) |
| DD-056 | `Embedder` | async | `EmbedderError` | polydocs-domain | polydocs-infrastructure (embed/) |
| DD-057 | `Writer` | async | `WriterError` | polydocs-domain | polydocs-infrastructure (dal/) |
| DD-058 | `GitClient` | async | `GitClientError` | polydocs-domain | polydocs-infrastructure (git/) |
| DD-059 | `PresetRegistry` | sync | `PresetError` | polydocs-domain | polydocs-use-case |
| DD-060 | `UnitOfWork` | async | `UnitOfWorkError` | polydocs-domain | polydocs-infrastructure (dal/) |

### 9.2 trait 定義 (Rust syntax)

```rust
// polydocs-domain/src/port/mod.rs

use async_trait::async_trait;
use std::{future::Future, pin::Pin};
use crate::domain::entity::{Document, Library, BlameEntry, Preset};
use crate::domain::value_object::{
    LibraryIdentifier, CommitSha, DocumentIdentifier, Embedding, DocsPath,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// ─────────────────────────────────────────────
// VectorStore (DD-050)
// ─────────────────────────────────────────────

#[async_trait]
pub trait VectorStore: Send + Sync {
    async fn upsert(&self, document: DocumentIdentifier, embedding: &Embedding) -> Result<(), VectorStoreError>;
    async fn search(
        &self,
        query: &Embedding,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError>;
    async fn delete(&self, document: DocumentIdentifier) -> Result<(), VectorStoreError>;
    async fn delete_by_library(&self, library: &LibraryIdentifier) -> Result<(), VectorStoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum VectorStoreError {
    #[error("sqlite-vec error: {0}")]
    Backend(String),
    #[error("dimension mismatch: expected {expected}, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },
    #[error("vector store unavailable (degraded to FTS5-only mode)")]
    Unavailable,
}

// ─────────────────────────────────────────────
// DocStore (DD-051)
// ─────────────────────────────────────────────

#[async_trait]
pub trait DocStore: Send + Sync {
    async fn upsert_document(&self, document: &Document) -> Result<DocumentIdentifier, DocStoreError>;
    async fn fts5_search(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, DocStoreError>;
    async fn fetch_documents(
        &self,
        documents: &[DocumentIdentifier],
    ) -> Result<Vec<Document>, DocStoreError>;
    async fn delete_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<(), DocStoreError>;
    async fn get_library(&self, identifier: &LibraryIdentifier) -> Result<Option<Library>, DocStoreError>;
    async fn upsert_library(&self, library: &Library) -> Result<(), DocStoreError>;
    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError>;
    async fn delete_library(&self, identifier: &LibraryIdentifier) -> Result<(), DocStoreError>;
    async fn get_blame_entry(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        sha: &CommitSha,
    ) -> Result<Option<BlameEntry>, DocStoreError>;
    async fn upsert_blame_entry(&self, entry: &BlameEntry) -> Result<(), DocStoreError>;
    async fn gc_blame_cache(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError>;
    /// Returns the total number of indexed document chunks for `library`.
    /// Returns `0` when the library has no indexed documents (not an error).
    async fn count_documents_by_library(
        &self,
        library: &LibraryIdentifier,
    ) -> Result<u64, DocStoreError>;
    /// Queries `metrics_events` and returns aggregate statistics for the
    /// most recent `window_hours` hours. Returns a zeroed `MetricsSummary`
    /// when no events are found.
    async fn get_metrics_summary(&self, window_hours: u32)
    -> Result<MetricsSummary, DocStoreError>;
}

/// Aggregated metrics summary returned by `DocStore::get_metrics_summary`.
///
/// Covers the most recent `window_hours` hours of `metrics_events` records.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricsSummary {
    /// Total number of search events in the window.
    pub search_count: u64,
    /// Mean latency across all search events (ms). `0.0` when `search_count == 0`.
    pub avg_latency_ms: f64,
    /// 95th-percentile latency across all search events (ms). `0.0` when `search_count == 0`.
    pub p95_latency_ms: f64,
    /// Total number of events with `status = 'error'` (any `event_type`) in the window.
    pub index_error_count: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum DocStoreError {
    #[error("rusqlite error: {0}")]
    Sqlite(String),
    #[error("not found: library={library}")]
    NotFound { library: String },
    #[error("constraint violation: {0}")]
    Constraint(String),
    /// FTS5 query syntax error — SearchUseCase が自動 tokenize して retry する (CRITICAL-2)
    #[error("fts5 syntax error: {query}")]
    Fts5SyntaxError { query: String },
    /// SQLite ファイルがネットワーク経路上などで到達不可
    #[error("store unavailable: {reason}")]
    Unavailable { reason: String },
    /// WAL / journal corruption を検出
    #[error("database corruption detected: {detail}")]
    Corruption { detail: String },
    /// SQLite SQLITE_BUSY (busy_timeout 超過)
    #[error("database busy: {0}")]
    Busy(String),
}

// ─────────────────────────────────────────────
// Cloner (DD-052)
// ─────────────────────────────────────────────

#[async_trait]
pub trait Cloner: Send + Sync {
    /// sparse checkout で docs_path のみを取得
    async fn clone_sparse(
        &self,
        repo_url: &crate::domain::value_object::BaseUrl,
        branch: &str,
        docs_path: &DocsPath,
        dest: &std::path::Path,
    ) -> Result<CommitSha, ClonerError>;

    async fn fetch_head_sha(
        &self,
        repo_url: &crate::domain::value_object::BaseUrl,
        branch: &str,
    ) -> Result<CommitSha, ClonerError>;

    async fn diff_paths(
        &self,
        repo_path: &std::path::Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<Vec<DocsPath>, ClonerError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ClonerError {
    #[error("git error: {0}")]
    Git(String),
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("repository not found: {url}")]
    NotFound { url: String },
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
    #[error("network error: {0}")]
    Network(String),
}

// ─────────────────────────────────────────────
// Parser (DD-053) + ParserRegistry (DD-054)
// ─────────────────────────────────────────────

/// async: subprocess (asciidoctor / docutils) を tokio::process::Command で呼ぶため async
/// (HIGH-3 対応: 基本設計書 §5.1「tokio (subprocess 含む I/O-bound)」と整合)
/// Use Case 側で `spawn_blocking` は不要 (async trait に統一)
#[async_trait]
pub trait Parser: Send + Sync {
    async fn parse(&self, content: &str, path: &DocsPath) -> Result<ParsedDocument, ParserError>;
    fn supported_extension(&self) -> &str;
}

/// DTO: parser 出力の transient な構造体 (HIGH-12: Domain entity 化しない)
/// ParsedDocument は value object ではなく Parser→Chunker pipeline の中間 DTO。
/// 不変条件の強制対象外 (parser が生成した時点で信頼する)。
pub struct ParsedDocument {
    pub title: Option<String>,
    pub headings: Vec<String>,
    pub plain_text: String,
    pub code_blocks: Vec<CodeBlock>,
}

/// DTO: parser 出力のコードブロック表現 (同上)
pub struct CodeBlock {
    pub language: Option<String>,
    pub content: String,
    pub line_start: u32,
    pub line_end: u32,
}

/// 5 形式 (md / mdx / rst / adoc / lhs) を extension で dispatch
pub trait ParserRegistry: Send + Sync {
    fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser>;
    fn supported_extensions(&self) -> Vec<&'static str>;
}

#[derive(Debug, thiserror::Error)]
pub enum ParserError {
    #[error("subprocess failed: exit_code={code}, stderr={stderr}")]
    SubprocessFailed { code: i32, stderr: String },
    #[error("adapter not found: binary={binary}")]
    AdaptorMissing { binary: String },
    #[error("parse error: {reason}")]
    ParseFailed { reason: String },
    #[error("unsupported extension: {ext}")]
    UnsupportedExtension { ext: String },
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
}

// ─────────────────────────────────────────────
// Chunker (DD-055) — polydocs-domain 内 impl
// ─────────────────────────────────────────────

/// sync: 純粋ロジック、外部 I/O 無し (基本設計書 §5.1)
pub trait Chunker: Send + Sync {
    fn chunk(
        &self,
        document: &ParsedDocument,
        path: &DocsPath,
    ) -> Result<Vec<crate::domain::entity::Chunk>, ChunkerError>;
}

/// CRITICAL-4: ChunkerError は port/mod.rs の 1 箇所のみ定義
/// §7.3 ChunkingService からも `use crate::domain::port::ChunkerError` で参照する
#[derive(Debug, thiserror::Error)]
pub enum ChunkerError {
    #[error("content validation failed: {0}")]
    Validation(#[from] crate::domain::value_object::ValidationError),
    #[error("chunk splitting failed: {reason}")]
    SplitFailed { reason: String },
}

// ─────────────────────────────────────────────
// Embedder (DD-056)
// ─────────────────────────────────────────────

#[async_trait]
pub trait Embedder: Send + Sync {
    /// all-MiniLM-L6-v2 (384 dim) で text を embed
    async fn embed(&self, text: &str) -> Result<Embedding, EmbedderError>;
    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError>;
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedderError {
    #[error("model not found: {path}")]
    ModelNotFound { path: String },
    #[error("inference failed: {0}")]
    InferenceFailed(String),
    #[error("model download failed: {0}")]
    DownloadFailed(String),
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
    #[error("embedder unavailable (FTS5-only degraded mode active)")]
    Unavailable,
}

// ─────────────────────────────────────────────
// Writer (DD-057)
// ─────────────────────────────────────────────

#[async_trait]
pub trait Writer: Send + Sync {
    /// documents + documents_fts (trigger) + documents_vec を 1 transaction で書き込む
    async fn write_documents(
        &self,
        library: &LibraryIdentifier,
        documents: &[Document],
    ) -> Result<u64, WriterError>;

    async fn delete_documents_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, WriterError>;
}

#[derive(Debug, thiserror::Error)]
pub enum WriterError {
    #[error("write failed: {0}")]
    Write(String),
    #[error("transaction failed: {0}")]
    Transaction(String),
}

// ─────────────────────────────────────────────
// GitClient (DD-058)
// ─────────────────────────────────────────────

#[async_trait]
pub trait GitClient: Send + Sync {
    /// file 単位 git blame --porcelain を実行し BlameEntry を返す
    /// HIGH-8 対応: caller が library を渡すことで空文字列 unwrap() を排除
    async fn blame(
        &self,
        repo_path: &std::path::Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError>;

    async fn log_commits_behind(
        &self,
        repo_path: &std::path::Path,
        from_sha: &CommitSha,
        to_sha: &CommitSha,
        docs_path: &DocsPath,
    ) -> Result<u64, GitClientError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GitClientError {
    #[error("git operation failed: {0}")]
    Operation(String),
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("not found")]
    NotFound,
    #[error("timeout after {seconds}s")]
    Timeout { seconds: u64 },
}

// ─────────────────────────────────────────────
// PresetRegistry (DD-059)
// ─────────────────────────────────────────────

/// sync: YAML ロード済みキャッシュへの参照
pub trait PresetRegistry: Send + Sync {
    fn get<'a>(&'a self, name: &str) -> Option<&'a Preset>;
    fn all<'a>(&'a self) -> Vec<&'a Preset>;
    fn is_trusted_origin(&self, url: &str) -> bool;
}

#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("preset not found: {name}")]
    NotFound { name: String },
    #[error("validation failed: {field} — {reason}")]
    ValidationFailed { field: String, reason: String },
    #[error("yaml parse error: {0}")]
    YamlParse(String),
}

// ─────────────────────────────────────────────
// UnitOfWork (DD-060) — 論点 8: transaction 抽象
// ─────────────────────────────────────────────

/// CRITICAL-3 対応: Generic Associated Type (GAT, Rust 1.65+ stable) で
/// `Repositories` の lifetime を `&self` と結びつける。
/// HRTB `for<'a>` を用いて closure 引数の borrow と BoxFuture の lifetime を一致させる。
///
/// ```rust
/// // 使用例 (SyncLibraryUseCase 内)
/// uow.execute(Box::new(|repos| Box::pin(async move {
///     repos.writer().write_documents(&lib, &docs).await?;
///     Ok(count)
/// }))).await?;
/// ```
pub trait UnitOfWorkRepositories: Send {
    fn doc_store(&self) -> &dyn DocStore;
    fn writer(&self) -> &dyn Writer;
}

pub trait UnitOfWork: Send + Sync {
    /// 'a は execute の &self borrow と repos borrow を結ぶ GAT lifetime
    type Repositories<'a>: UnitOfWorkRepositories + Send + 'a where Self: 'a;

    /// closure 内の処理を 1 SQLite DEFERRED transaction にまとめる。
    /// operation は `BoxFuture` を返す HRTB closure。
    fn execute<'s, T>(
        &'s self,
        operation: Box<
            dyn for<'a> FnOnce(&'a Self::Repositories<'a>) -> BoxFuture<'a, Result<T, UnitOfWorkError>>
                + Send
                + 's,
        >,
    ) -> BoxFuture<'s, Result<T, UnitOfWorkError>>
    where
        T: Send + 's;
}

#[derive(Debug, thiserror::Error)]
pub enum UnitOfWorkError {
    #[error("transaction begin failed: {0}")]
    Begin(String),
    #[error("transaction commit failed: {0}")]
    Commit(String),
    #[error("transaction rollback: {0}")]
    Rollback(String),
    #[error("operation error: {0}")]
    Operation(String),
}
```

---

## 10. 仕様/ポリシー

| ID | 仕様名 | 対象 | ビジネスルール |
|---|---|---|---|
| DD-070 | `TrustOriginPolicy` | `ManageTrustUseCase` | preset registry に登録済みの origin はデフォルト allowlist。unknown origin のクローンは interactive 確認または `--ci` で非ゼロ exit (REQ-011) |
| DD-071 | `StalenessPolicy` | `StalenessCalculator` | fresh < 30d / recent 30–180d / stale 180–365d / outdated > 365d。閾値は Library.staleness_thresholds で上書き可能 |
| DD-072 | `BlameAmortizePolicy` | `GitClient` / `StalenessCalculator` | chunk 単位 blame は禁止。file 単位 `git blame --porcelain` を 1 回実行してキャッシュ (REQ-NF-003 対応) |
| DD-073 | `CodeBlockIntactPolicy` | `ChunkingService` | fenced code block (``` ``` ```) の開始タグと終了タグは必ず同一 chunk 内に収める (REQ-009) |
| DD-074 | `EmbeddingDimInvariantPolicy` | `Embedding` value object | dim = 384 は不変。異なる dim は ValidationError (all-MiniLM-L6-v2 固定) |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review 反映: CRITICAL-2 (DocStoreError::Fts5SyntaxError 追加)、CRITICAL-3 (UnitOfWork::execute を GAT + HRTB に書き直し)、CRITICAL-4 (ChunkerError 二重定義解消、§9.2 側 1 箇所に統合)、CRITICAL-5 (SearchError → HybridSearchError に rename)、HIGH-1 (残り 8 件 value object impl 追加: LibraryName / DocsPath / BaseUrl / Title / Url / FunctionSignature / PresetIdentifier / DocumentIdentifier)、HIGH-3 (Parser trait を async fn 化)、HIGH-8 (GitClient::blame に library 引数追加)、HIGH-12 (ParsedDocument を DTO として明示)、MEDIUM-7 (集約境界図 Library→Document を composition から association に修正)、ValidationError.field を Cow<'static, str> に変更、論点 6-12 の展開 file 注記を §1.2 に追加 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映: version 1.2.0、status: review (iter 3 reviewer 待ち)。domain.md 自体への直接変更は無し (iter 2 指摘は use-case.md / infrastructure.md 側の修正)。 |
| 1.3.0 | 2026-05-25 | lihs | crate 命名を Layer 名と統一: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 旧 crate (`polydocs-core` / `polydocs-preset` / `polydocs-cli` / `polydocs-mcp` / `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git`) を Layer crate + 内部 mod に集約。 ADR-001 v2.0.0 と整合 |

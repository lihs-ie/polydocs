---
title: 詳細設計書 — infrastructure (polydocs)
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# 詳細設計書 — インフラストラクチャ層 (polydocs)

## 1. はじめに

### 1.1 目的

本文書は、polydocs の Infrastructure 層 (`polydocs-infrastructure` crate 内の 4 mod: dal / git / embed / parsers) の詳細設計を定義する。[ドメイン層設計書](./domain.md) §9 で定義した全 trait の concrete 実装を記述し、SQLite 接続設定・ORM 方針・キャッシュ戦略・UnitOfWork 動作を明確化する。

### 1.2 設計判断台帳 v2 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 2 | Mixed sync/async — I/O は `#[async_trait]` | §3 各 impl |
| 3 | Per-trait error enum | §3 (domain.md の型を再利用) |
| 8 | Use Case が UnitOfWork を握る (`SqliteUnitOfWork`) | §5 |
| 9 | blame_cache GC: sync 完了時に旧 commit_sha 行を DELETE | §7.1 |
| 10 | Model file: XDG Base Directory 準拠 (`$XDG_DATA_HOME/polydocs/models/`) | §7.3 |

### 1.3 DIP 遵守方針

**全 trait の定義は `polydocs-domain` (Domain) が所有する。本文書に記述する Infrastructure crate は `impl` のみを提供し、trait を再定義しない。**

依存方向: Infrastructure → Domain のみ。Domain → Infrastructure は禁止。

### 1.4 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [ドメイン層設計書](./domain.md) | 全 trait 定義 (DD-050〜DD-060) |
| 上流 | [ユースケース層設計書](./use-case.md) | トランザクション境界 |
| 同層 | [ACL 設計書](./acl.md) | Adapter 詳細 (subprocess / candle / git2) |
| 関連 | [基本設計書](../02-system-design/system-design.md) | SQLite schema (§8)、crate 構成 (§4.2) |

---

## 2. レイヤー構成における位置づけ

### 2.1 コンポーネント図

```mermaid
graph TD
    subgraph Presentation["Presentation Layer (polydocs-presentation)"]
        CLI["cli/"]
        MCP["mcp/"]
    end

    subgraph Application["Application Layer (polydocs-use-case)"]
        PRESET["Use Case Handlers"]
    end

    subgraph Domain["Domain Layer (polydocs-domain)"]
        TRAITS["trait ports:\nVectorStore / DocStore / Cloner\nParser / Chunker / Embedder\nWriter / GitClient / PresetRegistry\nUnitOfWork"]
        SERVICES["Domain Services:\nHybridSearchService\nStalenessCalculator\nChunkingService"]
    end

    subgraph Infrastructure["Infrastructure Layer ★本文書の対象 (polydocs-infrastructure)"]
        DAL["dal/\nSqliteDocStore\nSqliteVecStore\nSqliteUnitOfWork"]
        GIT["git/\nGit2Cloner\nGit2GitClient"]
        EMBED["embed/\nCandleEmbedder\nHuggingFaceModelDownloader"]
        PARSERS["parsers/\nMdParser / MdxParser\nRstParser / AdocParser / LhsParser\nDefaultParserRegistry"]
    end

    subgraph Storage["Storage"]
        SQLITE[("SQLite\nFTS5 + sqlite-vec\n6 tables")]
        FS["Filesystem\ngit repos (temp)\nmodels (XDG_DATA_HOME)"]
    end

    CLI --> PRESET
    MCP --> PRESET
    PRESET --> TRAITS
    PRESET --> SERVICES
    DAL -.->|"implements"| TRAITS
    GIT -.->|"implements"| TRAITS
    EMBED -.->|"implements"| TRAITS
    PARSERS -.->|"implements"| TRAITS
    DAL --> SQLITE
    GIT --> FS
    EMBED --> FS
```

### 2.2 コンポーネント一覧

> **注意: DD ID 空間の分離**
> 本節の DD-111〜DD-126 は Infrastructure 層 (polydocs-infrastructure 内の dal / git / embed / parsers mod) のコンポーネント ID であり、
> use-case.md の DD-101〜DD-111 (Application 層 Use Case) とは独立した ID 空間を持つ。
> 同一番号 (例: DD-111) が両 file に存在するが、それぞれ `SqliteDocStore` (本 file) と `ReadDocumentUseCase` (use-case.md) を指す別物である。

| ID | 名前 | 種別 | 実装 trait | mod |
|---|---|---|---|---|
| DD-111 | `SqliteDocStore` | リポジトリ実装 | `DocStore` (DD-051) | dal/ |
| DD-112 | `SqliteVecStore` | リポジトリ実装 | `VectorStore` (DD-050) | dal/ |
| DD-113 | `SqliteBlameCache` | 内部型 (trait 化なし) | — | dal/ |
| DD-114 | `SqliteUnitOfWork` | トランザクション管理 | `UnitOfWork` (DD-060) | dal/ |
| DD-115 | `SqliteWriter` | Writer 実装 | `Writer` (DD-057) | dal/ |
| DD-116 | `Git2Cloner` | Cloner 実装 | `Cloner` (DD-052) | git/ |
| DD-117 | `Git2GitClient` | GitClient 実装 | `GitClient` (DD-058) | git/ |
| DD-118 | `CandleEmbedder` | Embedder 実装 | `Embedder` (DD-056) | embed/ |
| DD-119 | `HuggingFaceModelDownloader` | 補助型 | — | embed/ |
| DD-120 | `MdParser` | Parser 実装 | `Parser` (DD-053) | parsers/ |
| DD-121 | `MdxParser` | Parser 実装 | `Parser` (DD-053) | parsers/ |
| DD-122 | `RstParser` | Parser 実装 | `Parser` (DD-053) | parsers/ |
| DD-123 | `AdocParser` | Parser 実装 (subprocess) | `Parser` (DD-053) | parsers/ |
| DD-124 | `LhsParser` | Parser 実装 | `Parser` (DD-053) | parsers/ |
| DD-125 | `DefaultParserRegistry` | ParserRegistry 実装 | `ParserRegistry` (DD-054) | parsers/ |
| DD-126 | `YamlPresetRegistry` | PresetRegistry 実装 | `PresetRegistry` (DD-059) | polydocs-use-case |

---

## 3. リポジトリ実装

### 3.1 リポジトリ実装一覧

| ID | 実装クラス | インターフェース | 永続化先 | データアクセス |
|---|---|---|---|---|
| DD-111 | `SqliteDocStore` | `DocStore` | SQLite (documents / libraries / blame_cache / metrics_events) | rusqlite 生 SQL |
| DD-112 | `SqliteVecStore` | `VectorStore` | SQLite (documents_vec via sqlite-vec extension) | rusqlite + sqlite-vec |
| DD-114 | `SqliteUnitOfWork` | `UnitOfWork` | SQLite transaction | rusqlite connection + transaction gate |
| DD-115 | `SqliteWriter` | `Writer` | SQLite (documents + trigger → documents_fts + documents_vec) | rusqlite |
| DD-116 | `Git2Cloner` | `Cloner` | Filesystem (git clone) | git2 0.21 |
| DD-117 | `Git2GitClient` | `GitClient` | Filesystem (git repo) | git2 0.21 |
| DD-118 | `CandleEmbedder` | `Embedder` | In-memory (candle model) | candle-core 0.10.2 |

`polydocs-infrastructure` crate 内の 4 mod (dal/ / git/ / embed/ / parsers/) に集約。

### 3.2 ドメインモデル ⇔ 永続化モデル マッピング

| ドメインモデル | 永続化テーブル | マッピング方針 |
|---|---|---|
| `Library` (集約根) | `libraries` | 1対1。`identifier` → `name` (PK)。`last_synced_sha` → TEXT (nullable) |
| `Document` (集約根) | `documents` | 1対1。`library` (FK) → `library` (TEXT FK)。`embedding` は `documents_vec` に分離 |
| `Chunk` (子 entity) | `documents` の 1 行 (chunk_index 付き) | Document + Chunk が `documents` の 1 行を共有。`chunk_index` で区別 |
| `Embedding` (value object) | `documents_vec` | `doc_id` (FK → documents.id) + `embedding` (FLOAT[384]) |
| `BlameEntry` (集約根) | `blame_cache` | `(library, file_path, commit_sha)` 複合 PK。`blame_json` に JSON シリアライズ |
| `StalenessThresholds` (value object) | `libraries` | `staleness_fresh_days` / `staleness_recent_days` / `staleness_stale_days` 各カラム |

### 3.3 マッピング Rust 実装 (抜粋)

```rust
// polydocs-infrastructure/src/dal/mapper/document_mapper.rs

use polydocs_domain::domain::entity::Document;
use polydocs_domain::domain::value_object::{
    LibraryIdentifier, DocumentIdentifier, ChunkContent, Title, Url, DocsPath,
};
use rusqlite::Row;

pub fn from_row(row: &Row<'_>) -> rusqlite::Result<Document> {
    Ok(Document {
        identifier: DocumentIdentifier::from(row.get::<_, i64>("id")?),
        library: LibraryIdentifier::new(row.get::<_, String>("library")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(0, e.to_string(), rusqlite::types::Type::Text))?,
        path: DocsPath::new(row.get::<_, String>("path")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(1, e.to_string(), rusqlite::types::Type::Text))?,
        chunk_index: row.get("chunk_index")?,
        title: Title::new(row.get::<_, String>("title")?).unwrap_or_default(),
        content: ChunkContent::new(row.get::<_, String>("content")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(2, e.to_string(), rusqlite::types::Type::Text))?,
        url: Url::new(row.get::<_, String>("url")?).unwrap_or_default(),
        line_start: row.get("line_start")?,
        line_end: row.get("line_end")?,
        last_updated: row.get("last_updated")?,
        function_signatures: serde_json::from_str(
            &row.get::<_, String>("function_signatures").unwrap_or_else(|_| "[]".into())
        ).unwrap_or_default(),
        embedding: None, // 別クエリで documents_vec から取得
    })
}

// polydocs-infrastructure/src/dal/mapper/blame_entry_mapper.rs

use polydocs_domain::domain::entity::{BlameEntry, BlameLineInfo};
use std::collections::HashMap;

pub fn blame_entry_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BlameEntry> {
    let blame_json: String = row.get("blame_json")?;
    let blame_lines: HashMap<u32, BlameLineInfo> = serde_json::from_str(&blame_json)
        .map_err(|e| rusqlite::Error::InvalidColumnType(0, e.to_string(), rusqlite::types::Type::Text))?;
    // HIGH-10: unwrap() を map_err に統一 (DB 直接編集 / schema drift による invalid データに対して panic しない)
    Ok(BlameEntry {
        library: LibraryIdentifier::new(row.get::<_, String>("library")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(1, e.to_string(), rusqlite::types::Type::Text))?,
        file_path: DocsPath::new(row.get::<_, String>("file_path")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(2, e.to_string(), rusqlite::types::Type::Text))?,
        commit_sha: CommitSha::new(row.get::<_, String>("commit_sha")?)
            .map_err(|e| rusqlite::Error::InvalidColumnType(3, e.to_string(), rusqlite::types::Type::Text))?,
        blame_lines,
        cached_at: row.get("cached_at")?,
    })
}
```

---

## 4. ORM/クエリビルダ設定

### 4.1 rusqlite 設定方針

polydocs は **rusqlite 生 SQL** を採用する (ORM なし)。理由: polydocs は単純な CRUD + 専用拡張 (FTS5 / sqlite-vec) の組み合わせであり、ORM のオーバーヘッドが検索 latency に影響するリスクを避ける。

```rust
// polydocs-infrastructure/src/dal/connection.rs

use rusqlite::{Connection, OpenFlags};

pub fn open_connection(db_path: &std::path::Path) -> rusqlite::Result<Connection> {
    register_sqlite_vec_auto_extension();
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;

    configure_pragmas(&conn)?;
    verify_sqlite_vec(&conn)?;
    run_migrations(&mut conn)?;
    Ok(conn)
}
```

### 4.2 N+1 防止方針

| 問題箇所 | 防止手段 |
|---|---|
| chunk 一覧取得 | `SELECT * FROM documents WHERE id IN (...)` で IN 句 batch 取得 (fetch_documents) |
| FTS5 + metadata 結合 | `documents_fts` は UNINDEXED `doc_id` を持ち、JOIN 1 回で取得 |
| blame 一括取得 | file 単位 `git blame --porcelain` を 1 回実行して全行をキャッシュ (BlameAmortizePolicy) |
| library 一覧 + chunk 数 | `SELECT library, COUNT(*) FROM documents GROUP BY library` で 1 クエリ |

```sql
-- fetch_documents の実装例 (N+1 防止)
WITH requested(ord, id) AS (VALUES (0, ?1), (1, ?2), (2, ?3))
SELECT
  d.id, d.library, d.path, d.chunk_index, d.title, d.content,
  d.url, d.line_start, d.line_end, d.last_updated, d.function_signatures
FROM requested r
JOIN documents d ON d.id = r.id
ORDER BY r.ord;
```

### 4.3 ページネーション方針

| UC | 方式 | 実装 |
|---|---|---|
| SearchUseCase | LIMIT N (max 20) | `LIMIT ?` で上位 N 件のみ取得 |
| ListLibraries | 全件 (制限なし) | library 数は少数 (100 以下) のため制限なし |
| GetMetrics | LIMIT 24h 集計 | `WHERE timestamp > datetime('now', '-24 hours')` |

keyset pagination は v2 で需要が確認された場合に追加検討。v1 は LIMIT + OFFSET (search は LIMIT のみ)。

---

## 5. トランザクション管理

### 5.0 SqliteUnitOfWork 動作シーケンス

```mermaid
sequenceDiagram
    participant UC as SyncLibraryUseCase
    participant UoW as SqliteUnitOfWork
    participant Conn as rusqlite::Connection (Mutex)
    participant Writer as SqliteWriter
    participant DocStore as SqliteDocStore
    participant FTS as documents_fts (trigger)
    participant VecStore as documents_vec

    UC->>UoW: execute(closure)
    UoW->>UoW: transaction_gate.lock()
    UoW->>Conn: lock()
    Conn-->>UoW: MutexGuard
    UoW->>Conn: BEGIN DEFERRED;
    Conn-->>UoW: OK
    UoW->>Conn: unlock()

    UC->>Writer: write_documents(library, new_documents)
    loop for each Document
        Writer->>Conn: INSERT ... ON CONFLICT DO UPDATE RETURNING id
        Conn->>FTS: AFTER INSERT trigger → INSERT INTO documents_fts
        Writer->>Conn: UPDATE documents_vec, then INSERT if absent
    end
    Writer-->>UC: doc_count

    UC->>DocStore: upsert_library(updated_library)
    DocStore->>Conn: INSERT OR REPLACE INTO libraries (...)
    Conn-->>DocStore: OK

    UC->>DocStore: gc_blame_cache(library, path, latest_sha)
    DocStore->>Conn: DELETE FROM blame_cache WHERE commit_sha != latest_sha
    Conn-->>DocStore: deleted_count

    alt 全操作成功
        UoW->>Conn: lock()
        UoW->>Conn: COMMIT;
        Conn-->>UoW: OK
        UoW->>Conn: unlock()
        UoW->>UoW: transaction_gate.unlock()
        UoW-->>UC: Ok(result)
    else いずれか失敗
        UoW->>Conn: lock()
        UoW->>Conn: ROLLBACK;
        Conn-->>UoW: OK
        UoW->>Conn: unlock()
        UoW->>UoW: transaction_gate.unlock()
        UoW-->>UC: Err(UnitOfWorkError)
    end
```

### 5.1 SqliteUnitOfWork の動作詳細 (論点 8)

```rust
// polydocs-infrastructure/src/dal/unit_of_work.rs

use polydocs_domain::domain::port::{UnitOfWork, UnitOfWorkError, UnitOfWorkRepositories};
use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::Mutex;

/// CRITICAL-3 / HIGH-5 対応:
/// `UnitOfWork` trait の GAT + HRTB 仕様に合わせた concrete 実装。
/// `SqliteRepositories<'a>` は UoW 専用 store を持つ。
/// 通常 store は transaction_gate を取得するが、UoW 専用 store は gate を bypass して
/// 既存 transaction に参加する。
pub struct SqliteRepositories<'a> {
    pub doc_store: &'a SqliteDocStore,
    pub writer: &'a SqliteWriter,
}

impl<'a> UnitOfWorkRepositories for SqliteRepositories<'a> {
    fn doc_store(&self) -> &dyn DocStore {
        self.doc_store
    }

    fn writer(&self) -> &dyn Writer {
        self.writer
    }
}

pub struct SqliteUnitOfWork {
    /// polydocs は single connection (基本設計書 §6.2: connection pool 不要)
    doc_store: SqliteDocStore,
    writer: SqliteWriter,
    connection: Arc<Mutex<rusqlite::Connection>>,
    transaction_gate: Arc<Mutex<()>>,
}

impl UnitOfWork for SqliteUnitOfWork {
    /// GAT: Repositories<'a> に 'a を結ぶことで repos の borrow が execute の &self に限定される
    type Repositories<'a> = SqliteRepositories<'a> where Self: 'a;

    fn execute<'s, T>(
        &'s self,
        operation: Box<
            dyn for<'a> FnOnce(&'a Self::Repositories<'a>) -> BoxFuture<'a, Result<T, UnitOfWorkError>>
                + Send
                + 's,
        >,
    ) -> BoxFuture<'s, Result<T, UnitOfWorkError>>
    where
        T: Send + 's,
    {
        async move {
            // transaction_gate は同じ connection を使う通常 store を transaction 終了まで待機させる。
            // connection mutex は SQL 実行ごとに短く取得し、UoW 内 repos の再入 lock deadlock を避ける。
            let _transaction_guard = self.transaction_gate.lock().await;

            {
                let conn = self.connection.lock().await;
                conn.execute_batch("BEGIN DEFERRED;")
                    .map_err(|e| UnitOfWorkError::Begin(e.to_string()))?;
            }

            // repos は &self に lifetime を縛る (スタック上に置いて operation に借用渡し)
            let repos = SqliteRepositories {
                doc_store: &self.doc_store,
                writer: &self.writer,
            };

            match operation(&repos).await {
                Ok(result) => {
                    let conn = self.connection.lock().await;
                    if let Err(e) = conn.execute_batch("COMMIT;") {
                        let commit_error = e.to_string();
                        return match conn.execute_batch("ROLLBACK;") {
                            Ok(()) => Err(UnitOfWorkError::Commit(commit_error)),
                            Err(rollback) => Err(UnitOfWorkError::Rollback(format!(
                                "{commit_error}; rollback after failed commit also failed: {rollback}"
                            ))),
                        };
                    }
                    Ok(result)
                }
                Err(e) => {
                    let conn = self.connection.lock().await;
                    let _ = conn.execute_batch("ROLLBACK;");
                    Err(e.into())
                }
            }
        }
    }
}
```

### 5.2 SQLite trigger による documents_fts 自動同期

documents INSERT/DELETE 時に documents_fts を trigger で自動同期する (基本設計書 §8)。

```sql
-- documents_fts の自動同期 trigger (schema 初期化時に一度だけ実行)
CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts
USING fts5(title, content, library UNINDEXED, doc_id UNINDEXED, content='documents', content_rowid='id');

CREATE TRIGGER IF NOT EXISTS documents_ai AFTER INSERT ON documents BEGIN
  INSERT INTO documents_fts(rowid, title, content, library, doc_id)
  VALUES (new.id, new.title, new.content, new.library, new.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_ad AFTER DELETE ON documents BEGIN
  INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
  VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_au AFTER UPDATE ON documents BEGIN
  INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
  VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
  INSERT INTO documents_fts(rowid, title, content, library, doc_id)
  VALUES (new.id, new.title, new.content, new.library, new.id);
END;
```

**documents_vec の同期**: sqlite-vec は trigger 内での INSERT をサポートしないため、`SqliteWriter::write_documents` が `documents` / `documents_fts` (trigger 経由) / `documents_vec` への書き込みを **1 transaction** にまとめて明示的に呼び出す (基本設計書 §8)。

```rust
// polydocs-infrastructure/src/dal/writer.rs

#[async_trait]
impl Writer for SqliteWriter {
    async fn write_documents(
        &self,
        library: &LibraryIdentifier,
        documents: &[Document],
    ) -> Result<u64, WriterError> {
        let conn = self.connection.lock().await;
        let mut count = 0u64;

        for doc in documents {
            // 1. documents UPSERT (trigger → documents_fts 自動同期)
            let doc_id = conn.query_row(
                "INSERT INTO documents
                 (library, path, chunk_index, title, content, url,
                  line_start, line_end, last_updated, function_signatures)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(library, path, chunk_index) DO UPDATE SET
                    title = excluded.title,
                    content = excluded.content,
                    url = excluded.url,
                    line_start = excluded.line_start,
                    line_end = excluded.line_end,
                    last_updated = excluded.last_updated,
                    function_signatures = excluded.function_signatures
                 RETURNING id",
                rusqlite::params![
                    library.as_str(), doc.path.as_str(), doc.chunk_index,
                    doc.title.as_str(), doc.content.as_str(), doc.url.as_str(),
                    doc.line_start, doc.line_end, doc.last_updated.to_rfc3339(),
                    serde_json::to_string(&doc.function_signatures).unwrap_or_default()
                ],
                |row| row.get::<_, i64>(0),
            ).map_err(|e| WriterError::Write(e.to_string()))?;

            // 2. documents_vec UPSERT (明示書き込み、trigger 非対応)
            if let Some(embedding) = &doc.embedding {
                let embedding_bytes: &[u8] = bytemuck::cast_slice(embedding.as_slice());
                let rows = conn.execute(
                    "UPDATE documents_vec SET embedding = ?2 WHERE doc_id = ?1",
                    rusqlite::params![doc_id, embedding_bytes],
                ).map_err(|e| WriterError::Write(e.to_string()))?;
                if rows == 0 {
                    conn.execute(
                        "INSERT INTO documents_vec (doc_id, embedding) VALUES (?1, ?2)",
                        rusqlite::params![doc_id, embedding_bytes],
                    ).map_err(|e| WriterError::Write(e.to_string()))?;
                }
            }
            count += 1;
        }
        Ok(count)
    }
}
```

### 5.3 トランザクション伝播設定

| 伝播レベル | 説明 | 適用ケース |
|---|---|---|
| DEFERRED | 最初の読み書き時まで lock を遅延 | デフォルト (全 Command UC) |
| IMMEDIATE | BEGIN 直後に write lock を取得 | 不使用 (WAL mode で DEFERRED で十分) |
| EXCLUSIVE | 最強 lock | 不使用 |

SQLite WAL mode では DEFERRED + 複数 reader が concurrent に動作するため、polydocs の single process 用途では DEFERRED で十分。

---

## 6. データベースクライアント設定

### 6.1 接続設定

```rust
// polydocs-infrastructure/src/dal/connection.rs (§4.1 の詳細)

fn configure_connection(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(r#"
        PRAGMA journal_mode = WAL;
        PRAGMA busy_timeout = 5000;
        PRAGMA foreign_keys = ON;
        PRAGMA cache_size = -8000;  -- 8 MB page cache
        PRAGMA temp_store = MEMORY;
        PRAGMA mmap_size = 268435456;  -- 256 MB mmap
    "#)
}
```

### 6.2 コネクションプール設定

polydocs は **single process / single connection** で十分 (基本設計書 §6.2、connection pool 不要)。

理由: polydocs は CLI ツールとして単一プロセスで動作し、MCP server 起動時も stdio I/O は single-thread-per-request。WAL mode により複数 reader が concurrent に動作するが、writer は tokio::sync::Mutex で直列化する。`r2d2` 等のコネクションプールは使用しない。

| 設定 | 値 | 説明 |
|---|---|---|
| connection 数 | 1 | single connection、Mutex で排他制御 |
| busy_timeout | 5000 ms | lock 待機最大 5 秒 |
| WAL mode | 有効 | concurrent read を可能にする |
| mmap_size | 256 MB | 大規模 index での I/O 削減 |

### 6.3 sqlite-vec 初期化と health check

```rust
// polydocs-infrastructure/src/dal/connection.rs

fn verify_sqlite_vec(conn: &Connection) -> rusqlite::Result<()> {
    // sqlite-vec =0.1.9 (厳格 pin、ADR-003 v2.0.0 / 基本設計書 §4.2)
    // static auto extension 登録後、vec0 が使えるかを temp table で検証する。
    conn.execute_batch(
        "CREATE VIRTUAL TABLE temp._vec_health_check USING vec0(val FLOAT[1]);
         DROP TABLE temp._vec_health_check;"
    )
}
```

---

## 7. キャッシュ戦略

### 7.1 blame_cache (SQLite テーブル) と GC (論点 9)

`blame_cache` テーブルは PK が `(library, file_path, commit_sha)` であり、commit 進行で行が単調増加する。`polydocs sync` 完了時に **最新 commit_sha 以外の古い行を DELETE** してストレージ肥大を防ぐ (基本設計書 §8.2)。

```rust
// polydocs-infrastructure/src/dal/doc_store.rs

impl SqliteDocStore {
    /// blame_cache GC: sync 完了 transaction 内で呼び出す (論点 9)
    pub async fn gc_blame_cache(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
        latest_sha: &CommitSha,
    ) -> Result<u64, DocStoreError> {
        let conn = self.connection.lock().await;
        let deleted = conn.execute(
            "DELETE FROM blame_cache
             WHERE library = ?1 AND file_path = ?2 AND commit_sha != ?3",
            rusqlite::params![library.as_str(), path.as_str(), latest_sha.as_str()],
        ).map_err(|e| DocStoreError::Sqlite(e.to_string()))?;
        Ok(deleted as u64)
    }
}
```

GC はSync 完了 transaction (SyncLibraryUseCase §6.3) の内部で実行し、in-memory LRU も sync 完了時に invalidate する。

### 7.2 in-memory LRU キャッシュ (1000 file)

git blame 結果を in-memory LRU でキャッシュし、DB アクセスを削減する (基本設計書 §8.2)。

```rust
// polydocs-infrastructure/src/git/blame_cache.rs

use lru::LruCache;
use std::num::NonZeroUsize;
use polydocs_domain::domain::entity::BlameEntry;

pub struct InMemoryBlameCache {
    cache: tokio::sync::Mutex<LruCache<BlameKey, BlameEntry>>,
}

#[derive(Hash, PartialEq, Eq)]
struct BlameKey {
    library: String,
    file_path: String,
    commit_sha: String,
}

impl InMemoryBlameCache {
    pub fn new() -> Self {
        Self {
            cache: tokio::sync::Mutex::new(
                LruCache::new(NonZeroUsize::new(1000).unwrap())
            ),
        }
    }

    pub async fn get(&self, key: &BlameKey) -> Option<BlameEntry> {
        self.cache.lock().await.get(key).cloned()
    }

    pub async fn put(&self, key: BlameKey, entry: BlameEntry) {
        self.cache.lock().await.put(key, entry);
    }

    /// sync 完了時に library の全キャッシュを invalidate
    pub async fn invalidate_library(&self, library: &str) {
        let mut cache = self.cache.lock().await;
        cache.retain(|k, _| k.library != library);
    }
}
```

### 7.3 Embedder model file 配置 (論点 10)

モデルファイルは XDG Base Directory に配置し、起動時 1 回のみロードする (基本設計書 §10.1)。

```rust
// polydocs-infrastructure/src/embed/model_path.rs

pub fn model_directory() -> std::path::PathBuf {
    // XDG_DATA_HOME または ~/.local/share にフォールバック (dirs crate)
    dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("~/.local/share"))
        .join("polydocs")
        .join("models")
}

pub fn model_file_path(model_name: &str) -> std::path::PathBuf {
    model_directory().join(model_name)
}

// 例: ~/.local/share/polydocs/models/all-MiniLM-L6-v2.onnx (or .safetensors)
```

#### model download / cache 戦略

| 項目 | 内容 |
|---|---|
| DL 先 | HuggingFace model API (`HuggingFaceModelDownloader` via ACL) |
| 保存先 | `$XDG_DATA_HOME/polydocs/models/all-MiniLM-L6-v2/` |
| SHA256 検証 | DL 完了後に manifest と照合 |
| resume support | `Range` HTTP header で部分 DL 再開 (timeout 300s、retry 3 回) |
| 起動時ロード | `CandleEmbedder::new()` で 1 回のみ model をメモリにロード |
| `--no-embed` | model DL / load をスキップ、FTS5 only モードで動作 |

```rust
// polydocs-infrastructure/src/embed/downloader.rs

pub struct HuggingFaceModelDownloader {
    pub base_url: String, // "https://huggingface.co"
    pub timeout_secs: u64, // 300
    pub max_retries: u32,  // 3
}

impl HuggingFaceModelDownloader {
    pub async fn ensure_model(
        &self,
        model_id: &str,
        dest_dir: &std::path::Path,
    ) -> Result<std::path::PathBuf, polydocs_domain::domain::port::EmbedderError> {
        let dest_file = dest_dir.join(format!("{}.safetensors", model_id.replace('/', "_")));
        if dest_file.exists() {
            return Ok(dest_file); // キャッシュヒット
        }
        // resume-capable download with retry (acl.md §6 で詳述)
        self.download_with_retry(model_id, &dest_file).await?;
        self.verify_sha256(&dest_file, model_id).await?;
        Ok(dest_file)
    }
}
```

---

## 8. 各 Infrastructure 実装の詳細

### 8.1 SqliteDocStore (DD-111)

```rust
// polydocs-infrastructure/src/dal/doc_store.rs

use async_trait::async_trait;
use polydocs_domain::domain::port::{DocStore, DocStoreError};

pub struct SqliteDocStore {
    connection: Arc<tokio::sync::Mutex<rusqlite::Connection>>,
}

#[async_trait]
impl DocStore for SqliteDocStore {
    async fn fts5_search(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(i64, f64)>, DocStoreError> {
        let conn = self.connection.lock().await;
        let sql = match library {
            Some(_) => "SELECT rowid, rank FROM documents_fts
                        WHERE documents_fts MATCH ?1
                          AND rowid IN (SELECT id FROM documents WHERE library = ?2)
                        ORDER BY rank LIMIT ?3",
            None =>    "SELECT rowid, rank FROM documents_fts
                        WHERE documents_fts MATCH ?1
                        ORDER BY rank LIMIT ?2",
        };
        // FTS5 syntax error → DocStoreError::Fts5SyntaxError で上位に伝達
        // SearchUseCase が自動 tokenize して retry (use-case.md §9.2)
        let mut stmt = conn.prepare(sql).map_err(|e| DocStoreError::Sqlite(e.to_string()))?;
        // ... execute and collect results
        todo!()
    }
}
```

### 8.2 SqliteVecStore (DD-112)

```rust
// polydocs-infrastructure/src/dal/vec_store.rs

use polydocs_domain::domain::port::{VectorStore, VectorStoreError};
use polydocs_domain::domain::value_object::{Embedding, LibraryIdentifier};

pub struct SqliteVecStore {
    connection: Arc<tokio::sync::Mutex<rusqlite::Connection>>,
}

#[async_trait]
impl VectorStore for SqliteVecStore {
    async fn search(
        &self,
        query: &Embedding,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(i64, f64)>, VectorStoreError> {
        let conn = self.connection.lock().await;
        // sqlite-vec ANN 検索 (=0.1.9、 ADR-003 v2.0.0)
        let sql = "SELECT doc_id, distance FROM documents_vec
                   WHERE embedding MATCH ?1 AND k = ?2";
        // library フィルタは doc_id IN (SELECT id FROM documents WHERE library = ?) で
        // vec0 KNN plan に prefilter として渡す。
        // HIGH-4 対応: bytemuck (Apache-2.0/MIT) を Cargo.toml に明示的に追加する。
        // f32 slice → &[u8] BLOB として sqlite-vec の vec0() 仮想表に MATCH でバインドする。
        // `bytemuck::cast_slice(query.as_slice())` は f32 の生バイト列 (little-endian) を返す。
        let embedding_bytes: &[u8] = bytemuck::cast_slice(query.as_slice());
        // ... execute with sqlite-vec binding
        todo!()
    }
}
```

### 8.3 Git2Cloner / Git2GitClient (DD-116, DD-117)

```rust
// polydocs-infrastructure/src/git/cloner.rs

use git2::{Repository, FetchOptions, RemoteCallbacks};
use polydocs_domain::domain::port::{Cloner, ClonerError};

pub struct Git2Cloner {
    blame_cache: Arc<InMemoryBlameCache>,
}

#[async_trait]
impl Cloner for Git2Cloner {
    async fn clone_sparse(
        &self,
        repo_url: &BaseUrl,
        branch: &str,
        docs_path: &DocsPath,
        dest: &std::path::Path,
    ) -> Result<CommitSha, ClonerError> {
        // HIGH-9 対応: move closure に &ref は持ち込めないため owned 化する
        let repo_url_str = repo_url.as_str().to_string();
        let dest_buf = dest.to_path_buf();
        let _docs_path_str = docs_path.as_str().to_string();
        let _branch = branch.to_string();

        // git2 は sync API のため spawn_blocking で tokio thread から分離
        // timeout 60s + retry 3 回 (exponential backoff base 1s) は acl.md §6 で管理
        tokio::task::spawn_blocking(move || {
            let repo = Repository::clone(&repo_url_str, &dest_buf)
                .map_err(|e| {
                    if e.code() == git2::ErrorCode::Auth {
                        ClonerError::AuthenticationFailed
                    } else if e.code() == git2::ErrorCode::NotFound {
                        ClonerError::NotFound { url: repo_url_str.clone() }
                    } else {
                        ClonerError::Git(e.message().to_string())
                    }
                })?;
            // HEAD SHA 取得
            let head = repo.head().map_err(|e| ClonerError::Git(e.message().to_string()))?;
            let sha = head.peel_to_commit()
                .map_err(|e| ClonerError::Git(e.message().to_string()))?
                .id().to_string();
            CommitSha::new(&sha[..40]).map_err(|e| ClonerError::Git(e.to_string()))
        }).await.map_err(|e| ClonerError::Git(e.to_string()))?
    }
}
```

### 8.4 CandleEmbedder (DD-118)

```rust
// polydocs-infrastructure/src/embed/embedder.rs

use candle_core::{Device, Tensor};
use polydocs_domain::domain::port::{Embedder, EmbedderError};
use polydocs_domain::domain::value_object::Embedding;

pub struct CandleEmbedder {
    model: Arc<dyn candle_nn::Module>,      // all-MiniLM-L6-v2
    tokenizer: Arc<tokenizers::Tokenizer>,
    device: Device,
}

impl CandleEmbedder {
    pub fn new(model_path: &std::path::Path) -> Result<Self, EmbedderError> {
        // 起動時 1 回のみ model をロード (論点 10)
        let device = Device::Cpu; // GPU は v2 以降で検討
        // ... candle-core 0.10.2 でモデル読み込み
        todo!()
    }
}

#[async_trait]
impl Embedder for CandleEmbedder {
    async fn embed(&self, text: &str) -> Result<Embedding, EmbedderError> {
        let model = self.model.clone();
        let tokenizer = self.tokenizer.clone();
        let text = text.to_string();

        // CPU-bound: rayon スレッドプールで実行 (基本設計書 §5.1)
        tokio::task::spawn_blocking(move || {
            let tokens = tokenizer.encode(text, true)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?;
            let input_ids = Tensor::new(tokens.get_ids(), &Device::Cpu)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?
                .unsqueeze(0)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?;

            let output = model.forward(&input_ids)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?;
            // mean pooling → 384 dim
            let pooled = output.mean(1)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?;
            let vec: Vec<f32> = pooled.squeeze(0)
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?
                .to_vec1()
                .map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?;

            Embedding::new(vec).map_err(|e| EmbedderError::InferenceFailed(e.to_string()))
        }).await.map_err(|e| EmbedderError::InferenceFailed(e.to_string()))?
    }
}
```

### 8.5 Parser 実装一覧 (DD-120〜DD-124)

| ID | 実装 | ライブラリ/手段 | 対象拡張子 |
|---|---|---|---|
| DD-120 | `MdParser` | pulldown-cmark 0.13.4 (Rust native) | `.md` |
| DD-121 | `MdxParser` | mdxjs 1.0.4 (Rust native) | `.mdx` |
| DD-122 | `RstParser` | rst_parser 0.4.2 (Rust 主体)、複雑 directive は DocutilsAdapter (subprocess) へフォールバック | `.rst` |
| DD-123 | `AdocParser` | AsciidoctorAdapter (asciidoctor Ruby subprocess) — acl.md で詳述 | `.adoc` |
| DD-124 | `LhsParser` | 自作 (Bird-track `> ` + LaTeX `\begin{code}`) | `.lhs` |

```rust
// polydocs-infrastructure/src/parsers/md_parser.rs
// NEW-HIGH-2 / HIGH-3 対応: MdParser を async fn 化。
// pulldown-cmark は同期 API だが、Parser trait が async に統一されたため
// async fn で wrap する (内部は同期処理、tokio の async executor 上で Future を返す)。
// MdxParser / LhsParser も同パターンで async fn parse に統一する。
// RstParser / AdocParser はもともと subprocess (async I/O) のため当然 async。

use pulldown_cmark::{Parser as CmarkParser, Options, Event};
use polydocs_domain::domain::port::{Parser, ParsedDocument, CodeBlock, ParserError};
use polydocs_domain::domain::value_object::DocsPath;
use async_trait::async_trait;

pub struct MdParser;

#[async_trait]
impl Parser for MdParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        let opts = Options::all();
        let parser = CmarkParser::new_ext(content, opts);
        let mut plain_text = String::new();
        let mut title = None;
        let mut headings = Vec::new();
        let mut code_blocks = Vec::new();
        let mut in_code_block = false;
        let mut current_lang = None;
        let mut code_buf = String::new();
        let mut line_counter: u32 = 1;

        for event in parser {
            match event {
                Event::Text(text) => {
                    plain_text.push_str(&text);
                    line_counter += text.lines().count().saturating_sub(1) as u32;
                }
                Event::Start(pulldown_cmark::Tag::Heading { level, .. }) if level == pulldown_cmark::HeadingLevel::H1 => {
                    // title は最初の H1
                }
                Event::Start(pulldown_cmark::Tag::CodeBlock(kind)) => {
                    in_code_block = true;
                    current_lang = match kind {
                        pulldown_cmark::CodeBlockKind::Fenced(lang) => Some(lang.to_string()),
                        _ => None,
                    };
                    code_buf.clear();
                }
                Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
                    in_code_block = false;
                    code_blocks.push(CodeBlock {
                        language: current_lang.take(),
                        content: code_buf.clone(),
                        line_start: line_counter,
                        line_end: line_counter + code_buf.lines().count() as u32,
                    });
                }
                _ => {}
            }
        }

        Ok(ParsedDocument { title, headings, plain_text, code_blocks })
    }

    fn supported_extension(&self) -> &str { "md" }
}

// MdxParser / LhsParser も同パターン: #[async_trait] + async fn parse (内部同期処理)
// 例: MdxParser は mdxjs 1.0.4 の同期 API を async fn で wrap する。
//     LhsParser は Bird-track / LaTeX parse を async fn で wrap する。

// polydocs-infrastructure/src/parsers/registry.rs

pub struct DefaultParserRegistry {
    parsers: std::collections::HashMap<String, Box<dyn Parser>>,
}

impl DefaultParserRegistry {
    pub fn new() -> Self {
        let mut map: std::collections::HashMap<String, Box<dyn Parser>> = Default::default();
        map.insert("md".into(), Box::new(MdParser));
        map.insert("mdx".into(), Box::new(MdxParser));
        map.insert("rst".into(), Box::new(RstParser::new()));
        map.insert("adoc".into(), Box::new(AdocParser::new()));
        map.insert("lhs".into(), Box::new(LhsParser));
        Self { parsers: map }
    }
}

impl ParserRegistry for DefaultParserRegistry {
    fn get_parser(&self, extension: &str) -> Option<&dyn Parser> {
        self.parsers.get(extension).map(|p| p.as_ref())
    }
    fn supported_extensions(&self) -> Vec<&str> {
        self.parsers.keys().map(|k| k.as_str()).collect()
    }
}
```

### 8.6 YamlPresetRegistry (DD-126)

```rust
// polydocs-use-case/src/preset_registry.rs
// Application 層の Infrastructure 実装

use polydocs_domain::domain::port::{PresetRegistry, PresetError};
use polydocs_domain::domain::entity::Preset;

pub struct YamlPresetRegistry {
    presets: std::collections::HashMap<String, Preset>,
    trusted_origins: std::collections::HashSet<String>,
}

impl YamlPresetRegistry {
    pub fn load(preset_dir: &std::path::Path) -> Result<Self, PresetError> {
        let mut presets = std::collections::HashMap::new();
        for entry in std::fs::read_dir(preset_dir).map_err(|e| PresetError::YamlParse(e.to_string()))? {
            let entry = entry.map_err(|e| PresetError::YamlParse(e.to_string()))?;
            if entry.path().extension().map(|e| e == "yaml").unwrap_or(false) {
                let content = std::fs::read_to_string(entry.path())
                    .map_err(|e| PresetError::YamlParse(e.to_string()))?;
                let preset: Preset = serde_yaml::from_str(&content)
                    .map_err(|e| PresetError::YamlParse(e.to_string()))?;
                presets.insert(preset.name.as_str().to_string(), preset);
            }
        }
        // preset 登録済み origin はデフォルト allowlist (REQ-011)
        let trusted_origins: std::collections::HashSet<String> = presets.values()
            .filter_map(|p| url::Url::parse(p.repo.as_str()).ok())
            .filter_map(|u| u.host_str().map(|h| format!("{}/{}", h, u.path().trim_start_matches('/'))))
            .collect();
        Ok(Self { presets, trusted_origins })
    }
}

impl PresetRegistry for YamlPresetRegistry {
    fn get(&self, name: &str) -> Option<&Preset> { self.presets.get(name) }
    fn all(&self) -> Vec<&Preset> { self.presets.values().collect() }
    fn is_trusted_origin(&self, url: &str) -> bool {
        // preset registry に登録済みの origin は allowlist (REQ-011)
        self.trusted_origins.iter().any(|o| url.contains(o.as_str()))
    }
}
```

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review 反映: CRITICAL-3/HIGH-5 (SqliteUnitOfWork を GAT 対応版に書き直し、SqliteRepositories<'a> 導入)、HIGH-9 (Git2Cloner::clone_sparse で spawn_blocking move closure 内の参照を owned 化)、HIGH-10 (blame_entry_from_row の unwrap を map_err に統一)、HIGH-4 (bytemuck dependency 言及追加、sqlite-vec f32 → BLOB 変換説明) |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映: [NEW-HIGH-2 / 残 HIGH-3] §8.5 MdParser::parse を #[async_trait] + async fn に変更 (Parser trait async 化と整合)。MdxParser / LhsParser も同パターン (async fn wrap) と注記追加。[NEW-MEDIUM-2] §2.2 に DD ID 空間分離の注記を追加 (Infrastructure DD-111〜126 は use-case.md の DD-101〜111 と独立)。status: review (iter 3 reviewer 待ち)。 |
| 1.3.0 | 2026-05-25 | lihs | crate 命名を Layer 名と統一: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 旧 crate (`polydocs-core` / `polydocs-preset` / `polydocs-cli` / `polydocs-mcp` / `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git`) を Layer crate + 内部 mod に集約。 ADR-001 v2.0.0 と整合 |

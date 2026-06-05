---
title: データベース設計書 — polydocs
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# データベース設計書 — polydocs

## 1. はじめに

### 1.1 目的

本文書は、polydocs の永続化層である SQLite データベースの物理設計を定義する。基本設計書 v1.2.0 §8 の概念 ER 図を DDL レベルに展開し、6 テーブル (libraries / documents / documents_fts / documents_vec / blame_cache / metrics_events) のスキーマ、INDEX 設計、制約・トリガー、トランザクション方針、マイグレーション戦略、バックアップ手順、性能設計を記述する。

実装者はこの文書と詳細設計書 infrastructure.md を合わせて参照し、`polydocs-infrastructure` (dal/ mod) の DDL・クエリを実装すること。

### 1.2 設計判断台帳 v3 との対応

本文書は設計判断台帳 v3 (15 論点) のうち論点 1〜3 を主に展開する。

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 1 | DB Migration: rusqlite_migration | §9 マイグレーション戦略 |
| 2 | INDEX 戦略: B-tree + covering INDEX | §5 INDEX 設計 |
| 3 | PRAGMA: WAL + NORMAL + busy_timeout=5000 + foreign_keys=ON | §8 接続設定 |

論点 4〜15 は 07 テスト / 04 API / 08 インフラ / 09 セキュリティ設計書で展開する。

### 1.3 関連文書

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) — REQ-001〜013、REQ-NF-001〜052
- [基本設計書 v1.4.0](../02-system-design/system-design.md) — §8 概念 ER 図、§8.1 INDEX 設計
- [詳細設計書 — domain](../03-detailed-design/domain.md) — Entity 定義、値オブジェクト
- [詳細設計書 — infrastructure](../03-detailed-design/infrastructure.md) — SqliteDocStore / SqliteVecStore / SqliteUnitOfWork
- [ADR-001](../11-adr/001-dip-adoption-boundary.md) — DIP 方針
- [ADR-002](../11-adr/002-domain-inner-impl-exception.md) — domain 内部 impl 例外
- [ADR-003](../11-adr/003-sqlite-vec-pin-strategy.md) — sqlite-vec pin 戦略

---

## 2. データベース環境概要

### 2.1 DBMS

| 項目 | 内容 |
|---|---|
| DBMS | SQLite 3.40 以上 |
| 文字コード | UTF-8 (SQLite デフォルト) |
| 照合順序 | BINARY (デフォルト)。テキスト比較は case-sensitive |
| 拡張: FTS5 | SQLite 組み込み全文検索エンジン (BM25 ranking) |
| 拡張: sqlite-vec | ベクトル近似最近傍検索拡張。バージョン **=0.1.9** 厳格 pin (ADR-003 v2.0.0、 stable 採用) |
| ファイルパス | `$XDG_DATA_HOME/polydocs/polydocs.db` (デフォルト: `~/.local/share/polydocs/polydocs.db`) |

### 2.2 命名規則

| 対象 | 規則 | 例 |
|---|---|---|
| テーブル名 | スネークケース・複数形 | `libraries`, `documents` |
| カラム名 | スネークケース | `last_synced_sha`, `chunk_index` |
| PRIMARY KEY | 機能カラム名または `id` (AUTOINCREMENT) | `id`, `(library, file_path, commit_sha)` |
| FOREIGN KEY | 参照先テーブル単数形の主キーカラム名 | `library` (→ libraries.name) |
| INDEX | `idx_<テーブル名>_<カラム群>` | `idx_documents_library` |
| UNIQUE 制約 | `uq_<テーブル名>_<カラム群>` | `uq_documents_chunk` |
| TRIGGER | `<テーブル名>_<ai/au/ad>` | `documents_ai`, `documents_au`, `documents_ad` |

### 2.3 データ保存パスの決定ロジック

```
1. $POLYDOCS_DB_PATH 環境変数が設定されている場合はその値
2. XDG_DATA_HOME が設定されている場合: $XDG_DATA_HOME/polydocs/polydocs.db
3. fallback: ~/.local/share/polydocs/polydocs.db
```

---

## 3. ER 図 (物理)

6 テーブルの物理的な関係を示す。FTS5 virtual table と sqlite-vec virtual table は SQLite の特殊構造であり、通常の FOREIGN KEY 制約を持たない点に注意する。

```mermaid
erDiagram
    libraries {
        TEXT name PK "kebab-case 識別子 (例: nextjs)"
        TEXT display_name "表示名 (LibraryName, V003)"
        TEXT repo "GitHub リポジトリ URL NOT NULL"
        TEXT branch "対象 branch NOT NULL"
        TEXT docs_path "docs サブディレクトリ NOT NULL"
        TEXT base_url "ドキュメント URL ベース NOT NULL"
        TEXT last_synced_sha "前回 index HEAD SHA NULL"
        TEXT last_synced_at "前回 index 日時 ISO 8601 NULL"
        INTEGER staleness_fresh_days "fresh 閾値 DEFAULT 30"
        INTEGER staleness_recent_days "recent 閾値 DEFAULT 180"
        INTEGER staleness_stale_days "stale 閾値 DEFAULT 365"
    }

    documents {
        INTEGER id PK "AUTOINCREMENT"
        TEXT library FK "→ libraries.name NOT NULL"
        TEXT path "ファイルパス (docs_path 相対) NOT NULL"
        INTEGER chunk_index "chunk 連番 0 origin NOT NULL"
        TEXT title "chunk タイトル DEFAULT empty string"
        TEXT content "chunk 本文 NOT NULL"
        TEXT url "ドキュメント URL NOT NULL DEFAULT empty"
        INTEGER line_start "chunk 開始行 NOT NULL DEFAULT 0"
        INTEGER line_end "chunk 終了行 NOT NULL DEFAULT 0"
        TEXT last_updated "git blame 由来 ISO 8601 NOT NULL"
        TEXT function_signatures "JSON array nullable"
    }

    documents_fts {
        TEXT title "FTS5 indexed"
        TEXT content "FTS5 indexed"
        TEXT library "UNINDEXED filter"
        INTEGER doc_id "UNINDEXED rowid ref"
    }

    documents_vec {
        INTEGER doc_id PK "→ documents.id"
        BLOB embedding "384 dim float32 BLOB"
    }

    blame_cache {
        TEXT library PK "→ libraries.name 複合 PK"
        TEXT file_path PK "ファイルパス 複合 PK"
        TEXT commit_sha PK "HEAD SHA 複合 PK"
        TEXT blame_json "JSON {line_num: {sha, author_time}}"
        TEXT cached_at "キャッシュ日時 ISO 8601"
    }

    metrics_events {
        INTEGER id PK "AUTOINCREMENT"
        TEXT event_type "search/index/sync/error/auth/trust"
        TEXT library "対象 library nullable"
        INTEGER latency_ms "処理時間 ms nullable"
        TEXT status "success/error/fallback/degraded"
        TEXT error_kind "エラー種別 nullable"
        TEXT timestamp "記録日時 DEFAULT CURRENT_TIMESTAMP"
    }

    libraries ||--o{ documents : "has chunks"
    documents ||--|| documents_fts : "FTS5 trigger sync"
    documents ||--o| documents_vec : "vector index Writer explicit"
    libraries ||--o{ blame_cache : "caches blame for"
    libraries ||--o{ metrics_events : "records events for"
```

### 3.1 virtual table の扱い

| テーブル | 種別 | 同期方式 |
|---|---|---|
| `documents_fts` | FTS5 virtual table (external content) | documents の INSERT/UPDATE/DELETE トリガー経由で自動同期 |
| `documents_vec` | sqlite-vec virtual table | `SqliteWriter::write_documents` / `SqliteVecStore` が明示的に UPDATE then INSERT |

sqlite-vec は FTS5 と異なり AFTER INSERT トリガー内での INSERT をサポートしないため、Writer stage が `documents`, `documents_fts` (trigger 経由), `documents_vec` を **1 transaction** で明示的に書き込む ([基本設計書 §8](../02-system-design/system-design.md))。

---

## 4. テーブル定義

### DB-001: libraries {#db-001}

polydocs が管理する docs リポジトリのメタデータを格納する集約根テーブル。1 行 = 1 Library (AGG-001)。
この DDL は V003 適用後の current schema を示す。

**DDL:**

```sql
CREATE TABLE IF NOT EXISTS libraries (
    name                   TEXT    NOT NULL,
    display_name           TEXT    NOT NULL DEFAULT '',
    repo                   TEXT    NOT NULL,
    branch                 TEXT    NOT NULL DEFAULT 'main',
    docs_path              TEXT    NOT NULL DEFAULT 'docs',
    base_url               TEXT    NOT NULL DEFAULT '',
    last_synced_sha        TEXT,
    last_synced_at         TEXT,
    staleness_fresh_days   INTEGER NOT NULL DEFAULT 30,
    staleness_recent_days  INTEGER NOT NULL DEFAULT 180,
    staleness_stale_days   INTEGER NOT NULL DEFAULT 365,
    PRIMARY KEY (name)
) STRICT;
```

| カラム名 | データ型 | NULL | デフォルト | 説明 |
|---|---|---|---|---|
| `name` | TEXT | NO | — | kebab-case 識別子 (PK)。`LibraryIdentifier` value object の文字列値 |
| `display_name` | TEXT | NO | `''` | 表示名。`LibraryName` value object の文字列値。V003 で追加、既存行は `name` で backfill |
| `repo` | TEXT | NO | — | GitHub リポジトリ HTTPS URL |
| `branch` | TEXT | NO | `'main'` | 対象 branch 名 |
| `docs_path` | TEXT | NO | `'docs'` | docs サブディレクトリ (sparse checkout path) |
| `base_url` | TEXT | NO | `''` | ドキュメント公開 URL ベース |
| `last_synced_sha` | TEXT | YES | NULL | 前回 sync 時の HEAD commit SHA (7〜40 文字 hex) |
| `last_synced_at` | TEXT | YES | NULL | 前回 sync 完了日時 (ISO 8601) |
| `staleness_fresh_days` | INTEGER | NO | 30 | fresh 判定閾値 (日数) |
| `staleness_recent_days` | INTEGER | NO | 180 | recent 判定閾値 (日数) |
| `staleness_stale_days` | INTEGER | NO | 365 | stale 判定閾値 (日数) |

**制約:**

| 制約 ID | 制約名 | 種別 | カラム | 説明 |
|---|---|---|---|---|
| DB-001-C01 | `PRIMARY KEY (name)` | PRIMARY KEY | `name` | library 識別子一意 |
| DB-001-C02 | STRICT mode | — | — | 全カラムで型厳格チェック |
| DB-001-C03 | `libraries_display_name_not_empty_*` | TRIGGER | `display_name` | `LibraryName` と同じく trim 後の空文字を拒否 |

---

### DB-002: documents {#db-002}

index された chunk を格納するテーブル。1 行 = 1 Chunk (Document entity の 1 chunk_index)。

**DDL:**

```sql
CREATE TABLE IF NOT EXISTS documents (
    id                  INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    library             TEXT    NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    path                TEXT    NOT NULL,
    chunk_index         INTEGER NOT NULL,
    title               TEXT    NOT NULL DEFAULT '',
    content             TEXT    NOT NULL,
    url                 TEXT    NOT NULL DEFAULT '',
    line_start          INTEGER NOT NULL DEFAULT 0,
    line_end            INTEGER NOT NULL DEFAULT 0,
    last_updated        TEXT    NOT NULL,
    function_signatures TEXT,
    CONSTRAINT uq_documents_chunk UNIQUE (library, path, chunk_index)
) STRICT;
```

| カラム名 | データ型 | NULL | デフォルト | 説明 |
|---|---|---|---|---|
| `id` | INTEGER | NO | AUTOINCREMENT | 主キー。`DocumentIdentifier` value object の i64 値 |
| `library` | TEXT | NO | — | FK → libraries.name。ON DELETE CASCADE |
| `path` | TEXT | NO | — | ファイルパス (docs_path 相対)。`DocsPath` value object |
| `chunk_index` | INTEGER | NO | — | chunk 連番 (0 origin) |
| `title` | TEXT | NO | `''` | chunk タイトル (H1〜H3)。空文字列許容 |
| `content` | TEXT | NO | — | chunk 本文テキスト |
| `url` | TEXT | NO | `''` | ドキュメント公開 URL |
| `line_start` | INTEGER | NO | `0` | chunk 開始行番号 (blame 範囲計算用) |
| `line_end` | INTEGER | NO | `0` | chunk 終了行番号 |
| `last_updated` | TEXT | NO | — | chunk 行範囲の git blame 由来最終編集日時 (ISO 8601) |
| `function_signatures` | TEXT | YES | NULL | tree-sitter 抽出関数シグネチャ JSON array。未抽出時 NULL |

**制約:**

| 制約 ID | 制約名 | 種別 | カラム | 説明 |
|---|---|---|---|---|
| DB-002-C01 | `PRIMARY KEY (id)` | PRIMARY KEY | `id` | AUTOINCREMENT 主キー |
| DB-002-C02 | `uq_documents_chunk` | UNIQUE | `(library, path, chunk_index)` | 重複 chunk 防止。INSERT OR REPLACE の upsert キー |
| DB-002-C03 | FK → libraries | FOREIGN KEY | `library` | ON DELETE CASCADE |

---

### DB-003: documents_fts {#db-003}

FTS5 virtual table。title と content を全文検索インデックス化する。documents テーブルとの同期は trigger で行う (external content table 構成)。

**DDL:**

```sql
CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts
USING fts5(
    title,
    content,
    library UNINDEXED,
    doc_id  UNINDEXED,
    content='documents',
    content_rowid='id'
);
```

| カラム名 | FTS5 種別 | 説明 |
|---|---|---|
| `title` | indexed | BM25 全文検索対象 |
| `content` | indexed | BM25 全文検索対象 |
| `library` | UNINDEXED | library フィルタリング用 (WHERE library = ?) |
| `doc_id` | UNINDEXED | documents.id への参照 (rowid と同値) |

> FTS5 の `content='documents'` 設定により、FTS5 は content を documents テーブルから参照する external content table として動作する。データの重複を防ぐが、削除 trigger が必須 (§6 参照)。

---

### DB-004: documents_vec {#db-004}

sqlite-vec virtual table。384 次元 float32 embedding ベクトルを格納し、ANN (近似最近傍) 検索を提供する。

**DDL:**

```sql
CREATE VIRTUAL TABLE IF NOT EXISTS documents_vec
USING vec0(
    doc_id INTEGER PRIMARY KEY,
    embedding FLOAT[384]
);
```

| カラム名 | 型 | 説明 |
|---|---|---|
| `doc_id` | INTEGER PK | documents.id への参照 (sqlite-vec は外部 FK を持てないため論理的な参照) |
| `embedding` | FLOAT[384] | all-MiniLM-L6-v2 が生成する 384 次元 float32 ベクトル |

> sqlite-vec =0.1.9 の ANN 検索構文: `SELECT doc_id, distance FROM documents_vec WHERE embedding MATCH ? AND k = ?`
> embedding は `bytemuck::cast_slice(f32_slice)` で生バイト列 (little-endian) に変換して BLOB としてバインドする (詳細設計書 infrastructure.md §8.2)。

---

### DB-005: blame_cache {#db-005}

git blame 結果をキャッシュするテーブル。PK は `(library, file_path, commit_sha)` の複合キー。

**DDL:**

```sql
CREATE TABLE IF NOT EXISTS blame_cache (
    library     TEXT NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    file_path   TEXT NOT NULL,
    commit_sha  TEXT NOT NULL,
    blame_json  TEXT NOT NULL,
    cached_at   TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (library, file_path, commit_sha)
) STRICT;
```

| カラム名 | データ型 | NULL | デフォルト | 説明 |
|---|---|---|---|---|
| `library` | TEXT | NO | — | FK → libraries.name。複合 PK の第 1 要素 |
| `file_path` | TEXT | NO | — | ファイルパス (docs_path 相対)。複合 PK の第 2 要素 |
| `commit_sha` | TEXT | NO | — | blame 取得時点の HEAD SHA。複合 PK の第 3 要素 |
| `blame_json` | TEXT | NO | — | JSON: `{"line_num": {"sha": "...", "author_time": "ISO8601"}, ...}` |
| `cached_at` | TEXT | NO | `datetime('now')` | キャッシュ作成日時 (ISO 8601) |

**制約:**

| 制約 ID | 制約名 | 種別 | カラム | 説明 |
|---|---|---|---|---|
| DB-005-C01 | `PRIMARY KEY (library, file_path, commit_sha)` | PRIMARY KEY | `(library, file_path, commit_sha)` | O(1) キャッシュ lookup のための複合 PK |
| DB-005-C02 | FK → libraries | FOREIGN KEY | `library` | ON DELETE CASCADE |

**blame_cache GC 方針**: PK の commit_sha が進むにつれて行が単調増加する。`polydocs sync` 完了時に最新 commit_sha 以外の古い行を削除してストレージ肥大を防ぐ (基本設計書 §8.2):

```sql
DELETE FROM blame_cache
WHERE library = ?1 AND file_path = ?2 AND commit_sha != ?3;
```

GC は sync 完了 transaction 内で実行し、in-memory LRU も sync 完了時に invalidate する。

---

### DB-006: metrics_events {#db-006}

search latency、indexing 成否、sync 結果、セキュリティイベント (auth/trust 操作) を記録する可観測性テーブル。

**DDL:**

```sql
CREATE TABLE IF NOT EXISTS metrics_events (
    id          INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    event_type  TEXT    NOT NULL,
    library     TEXT,
    latency_ms  INTEGER,
    status      TEXT    NOT NULL DEFAULT 'success',
    error_kind  TEXT,
    detail      TEXT,
    timestamp   TEXT    NOT NULL DEFAULT (datetime('now'))
) STRICT;
```

| カラム名 | データ型 | NULL | デフォルト | 説明 |
|---|---|---|---|---|
| `id` | INTEGER | NO | AUTOINCREMENT | 主キー |
| `event_type` | TEXT | NO | — | `search` / `index` / `sync` / `error` / `auth` / `trust`。V001 は CHECK なし、V002 で CHECK 制約を付与 |
| `library` | TEXT | YES | NULL | 対象 library (null = 全 library 操作または library 無関係イベント)。REFERENCES なし (§6.1 参照、library 削除後も監査ログ保持) |
| `latency_ms` | INTEGER | YES | NULL | 処理時間 ms (search / index 系で記録) |
| `status` | TEXT | NO | `'success'` | `success` / `error` / `fallback` / `degraded` |
| `error_kind` | TEXT | YES | NULL | エラー種別 (status='error' / 'fallback' 時のみ) |
| `detail` | TEXT | YES | NULL | 追加情報 JSON (origin URL 等の監査ログ用途。例: `{"origin":"https://github.com/..."}`) |
| `timestamp` | TEXT | NO | `datetime('now')` | 記録日時 (ISO 8601 UTC) |

**event_type 詳細:**

| event_type | 記録タイミング | latency_ms | status 値域 |
|---|---|---|---|
| `search` | SearchUseCase 完了時 | あり | success / error / fallback / degraded |
| `index` | AddLibraryUseCase / SyncLibraryUseCase 完了時 | あり | success / error / fallback |
| `sync` | SyncLibraryUseCase の per-file 処理時 | — | success / error |
| `error` | unhandled エラー | — | error |
| `auth` | polydocs auth login/logout 実行時 (SEC) | — | success / error |
| `trust` | polydocs trust add/remove 実行時 (SEC) | — | success |

---

## 5. INDEX 設計 (論点 2)

### 5.1 INDEX 方針

**論点 2 の採用案**: B-tree default + covering INDEX。FTS5 と sqlite-vec は virtual table 内蔵の転置/ANN インデックスを使用するため追加 INDEX 不要。通常テーブルの hot query に対して B-tree INDEX を定義する。

covering INDEX は SELECT するカラムを INDEX に含め、テーブル本体 (row lookup) を不要にする戦略。polydocs の hot query パターン 3 つを対象とする。

### 5.2 hot query パターン別 INDEX 一覧

| ID | テーブル | INDEX 名 | カラム | 種別 | hot query | 説明 |
|---|---|---|---|---|---|---|
| DB-IDX-001 | `documents` | `idx_documents_library` | `(library)` | B-tree | `WHERE library = ?` | library 絞り込み全件取得 (FTS5 fallback、list、sync) |
| DB-IDX-002 | `documents` | `idx_documents_library_staleness` | `(library, last_updated)` | B-tree covering | `WHERE library = ? ORDER BY last_updated` | staleness 計算での oldest_age_days 取得 |
| DB-IDX-003 | `libraries` | `idx_libraries_last_synced_sha` | `(name, last_synced_sha)` | B-tree covering | `WHERE last_synced_sha != ?` または IS NULL | sync 要否判定の high-frequency query |
| DB-IDX-004 | `blame_cache` | PK | `(library, file_path, commit_sha)` | B-tree (PK) | O(1) lookup | 複合 PK 自体が INDEX |
| DB-IDX-005 | `metrics_events` | `idx_metrics_events_timestamp` | `(timestamp)` | B-tree | `WHERE timestamp > datetime('now', '-24 hours')` | 直近 24h 集計 (GetMetricsUseCase) |
| DB-IDX-006 | `metrics_events` | `idx_metrics_events_event_type` | `(event_type, timestamp)` | B-tree covering | `WHERE event_type = ? AND timestamp > ?` | イベント種別フィルタ集計 |

### 5.3 INDEX DDL

```sql
-- DB-IDX-001: library 絞り込み検索
CREATE INDEX IF NOT EXISTS idx_documents_library
ON documents (library);

-- DB-IDX-002: staleness 計算 covering index
CREATE INDEX IF NOT EXISTS idx_documents_library_staleness
ON documents (library, last_updated);

-- DB-IDX-003: sync 要否判定 covering index
CREATE INDEX IF NOT EXISTS idx_libraries_last_synced_sha
ON libraries (name, last_synced_sha);

-- DB-IDX-005: metrics 時系列集計
CREATE INDEX IF NOT EXISTS idx_metrics_events_timestamp
ON metrics_events (timestamp);

-- DB-IDX-006: metrics event_type + timestamp covering index
CREATE INDEX IF NOT EXISTS idx_metrics_events_event_type
ON metrics_events (event_type, timestamp);
```

> **documents の UNIQUE 制約 (uq_documents_chunk)**: `(library, path, chunk_index)` の UNIQUE 制約は自動的に B-tree INDEX として機能するため、重複して `idx_documents_library_path_chunk` を作成しない。

### 5.4 INDEX 不要な判断理由

| テーブル・カラム | INDEX 不要の理由 |
|---|---|
| `documents_fts` | FTS5 virtual table が内蔵の転置インデックスを管理 |
| `documents_vec` | sqlite-vec が内蔵の ANN インデックスを管理 |
| `blame_cache.blame_json` | JSON 値のフィルタリングは行わない (PK lookup のみ) |
| `metrics_events.library` | library フィルタは稀用途。フルスキャンで十分 (行数上限あり) |

---

## 6. 制約・トリガー (論点 2)

### 6.1 外部キー制約一覧

| 制約 ID | テーブル | カラム | 参照先 | ON DELETE | ON UPDATE |
|---|---|---|---|---|---|
| DB-FK-001 | `documents` | `library` | `libraries(name)` | CASCADE | CASCADE |
| DB-FK-002 | `blame_cache` | `library` | `libraries(name)` | CASCADE | CASCADE |

> `metrics_events.library` は REFERENCES を設定しない。library 削除後も metrics 履歴は保持する設計 (参照整合性より監査ログ完全性を優先)。

### 6.2 UNIQUE 制約一覧

| 制約 ID | テーブル | 制約名 | カラム | 説明 |
|---|---|---|---|---|
| DB-UQ-001 | `documents` | `uq_documents_chunk` | `(library, path, chunk_index)` | 重複 chunk 防止。`INSERT OR REPLACE` の upsert キー |

### 6.3 FTS5 同期トリガー

documents テーブルへの INSERT / UPDATE / DELETE を検知し documents_fts を自動同期する。external content table 構成では delete sentinel の INSERT が必要。

```sql
-- INSERT トリガー (DB-TRG-001)
CREATE TRIGGER IF NOT EXISTS documents_ai
AFTER INSERT ON documents
BEGIN
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;

-- DELETE トリガー (DB-TRG-002)
CREATE TRIGGER IF NOT EXISTS documents_ad
AFTER DELETE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
END;

-- UPDATE トリガー (DB-TRG-003)
CREATE TRIGGER IF NOT EXISTS documents_au
AFTER UPDATE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;
```

### 6.4 documents_vec の同期方針 (トリガー不可)

sqlite-vec は AFTER INSERT トリガー内での INSERT をサポートしない制約がある。そのため `SqliteWriter::write_documents` が `documents` / `documents_fts` (trigger 経由) / `documents_vec` を **1 transaction** で明示的に書き込む:

```
[documents INSERT OR REPLACE]
  └─ AFTER INSERT trigger → [documents_fts INSERT]
[documents_vec UPDATE then INSERT]  ← Writer が明示呼出
```

これにより 3 テーブルの整合性を 1 transaction で保証する。Writer stage 以外からの `documents_vec` への直接書き込みは禁止する。

---

## 7. トランザクション設計

### 7.1 トランザクション境界と UnitOfWork

トランザクション境界は Use Case 単位で設定する。`SqliteUnitOfWork` (DD-114) が `DEFERRED` transaction を管理し、closure 内の全 DB 操作を 1 transaction に包む (詳細設計書 infrastructure.md §5)。同一 connection の通常 store は transaction gate で待機させ、UoW 内 repos だけが gate を bypass して既存 transaction に参加する。

**Command Use Case ごとのトランザクション範囲:**

| Use Case | トランザクション範囲 | ロールバック条件 |
|---|---|---|
| AddLibraryUseCase (DD-102) | libraries INSERT + documents bulk INSERT + documents_vec INSERT + blame_cache INSERT | clone 失敗 / write 失敗 / validation 失敗 |
| AddLibraryManualUseCase (DD-103) | 同上 + trust チェック | trust 検証失敗 |
| SyncLibraryUseCase (DD-105) | documents UPDATE/INSERT + documents_vec UPDATE/INSERT + libraries.last_synced_sha UPDATE + blame_cache GC DELETE | fetch 失敗 / write 失敗 |

### 7.2 トランザクション分離レベル

| 分離レベル | 適用ケース | 理由 |
|---|---|---|
| DEFERRED (デフォルト) | 全 Command UC | WAL mode では DEFERRED + 複数 reader が concurrent に動作。polydocs single process 用途で十分 |
| IMMEDIATE | 不使用 | WAL mode で DEFERRED で代替可能 |
| EXCLUSIVE | 不使用 | single process のため不要 |

### 7.3 BEGIN/COMMIT/ROLLBACK シーケンス

```mermaid
sequenceDiagram
    participant UC as Use Case
    participant UoW as SqliteUnitOfWork
    participant Gate as transaction_gate
    participant Conn as rusqlite::Connection (Mutex)
    participant DB as SQLite (WAL)

    UC->>UoW: execute(closure)
    UoW->>Gate: lock()
    Gate-->>UoW: MutexGuard
    UoW->>Conn: lock()
    UoW->>DB: BEGIN DEFERRED;
    DB-->>UoW: OK
    UoW->>Conn: unlock()

    Note over UC,DB: closure 内: documents / libraries / blame_cache 操作

    alt 全操作成功
        UoW->>Conn: lock()
        UoW->>DB: COMMIT;
        DB-->>UoW: OK (WAL flush)
        UoW->>Conn: unlock()
        UoW-->>UC: Ok(result)
    else いずれか失敗
        UoW->>Conn: lock()
        UoW->>DB: ROLLBACK;
        DB-->>UoW: OK
        UoW->>Conn: unlock()
        UoW-->>UC: Err(UnitOfWorkError)
    end

    UoW->>Gate: unlock()
```

### 7.4 WAL モードと concurrent read

WAL (Write-Ahead Logging) モードにより:
- **Reader**: WAL checkpoint 前の旧バージョンを読む。write transaction と concurrent に動作可能
- **Writer**: 単一。`tokio::sync::Mutex<rusqlite::Connection>` で直列化
- **MCP serve 中の search**: read-only query は WAL スナップショット経由で write lock を取得せずに実行可能

---

## 8. 接続設定 (論点 3)

### 8.1 PRAGMA 設定

論点 3 の採用案: `journal_mode=WAL + synchronous=NORMAL + busy_timeout=5000 + foreign_keys=ON`

```sql
PRAGMA journal_mode  = WAL;       -- WAL モード: concurrent read を可能に
PRAGMA synchronous   = NORMAL;    -- WAL mode では NORMAL が安全で高速
PRAGMA busy_timeout  = 5000;      -- write lock 競合時の最大待機 5 秒
PRAGMA foreign_keys  = ON;        -- FK 制約を有効化
PRAGMA cache_size    = -8000;     -- 8 MB ページキャッシュ (マイナス値は KiB 単位)
PRAGMA temp_store    = MEMORY;    -- 一時テーブルをメモリに
PRAGMA mmap_size     = 268435456; -- 256 MB mmap (大規模 index の I/O 削減)
```

### 8.2 接続数方針

**single connection**: polydocs は single process / single binary として動作するため、connection pool は使用しない。1 本の `rusqlite::Connection` を `Arc<tokio::sync::Mutex<Connection>>` で保持し、全 I/O を直列化する。

| 項目 | 設定 | 理由 |
|---|---|---|
| connection 数 | 1 | single process。r2d2 等の pool は不要 |
| Mutex | `tokio::sync::Mutex` | async task 間での排他制御 |
| busy_timeout | 5000 ms | polydocs serve 中の write lock 競合 (稀) への対処 |

### 8.3 sqlite-vec 統合方式 (ADR-003 v2.0.0: 静的リンク採用)

ADR-003 v2.0.0 の決定に従い、sqlite-vec は **Cargo crate として静的リンク** する (loadable extension による動的ロードは不採用)。`polydocs-infrastructure` (dal/ mod) は workspace の `[workspace.dependencies]` を参照する形で `sqlite-vec = "=0.1.9"` を依存に宣言し、ビルド時にバイナリへ統合する。

```toml
# Cargo.toml (workspace root)
[workspace.dependencies]
rusqlite   = { version = "0.39.0", features = ["bundled"] }
sqlite-vec = "=0.1.9"  # 厳格 pin (ADR-003 v2.0.0、 stable 採用)

# crates/polydocs-infrastructure/Cargo.toml
[dependencies]
rusqlite   = { workspace = true }
sqlite-vec = { workspace = true }
```

静的リンクにより:
- end user の SQLite バージョンへの依存がなくなり、単一バイナリ配布で確実に動作する
- `conn.load_extension(...)` 呼び出しは不要 (sqlite-vec が connection 初期化時に自動登録される)

health check は connection open 後に `CREATE VIRTUAL TABLE temp._vec_health_check USING vec0(val FLOAT[1])` を実行し、直後に DROP する。これにより vec0 virtual table が利用可能かを確認しつつ、application schema に health check 用 table を残さない:

```rust
// polydocs-infrastructure/src/dal/connection.rs
pub fn open_connection(db_path: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(db_path, ...)?;
    configure_pragmas(&conn)?;
    // sqlite-vec は polydocs-infrastructure (dal/ mod) に静的リンクされているため load_extension 不要
    // ただし vec0 virtual table が利用可能かは health check で確認する
    verify_sqlite_vec(&conn)?;
    Ok(conn)
}

fn verify_sqlite_vec(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE VIRTUAL TABLE temp._vec_health_check USING vec0(val FLOAT[1]);
         DROP TABLE temp._vec_health_check;"
    )
}
```

health check 失敗時の接続戦略は composition root 側で扱う。vector port としては `SqliteVecStore::unavailable(...)` を注入した場合、全メソッドが `VectorStoreError::Unavailable` を返し、上位 use case が FTS5 only degraded mode に fallback できる契約にする。

---

## 9. マイグレーション戦略 (論点 1)

### 9.1 マイグレーションツール

**論点 1 の採用案**: `rusqlite_migration` crate (SQL migration、sqlite-vec extension load と互換)。

| 項目 | 内容 |
|---|---|
| crate | `rusqlite_migration` |
| 方式 | SQL ファイル方式 (Rust 埋め込み) |
| バージョン管理 | `PRAGMA user_version` で連番管理 |
| down migration | polydocs v1 は down migration 不採用 (rebuild index で対応) |

### 9.2 マイグレーション実行順序

```
1. Connection open
2. sqlite-vec health check (verify_sqlite_vec: temp table 作成 + DROP) — 静的リンクのため load_extension 不要
3. rusqlite_migration::Migrations::new(migrations).to_latest(conn)
4. Application start
```

**重要**: sqlite-vec は静的リンク (ADR-003) のため `load_extension` 呼び出しは不要。ただし `CREATE VIRTUAL TABLE temp._vec_health_check USING vec0` が動作するかを health check で確認する。health check table は DROP し、application schema には残さない。vector backend を無効化して継続する場合は、composition root が `SqliteVecStore::unavailable(...)` を注入する。

### 9.3 マイグレーションファイル一覧

マイグレーション SQL は `polydocs-infrastructure/src/dal/migrations/` 以下に Rust の `include_str!` マクロで埋め込む。

| バージョン | ファイル名 | 内容 |
|---|---|---|
| V001 | `V001__init.sql` | libraries / documents / documents_fts / documents_vec / blame_cache / metrics_events テーブル作成 + INDEX + trigger |
| V002 | `V002__metrics_event_type_expand.sql` | metrics_events.event_type に auth / trust 値を含む CHECK 制約を追加 |
| V003 | `V003__library_display_name.sql` | libraries.display_name を追加し既存行を name で backfill |

### 9.4 V001__init.sql 全体

```sql
-- V001__init.sql: 初期スキーマ
-- sqlite-vec extension は migration 実行前にロード済みであること

CREATE TABLE IF NOT EXISTS libraries (
    name                   TEXT    NOT NULL,
    repo                   TEXT    NOT NULL,
    branch                 TEXT    NOT NULL DEFAULT 'main',
    docs_path              TEXT    NOT NULL DEFAULT 'docs',
    base_url               TEXT    NOT NULL DEFAULT '',
    last_synced_sha        TEXT,
    last_synced_at         TEXT,
    staleness_fresh_days   INTEGER NOT NULL DEFAULT 30,
    staleness_recent_days  INTEGER NOT NULL DEFAULT 180,
    staleness_stale_days   INTEGER NOT NULL DEFAULT 365,
    PRIMARY KEY (name)
) STRICT;

CREATE TABLE IF NOT EXISTS documents (
    id                  INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    library             TEXT    NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    path                TEXT    NOT NULL,
    chunk_index         INTEGER NOT NULL,
    title               TEXT    NOT NULL DEFAULT '',
    content             TEXT    NOT NULL,
    url                 TEXT    NOT NULL DEFAULT '',
    line_start          INTEGER NOT NULL DEFAULT 0,
    line_end            INTEGER NOT NULL DEFAULT 0,
    last_updated        TEXT    NOT NULL,
    function_signatures TEXT,
    CONSTRAINT uq_documents_chunk UNIQUE (library, path, chunk_index)
) STRICT;

CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts
USING fts5(
    title,
    content,
    library UNINDEXED,
    doc_id  UNINDEXED,
    content='documents',
    content_rowid='id'
);

CREATE VIRTUAL TABLE IF NOT EXISTS documents_vec
USING vec0(
    doc_id    INTEGER PRIMARY KEY,
    embedding FLOAT[384]
);

CREATE TABLE IF NOT EXISTS blame_cache (
    library    TEXT NOT NULL REFERENCES libraries(name) ON DELETE CASCADE,
    file_path  TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    blame_json TEXT NOT NULL,
    cached_at  TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (library, file_path, commit_sha)
) STRICT;

CREATE TABLE IF NOT EXISTS metrics_events (
    id         INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    event_type TEXT    NOT NULL,
    library    TEXT,
    latency_ms INTEGER,
    status     TEXT    NOT NULL DEFAULT 'success',
    error_kind TEXT,
    detail     TEXT,
    timestamp  TEXT    NOT NULL DEFAULT (datetime('now'))
) STRICT;

-- INDEX
CREATE INDEX IF NOT EXISTS idx_documents_library
ON documents (library);

CREATE INDEX IF NOT EXISTS idx_documents_library_staleness
ON documents (library, last_updated);

CREATE INDEX IF NOT EXISTS idx_libraries_last_synced_sha
ON libraries (name, last_synced_sha);

CREATE INDEX IF NOT EXISTS idx_metrics_events_timestamp
ON metrics_events (timestamp);

CREATE INDEX IF NOT EXISTS idx_metrics_events_event_type
ON metrics_events (event_type, timestamp);

-- FTS5 同期 TRIGGER
CREATE TRIGGER IF NOT EXISTS documents_ai
AFTER INSERT ON documents
BEGIN
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_ad
AFTER DELETE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
END;

CREATE TRIGGER IF NOT EXISTS documents_au
AFTER UPDATE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, library, doc_id)
    VALUES ('delete', old.id, old.title, old.content, old.library, old.id);
    INSERT INTO documents_fts(rowid, title, content, library, doc_id)
    VALUES (new.id, new.title, new.content, new.library, new.id);
END;
```

### 9.5 V002__metrics_event_type_expand.sql

```sql
-- V002__metrics_event_type_expand.sql: metrics_events.event_type CHECK 追加

DROP INDEX IF EXISTS idx_metrics_events_timestamp;
DROP INDEX IF EXISTS idx_metrics_events_event_type;

CREATE TABLE metrics_events_v002 (
    id         INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    event_type TEXT    NOT NULL CHECK (
        event_type IN ('search', 'index', 'sync', 'error', 'auth', 'trust')
    ),
    library    TEXT,
    latency_ms INTEGER,
    status     TEXT    NOT NULL DEFAULT 'success',
    error_kind TEXT,
    detail     TEXT,
    timestamp  TEXT    NOT NULL DEFAULT (datetime('now'))
) STRICT;
```

### 9.6 V003__library_display_name.sql

```sql
-- V003__library_display_name.sql: libraries.display_name 追加

ALTER TABLE libraries
ADD COLUMN display_name TEXT NOT NULL DEFAULT '';

UPDATE libraries
SET display_name = name
WHERE display_name = '';

CREATE TRIGGER IF NOT EXISTS libraries_display_name_not_empty_insert
BEFORE INSERT ON libraries
WHEN trim(new.display_name) = ''
BEGIN
    SELECT RAISE(ABORT, 'libraries.display_name must not be empty');
END;

CREATE TRIGGER IF NOT EXISTS libraries_display_name_not_empty_update
BEFORE UPDATE OF display_name ON libraries
WHEN trim(new.display_name) = ''
BEGIN
    SELECT RAISE(ABORT, 'libraries.display_name must not be empty');
END;
```

### 9.7 down migration 方針

polydocs v1 は down migration を提供しない。スキーマ変更が必要な場合は `polydocs add` による index rebuild で対応する。スキーマ不整合が検出された場合の対応フロー:

```
1. polydocs が起動時に rusqlite_migration で PRAGMA user_version を確認
2. 現在のスキーマバージョンより新しい migration があれば自動適用
3. スキーマ不整合 (STRICT mode 違反等) が発生した場合はエラーログを出力し
   `polydocs metrics` で確認を促す
```

---

## 10. バックアップ / 復旧

### 10.1 SQLite .backup API

SQLite はオンラインバックアップ API (`sqlite3_backup_init` / `sqlite3_backup_step` / `sqlite3_backup_finish`) を提供する。WAL モード中でも整合性のあるスナップショットを取得できる。

**バックアップ実装方針** (v2 候補機能 `polydocs backup`):

```rust
// polydocs-infrastructure/src/dal/backup.rs (v2 候補)
// rusqlite::backup::Backup を使用してオンラインバックアップ
pub async fn backup_database(
    source: &Connection,
    dest_path: &std::path::Path,
) -> Result<(), BackupError> {
    // rusqlite::backup::Backup::new(source, dest)
    // backup.run_to_completion(100, Duration::from_millis(10), None)
    todo!("v2: polydocs backup subcommand")
}
```

### 10.2 手動バックアップ手順

v1 では `polydocs backup` コマンドは未実装。手動バックアップ手順:

```bash
# 1. polydocs serve が起動中の場合は停止 (WAL checkpoint のため)
# 2. SQLite .backup コマンドでコピー
sqlite3 ~/.local/share/polydocs/polydocs.db ".backup /path/to/backup.db"

# または単純ファイルコピー (WAL mode では -wal / -shm ファイルも含める)
cp ~/.local/share/polydocs/polydocs.db /path/to/backup.db
cp ~/.local/share/polydocs/polydocs.db-wal /path/to/backup.db-wal 2>/dev/null || true
cp ~/.local/share/polydocs/polydocs.db-shm /path/to/backup.db-shm 2>/dev/null || true
```

### 10.3 復旧手順

```bash
# 1. polydocs を停止
# 2. バックアップからリストア
cp /path/to/backup.db ~/.local/share/polydocs/polydocs.db
# 3. polydocs 起動 (マイグレーション自動実行)
polydocs list
```

index データは完全に再構築可能 (`polydocs add` で再 index) なため、バックアップは主に blame_cache と metrics_events の保全が目的。

---

## 11. 性能設計 (REQ-NF-001/003)

### 11.1 性能目標

| 指標 | 目標値 | 根拠要件 |
|---|---|---|
| search latency p95 (FTS5 only) | 100ms 以下 | REQ-NF-001 |
| search latency p95 (hybrid) | 200ms 以下 | REQ-NF-002 |
| index throughput | 100 chunks/sec 以上 | REQ-NF-003 |
| top1 hit rate | v1: FTS5 only baseline 比 +5pt 以上 / v1.1+: 95% 以上 | REQ-NF-006 |

基準: 60,000 chunk 規模 (10 library × 6,000 chunks/library)

### 11.2 性能実現手段

| 目標 | 実現手段 | 関連設計 |
|---|---|---|
| search p95 100ms (FTS5) | FTS5 BM25 inverted index + WAL concurrent read + covering INDEX | §5 INDEX 設計、§8 PRAGMA |
| index throughput 100 ch/s | file 単位 `git blame --porcelain` amortize + rayon parallel + batch embed_batch | §5 blame_cache PK、詳細設計書 infrastructure.md §7 |
| staleness 計算 sub-ms | `last_updated` を index 時に DB 永続化。`age_days` は search 時に動的計算 (chrono 演算のみ) | DB-002 last_updated カラム |
| blame キャッシュヒット | in-memory LRU 1000 file + DB 永続キャッシュ (blame_cache テーブル) | DB-005 |

### 11.3 性能上の注意点

| 項目 | 注意 |
|---|---|
| chunk 単位 blame は禁止 | file 単位で `git blame --porcelain` を 1 回実行してキャッシュ (BlameAmortizePolicy、DD-072)。chunk 単位で呼ぶと 100 ch/s を達成できない |
| documents_vec の検索は library フィルタ非対応 | sqlite-vec vec0 は WHERE 句での non-vector カラムフィルタが制限あり。`doc_id IN (SELECT id FROM documents WHERE library = ?)` を KNN plan の prefilter として渡す |
| 60,000 chunk 超過時の latency degradation | search latency は 100,000 chunk 以上で degradation が想定される。eval harness で定期計測し次版で対処 |
| FTS5 content table の rebuild | FTS5 external content table は documents と同期しているが、破損時は `INSERT INTO documents_fts(documents_fts) VALUES('rebuild')` で再構築可能 |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review CRITICAL 8 + HIGH 13 + MEDIUM 5 反映: [CRITICAL-7] ADR link を実在ファイル名 (001-dip-adoption-boundary.md / 003-sqlite-vec-pin-strategy.md) に修正・ADR-002 link 追加。[CRITICAL-8] sqlite-vec ロード方式を ADR-003 決定 (静的リンク) に統一、load_extension 削除。[CRITICAL-5] metrics_events に detail TEXT 列を追加 (V001__init.sql も同期)。[MEDIUM-2] metrics_events.library 列定義に REFERENCES なし理由を注記。 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映 (本 file への直接変更なし): version bump のみ。関連変更は 07 TST / 09 SEC を参照。status: review (iter 3 reviewer 待ち) |
| 1.3.0 | 2026-05-25 | lihs | crate 命名統一に追従: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。ADR-001 v2.0.0 と整合。§1.1 intro の polydocs-dal → polydocs-infrastructure (dal/ mod)、§8.3 Cargo.toml comment を polydocs-infrastructure に、§8.3 connection.rs パスを dal/connection.rs に修正。 |

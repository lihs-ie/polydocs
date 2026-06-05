---
title: API 仕様書 — polydocs
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# API 仕様書 — polydocs

## 1. はじめに

### 1.1 目的

本文書は polydocs の外部インターフェース全体を定義する。MCP tools 3 件 (JSON Schema 形式) および CLI サブコマンド 12 件 + `serve` のシグネチャ・入出力スキーマ・エラーコード体系・安定性宣言を記述し、実装者・コントリビューター・エディタプラグイン開発者が単一文書で API の全貌を把握できることを目的とする。

### 1.2 設計判断台帳 v3 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 9 | **MCP tools = JSON Schema + CLI = Markdown table** | §3 MCP tools 仕様、§4 CLI 仕様 |
| 10 | **Strict semver + experimental tagging** | §6 Stability 宣言、§7 versioning rule |

### 1.3 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) | REQ-001〜013、UC-001〜010 |
| 上流 | [基本設計書 v1.4.0](../02-system-design/system-design.md) | SD-001〜013 |
| 上流 | [ユースケース層設計書](../03-detailed-design/use-case.md) | DD-101〜DD-111、DTO 定義 |
| 上流 | [ACL 設計書](../03-detailed-design/acl.md) | MCP adapter、エラー変換 |
| 参照 | [DB 設計書](../05-database-design/database-design.md) | schema_version、テーブル定義 |

---

## 2. API 概要

### 2.1 インターフェース一覧

| 区分 | 件数 | 安定性 | トランスポート |
|---|---|---|---|
| MCP tools | 3 | Stable | stdio JSON-RPC (rmcp 1.7.0) |
| CLI サブコマンド | 12 + serve | Stable / Experimental 混在 | OS process |

### 2.2 MCP server 起動フロー

```mermaid
sequenceDiagram
    participant Editor as Editor (Claude Code/Cursor)
    participant CLI as polydocs serve
    participant MCP as MCP Server (rmcp 1.7.0)
    participant UC as Use Case Layer
    participant DB as SQLite (FTS5 + sqlite-vec)

    Editor->>CLI: spawn process (stdio)
    CLI->>MCP: bind stdio transport
    MCP-->>Editor: {"jsonrpc":"2.0","result":{"protocolVersion":"2025-11-25","serverInfo":...}}

    Editor->>MCP: {"method":"tools/call","params":{"name":"search","arguments":{...}}}
    MCP->>UC: SearchUseCase.execute(SearchInput)
    UC->>DB: FTS5 BM25 query + vector ANN query
    DB-->>UC: ranked results
    UC-->>MCP: SearchOutput
    MCP-->>Editor: {"jsonrpc":"2.0","result":{"content":[{"type":"text","text":"..."}]}}
```

### 2.3 ID 体系

| 区分 | プレフィックス | 例 |
|---|---|---|
| MCP tool | API-001〜API-003 | API-001 search |
| CLI command | API-010〜API-020 | API-010 add |
| Error code | API-ERR-001〜 | API-ERR-001 |

---

## 3. MCP tools 仕様

### 3.1 MCP protocol 概要

- **プロトコルバージョン**: `2025-11-25` (MCP spec 2025-06-18 以降、REQ-NF-041 準拠)
- **rmcp バージョン**: `1.7.0`
- **トランスポート**: stdio JSON-RPC 2.0
- **tools/list** で以下 3 件が返る
- `--experimental-*` フラグ付きの機能は MCP 経由では未提供 (Stable のみ)

### 3.1.1 MCP tool surface (why outdated is CLI-only)

MCP server が公開するのは offline read-only retrieval tool 3 件 (`search` / `read` / `list_libraries`) のみに限定する。`add` / `sync` / `outdated` のような network-bound・mutating な maintenance command は意図的に CLI 専用とし、MCP tool としては公開しない (これにより MCP の read 経路は network に一切触れない offline-first を保てる)。

agent は staleness を `list_libraries` の `commits_behind` フィールドで観測する。この値は `polydocs outdated` (CLI) が remote HEAD と突き合わせて永続化したものであり、`list_libraries` 自体は DB に保存済みの値を返すだけで network に触れない。鮮度が古いと判明した場合に再取得 (`add` / `sync` / `outdated`) を実行するのは人間または CLI 経由のオペレーションであり、MCP read 経路の責務外とする。

### 3.2 API-001: search

**目的**: REQ-005 hybrid search — FTS5 BM25 + embedding vector RRF 統合検索 (DD-101 `SearchUseCase`)

#### Input Schema (JSON Schema Draft 7)

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "SearchInput",
  "type": "object",
  "required": ["query"],
  "additionalProperties": false,
  "properties": {
    "query": {
      "type": "string",
      "minLength": 1,
      "maxLength": 512,
      "description": "自然言語クエリ。FTS5 BM25 + embedding vector で hybrid 検索する"
    },
    "library": {
      "type": "string",
      "description": "絞り込む library 名 (libraries.name)。省略時は全 library 横断検索"
    },
    "limit": {
      "type": "integer",
      "minimum": 1,
      "maximum": 20,
      "default": 10,
      "description": "返却件数上限。MCP/CLI 共通 20 件 (latency p95 200ms 目標達成のため統一)"
    },
    "mode": {
      "type": "string",
      "enum": ["keyword", "semantic", "hybrid"],
      "default": "hybrid",
      "description": "検索モード。keyword=FTS5のみ、semantic=vector のみ、hybrid=RRF 統合"
    }
  }
}
```

#### Output Schema (JSON Schema Draft 7)

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "SearchOutput",
  "type": "object",
  "required": ["results"],
  "properties": {
    "results": {
      "type": "array",
      "items": {
        "type": "object",
        "required": [
          "library", "path", "chunk_index", "title", "url",
          "content", "last_updated", "age_days",
          "staleness_band", "is_latest", "commits_behind", "score"
        ],
        "properties": {
          "library":        { "type": "string", "description": "library 名" },
          "path":           { "type": "string", "description": "ドキュメント相対パス" },
          "chunk_index":    { "type": "integer", "minimum": 0 },
          "title":          { "type": "string" },
          "url":            { "type": "string", "format": "uri" },
          "content":        { "type": "string", "description": "chunk 本文全文 (SearchResultItem.content と同一)" },
          "last_updated":   { "type": "string", "format": "date-time", "description": "git blame 由来 ISO 8601" },
          "age_days":       { "type": "integer", "minimum": 0, "description": "last_updated からの経過日数" },
          "staleness_band": {
            "type": "string",
            "enum": ["fresh", "recent", "stale", "outdated"],
            "description": "fresh<30日 / recent 30-180日 / stale 180-365日 / outdated>365日 (REQ-013, DD-071 StalenessPolicy)"
          },
          "is_latest":      { "type": "boolean", "description": "HEAD と同一 commit の chunk か" },
          "commits_behind": { "type": "integer", "minimum": 0 },
          "language":       { "type": ["string", "null"], "description": "code block chunk の場合、その fence のソース言語 (例 rust / python)。prose chunk は null" },
          "is_code":        { "type": "boolean", "description": "code block chunk なら true、prose chunk なら false" },
          "function_signatures": {
            "type": "array",
            "items": { "type": "string" },
            "description": "chunk 内で抽出された関数シグネチャ (型付き)"
          },
          "score":          { "type": "number", "description": "RRF スコア (α/(k+fts_rank+1) + β/(k+vec_rank+1), rank は 0-based)" }
        }
      }
    }
  }
}
```

> `is_latest` / `commits_behind` は `polydocs outdated` の remote チェック (および sync 後) によって更新される。remote チェックを一度も実行していない間は `commits_behind = 0` / `is_latest = 最終 sync 時点で latest` を返す (これらの read 系経路は network に触れない)。

> code block は prose chunk とは別個の独立した chunk として index される。code block 由来の chunk は `is_code = true` を持ち、その fence のソース言語を `language` に保持する (prose chunk は `is_code = false` / `language = null`)。

#### 呼び出し例

```json
{
  "method": "tools/call",
  "params": {
    "name": "search",
    "arguments": {
      "query": "Next.js App Router streaming RSC",
      "library": "nextjs",
      "limit": 5,
      "mode": "hybrid"
    }
  }
}
```

---

### 3.3 API-002: read

**目的**: REQ-008 単一ドキュメント全文取得 (DD-111 `ReadDocumentUseCase`)

#### Input Schema

詳細設計書 use-case.md §5.2 `ReadDocumentInput` DTO と整合させる。`doc_id` による直接指定、または `library + path` 組み合わせによる指定の 2 通りをサポートする (DD-111 ReadDocumentUseCase 参照)。

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ReadInput",
  "type": "object",
  "additionalProperties": false,
  "properties": {
    "doc_id": {
      "type": "integer",
      "description": "documents.id (AUTOINCREMENT)。doc_id を指定した場合は library / path / chunk_index を無視"
    },
    "library": {
      "type": "string",
      "description": "library 名 (libraries.name)。doc_id 未指定時は必須"
    },
    "path": {
      "type": "string",
      "description": "ドキュメント相対パス。doc_id 未指定時は必須"
    },
    "chunk_index": {
      "type": "integer",
      "minimum": 0,
      "description": "特定 chunk のみ返す場合に指定。省略時は全 chunk を結合して返す"
    }
  },
  "oneOf": [
    { "required": ["doc_id"] },
    { "required": ["library", "path"] }
  ]
}
```

#### Output Schema

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ReadOutput",
  "type": "object",
  "required": ["library", "path", "title", "content", "url", "last_updated", "age_days", "staleness_band", "is_latest", "commits_behind"],
  "properties": {
    "library":        { "type": "string" },
    "path":           { "type": "string" },
    "title":          { "type": "string" },
    "content":        { "type": "string", "description": "全 chunk を chunk_index 順に結合した全文" },
    "url":            { "type": "string", "format": "uri" },
    "last_updated":   { "type": "string", "format": "date-time" },
    "age_days":       { "type": "integer", "minimum": 0 },
    "staleness_band": { "type": "string", "enum": ["fresh", "recent", "stale", "outdated"] },
    "is_latest":      { "type": "boolean" },
    "commits_behind": { "type": "integer", "minimum": 0 },
    "language":       { "type": ["string", "null"], "description": "ドキュメントの主たるソース言語 (code 中心ドキュメントの場合)。prose 主体なら null" },
    "is_code":        { "type": "boolean", "description": "ドキュメントが code block 主体か" },
    "chunk_count":    { "type": "integer", "minimum": 1 }
  }
}
```

---

### 3.4 API-003: list_libraries

**目的**: REQ-002 登録 library 一覧 + 鮮度サマリー (DD-104 `ListLibrariesUseCase`)

#### Input Schema

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ListLibrariesInput",
  "type": "object",
  "additionalProperties": false,
  "properties": {}
}
```

引数なし。登録済み全 library を返す。

#### Output Schema

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ListLibrariesOutput",
  "type": "object",
  "required": ["libraries"],
  "properties": {
    "libraries": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["name", "total_chunks", "commits_behind"],
        "properties": {
          "name":           { "type": "string" },
          "version":        { "type": ["string", "null"] },
          "last_indexed":   { "type": ["string", "null"], "format": "date-time" },
          "total_chunks":   { "type": "integer", "minimum": 0 },
          "oldest_age_days":{ "type": ["integer", "null"], "minimum": 0 },
          "commits_behind": { "type": "integer", "minimum": 0 },
          "staleness_band": { "type": "string", "enum": ["fresh", "recent", "stale", "outdated"] }
        }
      }
    }
  }
}
```

---

## 4. CLI 仕様

### 4.1 グローバルフラグ

| フラグ | 型 | デフォルト | 説明 |
|---|---|---|---|
| `--config <PATH>` | path | `$XDG_CONFIG_HOME/polydocs/config.toml` | 設定ファイルパス |
| `--db <PATH>` | path | `$XDG_DATA_HOME/polydocs/index.db` | SQLite DB パス |
| `--log-level <LEVEL>` | string | `warn` | `trace / debug / info / warn / error` |
| `--json` | bool | false | JSON 出力強制 (--format json と等価) |

### 4.2 API-010: add

**目的**: REQ-001 preset または手動指定でドキュメントを index (DD-102/DD-103)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `<library>` | string | yes | — | library 識別名 |
| `--preset <NAME>` | string | no | — | preset レジストリ名 (省略時は手動モード) |
| `--repo <URL>` | string | no* | — | Git リポジトリ URL (*手動モード時は必須) |
| `--branch <BRANCH>` | string | no | `main` | チェックアウトするブランチ |
| `--docs-path <PATH>` | string | no | `docs/` | sparse checkout するパス |
| `--base-url <URL>` | string | no | — | ドキュメント公開 URL プレフィックス |
| `--extensions <EXTS>` | string | no | `md,mdx` | 対象拡張子 (カンマ区切り) |
| `--no-embed` | bool | no | false | embedding 省略 (FTS5 のみ) |

終了コード: 0=成功 / 1=library already indexed または preset not found / 2=Git clone/auth/repository not found / 3=untrusted origin / 5=DB・IO・transaction error / 64=設定・入力 validation error

---

### 4.3 API-011: remove

**目的**: REQ-001 library 削除 (index + DB レコード)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `<library>` | string | yes | — | 削除対象 library 名 |
| `--force` | bool | no | false | 確認プロンプトをスキップ |

終了コード: 0=成功 / 1=library not found / 5=DB・IO error

---

### 4.4 API-012: list

**目的**: REQ-002 登録 library 一覧表示 (DD-104)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `--format <FMT>` | string | no | `table` | `table / json / prometheus` |

出力例 (table):
```
NAME       VERSION  CHUNKS  LAST_INDEXED          COMMITS_BEHIND  STALENESS
nextjs     15.2     4230    2026-05-24T10:00:00Z  0               fresh
fastapi    0.115    1840    2026-05-20T08:00:00Z  3               recent
```

終了コード: 0=成功 / 5=DB・IO error

---

### 4.5 API-013: search

**目的**: REQ-005 CLI からの hybrid 検索 (DD-101)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `<query>` | string | yes | — | 検索クエリ |
| `--library <NAME>` | string | no | — | 絞り込む library 名 |
| `--limit <N>` | integer | no | 5 | 返却件数 (最大 20) |
| `--mode <MODE>` | string | no | `hybrid` | `keyword / semantic / hybrid` |
| `--format <FMT>` | string | no | `text` | `text / json` |

終了コード: 0=成功 (結果なし・FTS5-only degraded warning を含む) / 1=library not found / 5=DB・IO error

---

### 4.6 API-014: sync

**目的**: REQ-003 差分 re-index (DD-105)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `[library]` | string | no | — | 対象 library (省略時は全件) |
| `--force` | bool | no | false | 強制 full rebuild |
| `--no-embed` | bool | no | false | embedding 省略 |
| `--experimental-schedule <CRON>` | string | no | — | Experimental。crontab 形式でデーモン起動 |

> `--experimental-schedule` は Experimental (論点 10)。Stable になるまで破壊的変更があり得る。

終了コード: 0=成功 / 1=library not found / 2=Git fetch/auth error / 4=offline mode active / 5=DB・IO・transaction error

---

### 4.7 API-015: setup

**目的**: REQ-002 エディタ設定ファイルに `polydocs serve` エントリを自動追記 (DD-106)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `--editor <EDITOR>` | string | yes | — | `claude-code / cursor / cline / codex` |
| `--dry-run` | bool | no | false | 変更内容をプレビューのみ |

終了コード: 0=成功 / 5=設定ファイル書き込み・IO error / 64=unsupported editor

---

### 4.8 API-016: metrics

**目的**: REQ-006 / REQ-012 検索統計・index 統計の表示 (DD-107)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `--format <FMT>` | string | no | `json` | `json / prometheus` |

終了コード: 0=成功 / 5=DB・IO error

---

### 4.9 API-017: preset-validate

**目的**: REQ-004 preset YAML の検証 (DD-108)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `[preset]` | string | no | — | 対象 preset 名 (省略または `--all` で全件) |
| `--all` | bool | no | false | 全 preset を検証 |

終了コード: 0=全件 valid / 2=GitHub API validation network/auth error / 5=registry load・IO error / 64=preset YAML invalid

---

### 4.10 API-018: eval

**目的**: REQ-006 / REQ-007 retrieval 評価 (DD-109) — 論点 6 golden set 実行

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `[library]` | string | no | — | 対象 library (省略時は全 golden set) |
| `--questions <PATH>` | path | no | `tests/fixtures/eval/questions.yaml` | 質問セット YAML パス (07 テスト仕様書 §10.1 と一致) |
| `--grid-search` | bool | no | false | RRF α/β/k の grid search 実行 |
| `--format <FMT>` | string | no | `text` | `text / json` |

出力例:
```
library=nextjs  top1=0.96  top3=0.99  top10=1.00  p95=87ms
library=fastapi top1=0.94  top3=0.98  top10=1.00  p95=92ms
```

終了コード: 0=v1 は FTS5 only baseline 比 +5pt 以上、v1.1+ は top1_hit_rate ≥ 0.95 / 1=閾値未達または library/questions not found / 5=search・DB・IO error

---

### 4.11 API-019: trust

**目的**: REQ-011 preset origin allowlist 管理 (DD-110)

| サブコマンド | 引数 | 説明 |
|---|---|---|
| `trust add <origin>` | origin: URL prefix | allowlist に追加 |
| `trust remove <origin>` | origin: URL prefix | allowlist から削除 |
| `trust list` | — | 現在の allowlist を表示 |

終了コード: 0=成功 / 1=origin not found (remove 時) / 5=allowlist file・IO error / 64=invalid origin URL

---

### 4.12 API-020: serve

**目的**: MCP server を stdio transport で起動 (SD-004)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| (なし) | — | — | — | stdin/stdout で JSON-RPC 待ち受け |

`polydocs serve` はエディタから spawn され、`tools/list` / `tools/call` を処理する。通常ユーザーが直接呼ぶことはない (`polydocs setup` が設定ファイルに記述する)。

終了コード: 0=正常終了 (SIGTERM) / 5=MCP server startup・DB・IO error

---

### 4.13 API-021: auth

**目的**: GitHub token 管理 (論点 14、SEC-004〜SEC-006)

| サブコマンド | 説明 |
|---|---|
| `auth login` | GitHub token を対話入力し OS 鍵ストアに保存 |
| `auth logout` | OS 鍵ストアから token を削除 |
| `auth status` | token 存在確認と有効期限を表示 |

終了コード: 0=成功 / 64=empty token (CLI validation error) / 5=keychain・IO error

---

### 4.14 API-022: outdated

**目的**: REQ-003 各 library の indexed commit を remote HEAD と比較し、何 commit 遅れているか (`commits_behind` / `origin_head_sha`) を記録する。re-index は行わない (鮮度チェック専用)

| 引数/フラグ | 型 | Required | デフォルト | 説明 |
|---|---|---|---|---|
| `[library]` | string | no | — | 対象 library (省略時は全件) |
| `--format <FMT>` | string | no | `text` | `text / json` |

各 library の indexed commit を remote HEAD と突き合わせ、`commits_behind` / `origin_head_sha` を更新する (re-index なし)。network-bound であり、`POLYDOCS_OFFLINE=1` のもとでは失敗する。

終了コード: 0=成功 / 1=library not found / 4=offline mode active / 5=network・Git・DB error

---

## 5. Error code 体系

### 5.1 CLI 終了コード

| 終了コード | API-ERR ID | 名前 | 意味 | 対応 Use Case エラー |
|---|---|---|---|---|
| 0 | API-ERR-001 | `Success` | 正常終了 | — |
| 1 | API-ERR-002 | `NotFound` | 対象リソース (library / document / preset) が存在しない、または既存 library と衝突 | `XxxUseCaseError::NotFound` / `LibraryNotFound` / `PresetNotFound`, `AddLibraryUseCaseError::AlreadyExists` |
| 2 | API-ERR-003 | `ExternalError` | Git clone / fetch / GitHub authentication / repository not found | `AddLibraryUseCaseError::Clone(ClonerError::AuthenticationFailed)`, `AddLibraryUseCaseError::Clone(ClonerError::NotFound)`, `SyncLibraryUseCaseError::Network` |
| 3 | API-ERR-004 | `PermissionDenied` | allowlist 外 origin へのアクセス | `AddLibraryUseCaseError::UntrustedOrigin` |
| 4 | API-ERR-005 | `OfflineMode` | offline mode により network 必須処理を拒否 | `SyncLibraryUseCaseError::OfflineModeActive` |
| 5 | API-ERR-006 | `InternalError` | DB / IO / transaction / unexpected error | `XxxUseCaseError::Transaction(*)` / `Write(*)` / `Store(*)` / その他 unexpected |
| 64 | API-ERR-007 | `ConfigError` | 設定ファイル不正 / preset YAML 不正 / CLI validation error | `ValidatePresetsUseCaseError::RegistryLoad`, `SetupEditorUseCaseError::UnsupportedEditor`, Presentation 層 validation |

### 5.2 MCP エラーコード

MCP JSON-RPC エラーは RFC 5.1 (JSON-RPC 2.0) に従い `code` / `message` / `data` を返す。
変換の source of truth は詳細設計書 use-case.md §9.2 とし、`data.polydocs_code` に semantic code を格納する。

| JSON-RPC `code` | `data.polydocs_code` | API-ERR ID | CLI 終了コード対応 | 対応 Use Case エラー | message テンプレート |
|---|---|---|---|---|---|
| `-32602` | `INVALID_PARAMS` | API-ERR-008 | 64 (CLI parser/config validation) | 引数不正 / validation error | `"Invalid params: {field} {reason}"` |
| `-32603` | `INTERNAL_ERROR` | API-ERR-009 | 5 | `Transaction(*)` / `Write(*)` / storage failure / unexpected | `"Internal error: storage failure"` |
| `1001` | `RESOURCE_NOT_FOUND` | API-ERR-010 | 1 | `LibraryNotFound` / `NotFound` / `PresetNotFound` | `"Library not found: {library}"` |
| `1002` | `RESOURCE_NOT_FOUND` | API-ERR-011 | 1 | `ReadDocumentUseCaseError::NotFound` / `DocumentNotFound` | `"Document not found: {path}"` |
| `1003` | `PERMISSION_DENIED` | API-ERR-012 | 3 | `AddLibraryUseCaseError::UntrustedOrigin` | `"Origin not in allowlist: {url}"` |
| `1004` | `EXTERNAL_ERROR` | API-ERR-013 | 2 | `Clone(ClonerError::AuthenticationFailed)` / `Clone(ClonerError::NotFound)` | `"External error: {detail}"` |
| `1005` | `OFFLINE_MODE` | API-ERR-014 | 4 | `SyncLibraryUseCaseError::OfflineModeActive` | `"Offline mode is active. Sync requires network access"` |
| `1006` | `ALREADY_EXISTS` | API-ERR-015 | 1 | `AddLibraryUseCaseError::AlreadyExists` | `"Library already indexed: {library}"` |

`SearchUseCaseError::EmbeddingUnavailable` は JSON-RPC error response にしない。MCP tool call は成功 (`code` なし) とし、`data.polydocs_code = "DEGRADED"` 相当の warning metadata として返す。`SearchUseCaseError::Fts5SyntaxError` は自動 tokenize retry で透過し、失敗応答に露出しない。

> MCP error code `1001`〜`1006` は polydocs 独自拡張。標準外エラーは `-32603` + `INTERNAL_ERROR` にフォールバック。

### 5.3 Per-Use-Case エラー enum (抜粋)

詳細設計書 use-case.md §9.1 を source of truth とする。variant 名は以下と完全一致させること。

```rust
// polydocs-use-case/src/error/mod.rs (use-case.md §9.1 から抜粋)

pub enum SearchUseCaseError {
    LibraryNotFound { name: String },
    Search(HybridSearchError),
    EmbeddingUnavailable,
    Fts5SyntaxError,
    Store(DocStoreError),
}

pub enum AddLibraryUseCaseError {
    PresetNotFound { name: String },
    AlreadyExists { identifier: String },
    Clone(ClonerError),
    Parse(ParserError),
    Write(WriterError),
    UntrustedOrigin { url: String },
    Validation { reason: String },
    Transaction(UnitOfWorkError),
}

pub enum ReadDocumentUseCaseError {
    NotFound { doc_id: Option<i64> },
    Store(DocStoreError),
    InvalidInput { reason: String },
}

pub enum SyncLibraryUseCaseError {
    NotFound { name: String },
    Network(ClonerError),
    Parse(ParserError),
    Write(WriterError),
    Transaction(UnitOfWorkError),
    OfflineModeActive,
}
```

> CLI exit code と MCP error code への変換は §5.1 / §5.2 および詳細設計書 use-case.md §9.2 変換テーブルを参照。

---

## 6. Stability 宣言

### 6.1 Strict semver (論点 10)

polydocs は [Semantic Versioning 2.0.0](https://semver.org/) に厳格に準拠する。

| バージョン種別 | 条件 | 例 |
|---|---|---|
| PATCH (x.y.**Z**) | バグ修正のみ。API 変更なし | `1.0.0 → 1.0.1` |
| MINOR (x.**Y**.0) | 後方互換な機能追加。Stable API 変更なし | `1.0.0 → 1.1.0` |
| MAJOR (**X**.0.0) | 破壊的変更 (Stable API の削除・引数変更) | `1.0.0 → 2.0.0` |

### 6.2 Experimental フラグ規則

`--experimental-<feature>` プレフィックスを持つ CLI フラグは MINOR バージョンで破壊的変更が許容される。

```
polydocs sync --experimental-schedule '0 2 * * *'
```

- `--experimental-*` は `polydocs --help` に「[EXPERIMENTAL]」タグ付きで表示
- Stable に昇格する際は MINOR リリースでプレフィックスを除去し、古い `--experimental-<feature>` は PATCH 期間中 deprecated 扱いで残す

### 6.3 MCP tools の安定性

- `search` / `read` / `list_libraries` の 3 tools は v1 Stable
- MCP tools の Input/Output schema 変更は MAJOR バージョンアップ
- 新 tool の追加は MINOR バージョン

### 6.4 SQLite DB schema 互換性

- schema_version (migrations テーブル管理) は自動 migration (rusqlite_migration)
- v1.x 期間中は forward migration のみ提供。down migration は提供しない
- 互換性破壊 schema 変更 (カラム削除など) は MAJOR バージョンアップ + index full rebuild 必須

---

## 7. versioning rule

### 7.1 rmcp プロトコルバージョン

| 項目 | 値 |
|---|---|
| MCP spec version | `2025-11-25` (REQ-NF-041: 2025-06-18 以降に対応) |
| rmcp crate version | `1.7.0` (Cargo.toml で exact pin) |
| `initialize` response の `protocolVersion` | `"2025-11-25"` |

rmcp MINOR アップデート (新 MCP feature) は polydocs MINOR に対応。rmcp MAJOR アップデートは polydocs MAJOR に対応。

#### DB schema migration policy

DB schema バージョン (rusqlite_migration の `schema_version`) は以下のルールで管理する:

- v1.x 期間中は forward migration のみ (down migration 未提供)
- schema 変更 (カラム追加等) は MINOR バージョンで許容
- カラム削除・型変更等の破壊的変更は MAJOR バージョンアップ + index full rebuild 必須
- migration 失敗時は exit code 5 (API-ERR-006 InternalError) で abort

詳細は DB 設計書 §9 マイグレーション戦略 (DB-MIG-001〜DB-MIG-003) を参照。

### 7.2 SQLite schema_version

DB 設計書 (§9 マイグレーション戦略 DB-MIG-001〜DB-MIG-003) と対応する。

| schema_version | 変更内容 | 対応 polydocs バージョン |
|---|---|---|
| 1 | 初期 DDL (V001__init.sql: 6 table + FTS5 + sqlite-vec) | v1.0.0 |
| 2以降 | 将来の schema 拡張 (新カラム追加等) | v1.x.0 以降 |

`polydocs add` / `polydocs sync` 実行時に schema_version を確認し、古い場合は自動 migration を実行する。migration 失敗時は終了コード 5 (InternalError) で abort する。

### 7.3 バージョン確認コマンド

```bash
$ polydocs --version
polydocs 1.0.0 (commit: a1b89eb, rmcp: 1.7.0, schema_version: 1)
```

出力フォーマット: `polydocs <semver> (commit: <git-sha-7>, rmcp: <rmcp-version>, schema_version: <N>)`

---

## 8. 付録

### 8.1 MCP tools 一覧サマリー

| API ID | tool name | UC (DD) | 入力必須フィールド | 出力型 |
|---|---|---|---|---|
| API-001 | `search` | DD-101 SearchUseCase | `query` | `SearchOutput` |
| API-002 | `read` | DD-111 ReadDocumentUseCase | `doc_id` or (`library` + `path`) | `ReadOutput` |
| API-003 | `list_libraries` | DD-104 ListLibrariesUseCase | (なし) | `ListLibrariesOutput` |

### 8.2 CLI コマンド一覧サマリー

| API ID | コマンド | UC (DD) | 必須引数 | 安定性 |
|---|---|---|---|---|
| API-010 | `polydocs add` | DD-102 / DD-103 | `<library>` | Stable |
| API-011 | `polydocs remove` | — | `<library>` | Stable |
| API-012 | `polydocs list` | DD-104 | — | Stable |
| API-013 | `polydocs search` | DD-101 | `<query>` | Stable |
| API-014 | `polydocs sync` | DD-105 | — | Stable (`--experimental-schedule` のみ Experimental) |
| API-015 | `polydocs setup` | DD-106 | `--editor` | Stable |
| API-016 | `polydocs metrics` | DD-107 | — | Stable |
| API-017 | `polydocs preset-validate` | DD-108 | — | Stable |
| API-018 | `polydocs eval` | DD-109 | — | Stable |
| API-019 | `polydocs trust` | DD-110 | サブコマンド | Stable |
| API-020 | `polydocs serve` | DD-101/DD-104/DD-111 | — | Stable |
| API-021 | `polydocs auth` | — | サブコマンド | Stable |
| API-022 | `polydocs outdated` | DD-105 | — | Stable |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review CRITICAL 8 + HIGH 13 + MEDIUM 5 反映: [CRITICAL-2] MCP protocol version を 2024-11-05 → 2025-11-25 に更新 (REQ-NF-041 整合)。[CRITICAL-3] staleness_band 閾値を REQ-013 正規値 (fresh<30/recent 30-180/stale 180-365/outdated>365) に統一。[CRITICAL-6] read tool input schema を UC DTO (doc_id OR library+path) に統一・title 廃止。[HIGH-1] search limit 上限を 50→20 に統一 (MCP/CLI 共通)。[HIGH-2] API-ERR ID 体系を §5.1/§5.2 全件に適用。[HIGH-4] eval --questions default を tests/fixtures/eval/questions.yaml に修正。[HIGH-7] §5.3 Per-UC error enum を use-case.md §9.1 variant 名と完全一致。[HIGH-11] SearchOutput の snippet→content にリネーム。[MEDIUM-1] CLI 10→11 件に修正 (auth コマンド計上)。§7.1 に DB schema migration policy 追記。 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映 (本 file への直接変更なし): version bump のみ。関連変更は 07 TST / 09 SEC を参照。status: review (iter 3 reviewer 待ち) |
| 1.3.0 | 2026-05-25 | lihs | crate 命名統一に追従: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。ADR-001 v2.0.0 と整合。§1.2 に層統一情報追記、§5.3 ruby comment を polydocs-use-case に修正、§1 introduction を presentation (cli/mod, mcp/mod) に修正。 |

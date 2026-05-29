---
title: 詳細設計書 — acl (polydocs)
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# 詳細設計書 — ACL (腐敗防止層) (polydocs)

## 1. はじめに

### 1.1 目的

本文書は、polydocs の Anti-Corruption Layer (ACL) の設計を定義する。外部サービスとの連携において、ドメインモデルの純粋性を保護するための Adapter の詳細を記述する。

### 1.2 設計判断台帳 v2 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 11 | ACL 範囲は 3 対象 (parser subprocess / GitHub HTTPS / Embedder) | §2 全体像 |
| 12 | Resilience: Timeout + Retry のみ (Circuit breaker は v1 不要) | §6 |

**MCP client 側 (rmcp) は ACL 不要**: rmcp 1.7.0 (crate version pin: `rmcp = "=1.7.0"`) が既に MCP プロトコル抽象 (stdio JSON-RPC) を提供しているため、polydocs-presentation (mcp/) は rmcp の型を直接使用する。ACL による重複ラップは行わない。

### 1.3 ACL 設計原則

1. **ドメインモデルの保護**: 外部サービスの型 (git2::Error / candle Tensor / process::ExitStatus) がドメイン層に漏洩しない
2. **変換の一元化**: ドメイン型 ↔ 外部モデルの変換は Adapter / Mapper に集約
3. **障害の分離**: 外部サービスの失敗が per-trait error enum に変換され、ドメイン層はエラー種別に応じて振る舞いを決定できる
4. **テスト容易性**: trait port 経由の疎結合で mock impl を容易に差し替え可能

### 1.4 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [ドメイン層設計書](./domain.md) | Port trait 定義 (DD-052〜DD-058) |
| 上流 | [インフラストラクチャ層設計書](./infrastructure.md) | Infrastructure 実装概要 |
| 関連 | [基本設計書](../02-system-design/system-design.md) | IF-001〜IF-009、§9.4 セキュリティ |

---

## 2. ポート/アダプタ全体像 (論点 11)

### 2.1 アーキテクチャ概要

```mermaid
graph LR
    subgraph Domain["Domain Layer (polydocs-domain)"]
        PortParser["Port: Parser trait\n(DD-053)"]
        PortGit["Port: GitClient trait\n(DD-058)"]
        PortCloner["Port: Cloner trait\n(DD-052)"]
        PortEmbedder["Port: Embedder trait\n(DD-056)"]
    end

    subgraph ACL_Parsers["ACL — polydocs-infrastructure (parsers/)"]
        AsciidoctorAdapter["AsciidoctorAdapter\nimplements Parser\n(AdocParser)"]
        DocutilsAdapter["DocutilsAdapter\nRST fallback subprocess"]
        AdocMapper["AdocMapper\nstdout HTML → ParsedDocument"]
    end

    subgraph ACL_Git["ACL — polydocs-infrastructure (git/)"]
        Git2Adapter["Git2Adapter\nimplements Cloner+GitClient"]
        GitMapper["GitMapper\ngit2::Error → ClonerError/GitClientError"]
    end

    subgraph ACL_Embed["ACL — polydocs-infrastructure (embed/)"]
        CandleAdapter["CandleAdapter\nimplements Embedder"]
        ModelDownloader["HuggingFaceModelDownloader\nHTTP DL + SHA256"]
        EmbedMapper["EmbedMapper\nTensor → Embedding"]
    end

    subgraph External["外部サービス"]
        Asciidoctor["asciidoctor (Ruby)\nsubprocess CLI"]
        Docutils["docutils (Python)\nsubprocess CLI (RST fallback)"]
        GitHub["GitHub HTTPS\ngit2 経由"]
        HuggingFace["HuggingFace\nmodel API (HTTPS)"]
        Candle["candle-core 0.10.2\n384 dim 推論"]
    end

    PortParser -->|"impl"| AsciidoctorAdapter
    PortParser -->|"RST fallback"| DocutilsAdapter
    PortGit -->|"impl"| Git2Adapter
    PortCloner -->|"impl"| Git2Adapter
    PortEmbedder -->|"impl"| CandleAdapter

    AsciidoctorAdapter --> AdocMapper
    AsciidoctorAdapter --> Asciidoctor
    DocutilsAdapter --> Docutils
    Git2Adapter --> GitMapper
    Git2Adapter --> GitHub
    CandleAdapter --> EmbedMapper
    CandleAdapter --> Candle
    ModelDownloader --> HuggingFace
    CandleAdapter --> ModelDownloader
```

### 2.2 ポート一覧

| ID | ポート名 (Domain trait) | 定義 crate | 責務 | 実装 Adapter |
|---|---|---|---|---|
| DD-052 | `Cloner` | polydocs-domain | sparse checkout / diff | `Git2Adapter` |
| DD-053 | `Parser` | polydocs-domain | 5 形式パース | `AsciidoctorAdapter` / `DocutilsAdapter` / 他 |
| DD-056 | `Embedder` | polydocs-domain | 384 dim 推論 | `CandleAdapter` |
| DD-058 | `GitClient` | polydocs-domain | blame / commits_behind | `Git2Adapter` |

### 2.3 アダプタ一覧

| ID | アダプタ名 | 実装 Port | 外部サービス | mod |
|---|---|---|---|---|
| DD-201 | `AsciidoctorAdapter` (= `AdocParser`) | `Parser` | asciidoctor subprocess | parsers/ |
| DD-202 | `DocutilsAdapter` | `Parser` (RST fallback) | docutils subprocess | parsers/ |
| DD-203 | `Git2Adapter` (= `Git2Cloner` + `Git2GitClient`) | `Cloner` + `GitClient` | git2 (GitHub HTTPS) | git/ |
| DD-204 | `CandleAdapter` (= `CandleEmbedder`) | `Embedder` | candle-core 0.10.2 | embed/ |
| DD-205 | `HuggingFaceModelDownloader` | 補助型 (DL のみ) | HuggingFace model API | embed/ |

---

## 3. 外部 API 概要

| ID | サービス名 | プロトコル | 認証 | レートリミット |
|---|---|---|---|---|
| EXT-001 | asciidoctor CLI | `std::process::Command` subprocess | なし (local binary) | なし |
| EXT-002 | docutils CLI | `std::process::Command` subprocess | なし (local binary) | なし |
| EXT-003 | GitHub HTTPS | git protocol over HTTPS (git2 crate) | `GITHUB_TOKEN` env or OS keychain | API rate limit (無認証 60 req/h) |
| EXT-004 | HuggingFace model API | HTTPS (HTTP GET) | なし (公開モデル) | throttle 有り |

### 3.1 エンドポイント一覧

#### EXT-001: asciidoctor subprocess

| 呼び出し形式 | 引数 | 用途 |
|---|---|---|
| `asciidoctor -b docbook5 -o - -` | stdin=.adoc content, stdout=DocBook XML | .adoc → 構造化出力変換 |
| `asciidoctor --version` | — | binary 存在確認 |

#### EXT-002: docutils subprocess

| 呼び出し形式 | 引数 | 用途 |
|---|---|---|
| `rst2html.py --quiet -` | stdin=.rst content, stdout=HTML | 複雑 directive を含む .rst の fallback 変換 |

#### EXT-003: GitHub (git2)

| 操作 | git2 API | 用途 |
|---|---|---|
| sparse clone | `Repository::clone_recurse_with_callbacks` | docs_path のみ sparse checkout |
| ls-remote | `Remote::ls` | HEAD SHA 取得 (no clone) |
| log diff | `Repository::diff_tree_to_tree` | path-filtered 変更ファイル一覧 |
| blame | `Repository::blame_file` | file 単位 blame |

#### EXT-004: HuggingFace model API

| エンドポイント | メソッド | 用途 |
|---|---|---|
| `https://huggingface.co/{model_id}/resolve/main/model.safetensors` | HTTP GET (Range: bytes=N-) | モデルファイル DL (resume 対応) |
| `https://huggingface.co/{model_id}/resolve/main/config.json` | HTTP GET | SHA256 manifest 取得 |

---

## 4. リクエスト/レスポンスマッピング

### 4.1 マッピング方針

- 外部型 (git2::Error / process::Output / candle::Tensor) はドメイン型に変換してから Domain 層へ渡す
- 変換ロジックは Mapper モジュールに集約し、Adapter 自体には変換ロジックを持たせない
- `None` / `null` の扱いは `Option<T>` で明示

### 4.2 AsciidoctorAdapter のマッピング (DD-201)

**外部 → ドメイン:**

| 外部 (process::Output) | ドメイン型 | 変換ロジック |
|---|---|---|
| `stdout` (DocBook XML bytes) | `ParsedDocument.title` | `<title>` タグ抽出 |
| `stdout` DocBook XML | `ParsedDocument.headings` | `<section>/<title>` 全件抽出 |
| `stdout` DocBook XML | `ParsedDocument.plain_text` | XML タグ除去、テキストノード結合 |
| `stdout` DocBook XML | `ParsedDocument.code_blocks` | `<programlisting language="?">` を CodeBlock に変換 |
| `exit_code != 0` | `ParserError::SubprocessFailed { code, stderr }` | exit code + stderr をそのまま格納 |
| `ENOENT` (binary not found) | `ParserError::AdaptorMissing { binary: "asciidoctor" }` | — |

```rust
// polydocs-infrastructure/src/parsers/adoc_parser.rs
// HIGH-3 対応: Parser trait が async fn 化されたため tokio::process::Command を使用。
// stdlib の wait_with_output_timeout は存在しないため tokio::time::timeout で代替。

use async_trait::async_trait;
use tokio::process::Command;
use tokio::io::AsyncWriteExt;
use tokio::time::Duration;
use polydocs_domain::domain::port::{Parser, ParsedDocument, ParserError};
use polydocs_domain::domain::value_object::DocsPath;

pub struct AdocParser;

#[async_trait]
impl Parser for AdocParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        use std::process::Stdio;

        // shell injection 防止: 引数を配列で渡す (基本設計書 §10.4)
        let mut child = Command::new("asciidoctor")
            .args(["-b", "docbook5", "-o", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    ParserError::AdaptorMissing { binary: "asciidoctor".into() }
                } else {
                    ParserError::SubprocessFailed { code: -1, stderr: e.to_string() }
                }
            })?;

        // stdin に content を書き込む
        if let Some(stdin) = child.stdin.take() {
            let mut stdin = stdin;
            stdin.write_all(content.as_bytes()).await
                .map_err(|e| ParserError::SubprocessFailed { code: -1, stderr: e.to_string() })?;
            // stdin を drop して EOF を通知
        }

        // tokio::time::timeout で 10 秒 timeout を実装 (stdlib wait_with_output_timeout は存在しない)
        let output = tokio::time::timeout(
            Duration::from_secs(10),
            child.wait_with_output(),
        )
        .await
        .map_err(|_| ParserError::Timeout { seconds: 10 })?
        .map_err(|e| ParserError::SubprocessFailed { code: -1, stderr: e.to_string() })?;

        if !output.status.success() {
            return Err(ParserError::SubprocessFailed {
                code: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into(),
            });
        }

        AdocMapper::docbook_to_parsed_document(&output.stdout)
    }

    fn supported_extension(&self) -> &str { "adoc" }
}
```

### 4.3 Git2Adapter のマッピング (DD-203)

**git2 raw error → ドメイン error:**

| git2 型 | ドメイン error | 変換条件 |
|---|---|---|
| `git2::Error { code: Auth }` | `ClonerError::AuthenticationFailed` | error code が `git2::ErrorCode::Auth` |
| `git2::Error { code: NotFound }` | `ClonerError::NotFound { url }` | error code が `git2::ErrorCode::NotFound` |
| `git2::Error` (その他) | `ClonerError::Git(message)` | message をそのまま格納 |
| timeout (tokio timeout) | `ClonerError::Timeout { seconds: 60 }` | GitHub clone timeout |
| network error | `ClonerError::Network(message)` | DNS / TCP error |

**git2 blame → BlameEntry:**

| git2 型 | ドメイン型 | 変換ロジック |
|---|---|---|
| `git2::Blame` | `BlameEntry` | `blame.iter()` で全 hunk を走査 |
| `git2::BlameHunk.orig_commit_id()` | `BlameLineInfo.sha: CommitSha` | SHA hex string に変換 |
| `git2::BlameHunk.final_signature().when()` | `BlameLineInfo.author_time: DateTime` | git2::Time → chrono::DateTime<Utc> |

```rust
// polydocs-infrastructure/src/git/git_client.rs

use git2::Repository;
use polydocs_domain::domain::port::{GitClient, GitClientError};
use polydocs_domain::domain::entity::{BlameEntry, BlameLineInfo};
use std::collections::HashMap;

pub struct Git2GitClient {
    blame_cache: Arc<InMemoryBlameCache>,
}

#[async_trait]
impl GitClient for Git2GitClient {
    /// HIGH-8 対応: library を caller から受け取ることで LibraryIdentifier::new("").unwrap() を排除
    async fn blame(
        &self,
        repo_path: &std::path::Path,
        library: &LibraryIdentifier,
        file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError> {
        // owned 化 (spawn_blocking move closure に &ref を持ち込めない)
        let repo_path = repo_path.to_path_buf();
        let file_path_str = file_path.as_str().to_string();
        let library_owned = library.clone();

        tokio::task::spawn_blocking(move || {
            let repo = Repository::open(&repo_path)
                .map_err(|e| GitClientError::Operation(e.message().to_string()))?;

            let blame = repo.blame_file(
                std::path::Path::new(&file_path_str),
                Some(&mut git2::BlameOptions::new()),
            ).map_err(|e| GitClientError::Operation(e.message().to_string()))?;

            let head_sha = repo.head()
                .and_then(|h| h.peel_to_commit())
                .map(|c| c.id().to_string())
                .map_err(|e| GitClientError::Operation(e.message().to_string()))?;

            let mut blame_lines: HashMap<u32, BlameLineInfo> = HashMap::new();
            for hunk in blame.iter() {
                let sha = CommitSha::new(&hunk.orig_commit_id().to_string()[..40])
                    .map_err(|e| GitClientError::Operation(e.to_string()))?;
                let author_time = {
                    let time = hunk.final_signature().when();
                    chrono::DateTime::from_timestamp(time.seconds(), 0)
                        .unwrap_or_else(chrono::Utc::now)
                };
                let start_line = hunk.final_start_line() as u32;
                for i in 0..hunk.lines_in_hunk() as u32 {
                    blame_lines.insert(start_line + i, BlameLineInfo {
                        sha: sha.clone(),
                        author_time,
                    });
                }
            }

            // HIGH-8 対応: library は caller から渡された値を使用 (unwrap() なし)
            // file_path / commit_sha も map_err で安全に変換
            let file_path_vo = DocsPath::new(file_path_str)
                .map_err(|e| GitClientError::Operation(e.to_string()))?;
            let commit_sha = CommitSha::new(&head_sha[..40])
                .map_err(|e| GitClientError::Operation(e.to_string()))?;

            Ok(BlameEntry {
                library: library_owned,
                file_path: file_path_vo,
                commit_sha,
                blame_lines,
                cached_at: chrono::Utc::now(),
            })
        }).await.map_err(|e| GitClientError::Operation(e.to_string()))?
    }
}
```

### 4.4 CandleAdapter のマッピング (DD-204)

**candle 型 → ドメイン型:**

| candle 型 | ドメイン型 | 変換ロジック |
|---|---|---|
| `Tensor` (shape [384]) | `Embedding` | `tensor.to_vec1::<f32>()` → `Embedding::new(vec)` |
| `candle_core::Error` | `EmbedderError::InferenceFailed` | message をそのまま格納 |
| model file not found | `EmbedderError::ModelNotFound { path }` | path 文字列を格納 |
| DL timeout | `EmbedderError::DownloadFailed` | timeout + retry 後に DownloadFailed |
| HuggingFace 404 | `EmbedderError::ModelNotFound { path }` | HTTP status 404 → ModelNotFound |

---

## 5. エラー変換テーブル

### 5.1 AsciidoctorAdapter エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| exit code 0 | 正常 (`ParsedDocument`) | stdout が有効な DocBook XML |
| exit code 非 0 | `ParserError::SubprocessFailed { code, stderr }` | exit code + stderr を格納 |
| `ENOENT` (binary not found) | `ParserError::AdaptorMissing { binary: "asciidoctor" }` | spawn が `NotFound` IO error |
| spawn error (その他) | `ParserError::SubprocessFailed { code: -1, stderr }` | — |
| 10 秒 timeout | `ParserError::Timeout { seconds: 10 }` | tokio timeout 経過 |
| stdout が空 | `ParserError::ParseFailed { reason: "empty output" }` | content parse 結果が空 |

### 5.2 DocutilsAdapter エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| exit code 0 | 正常 (`ParsedDocument`) | — |
| exit code 非 0 | `ParserError::SubprocessFailed { code, stderr }` | — |
| `ENOENT` | `ParserError::AdaptorMissing { binary: "rst2html.py" }` | — |
| 10 秒 timeout | `ParserError::Timeout { seconds: 10 }` | — |

### 5.3 Git2Adapter (Cloner) エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| `git2::ErrorCode::Auth` | `ClonerError::AuthenticationFailed` | clone / fetch 時の認証失敗 |
| `git2::ErrorCode::NotFound` | `ClonerError::NotFound { url }` | リポジトリ 404 |
| DNS / TCP error | `ClonerError::Network(message)` | ネットワーク到達不可 |
| 60 秒 timeout (after 3 retries) | `ClonerError::Timeout { seconds: 60 }` | retries 消費後も timeout |
| その他 git2::Error | `ClonerError::Git(message)` | message をそのまま |

### 5.4 Git2Adapter (GitClient) エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| `git2::ErrorCode::Auth` | `GitClientError::AuthenticationFailed` | — |
| file not found in repo | `GitClientError::NotFound` | blame 対象ファイルが存在しない |
| 10 秒 timeout | `GitClientError::Timeout { seconds: 10 }` | — |
| その他 git2::Error | `GitClientError::Operation(message)` | — |

### 5.5 CandleAdapter エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| model file not found | `EmbedderError::ModelNotFound { path }` | FS に model ファイルなし |
| `candle_core::Error` (inference) | `EmbedderError::InferenceFailed(message)` | forward / pooling 失敗 |
| 5 秒 timeout | `EmbedderError::Timeout { seconds: 5 }` | CPU 推論 timeout |

### 5.6 HuggingFaceModelDownloader エラー変換

| 外部状態 | ドメイン error variant | 条件 |
|---|---|---|
| HTTP 404 | `EmbedderError::ModelNotFound { path: url }` | モデル ID が不正 / private |
| HTTP timeout (300s, after 3 retries) | `EmbedderError::DownloadFailed(message)` | DL 完了前に timeout |
| SHA256 mismatch | `EmbedderError::DownloadFailed("sha256 mismatch")` | ファイル破損 |
| FS write error | `EmbedderError::DownloadFailed(io_error)` | disk full 等 |

### 5.7 エラー変換フロー

```mermaid
flowchart TD
    ExtCall["外部サービス呼び出し\n(subprocess / git2 / candle / HTTP)"] --> Recv{レスポンス種別}

    Recv -->|"exit code 0 / OK"| Map["ドメイン型へマッピング\n(Mapper module)"]
    Map --> Return["ParsedDocument / Embedding\n/ BlameEntry / CommitSha\nを返却"]

    Recv -->|"timeout"| TimeoutErr["Timeout error 生成"]
    Recv -->|"不正終了 / API error"| Classify{"error 種別判定"}

    Classify -->|"auth failure"| AuthErr["AuthenticationFailed\n/ AuthFailed variant"]
    Classify -->|"not found (404)"| NotFoundErr["NotFound variant"]
    Classify -->|"binary missing (ENOENT)"| MissingErr["AdaptorMissing variant"]
    Classify -->|"その他"| GenErr["Generic error\n(message 保持)"]

    TimeoutErr --> Retry{"Retry 対象?"}
    GenErr --> Retry
    AuthErr --> NoRetry["Retry なし\nドメイン error をスロー"]
    NotFoundErr --> NoRetry
    MissingErr --> NoRetry

    Retry -->|"Yes (GitHub clone)"|  RetryLoop["Retry with\nexponential backoff\n(max 3 回)"]
    Retry -->|"No (subprocess / inference)"| NoRetry
    RetryLoop -->|"retry 上限到達"| FinalErr["最終 domain error をスロー"]
    RetryLoop -->|"成功"| Map
```

---

## 6. レジリエンスパターン (論点 12)

**Circuit breaker は v1 では採用しない。** 理由: polydocs は single user CLI ツールであり、concurrent 呼び出しが少なく、timeout + retry で十分。Circuit breaker は concurrent request が多い server-side API で有効なパターンであり、polydocs v1 のユースケースには over-engineering となる。

### 6.1 Timeout 設定

| Adapter | timeout | 対象操作 | 備考 |
|---|---|---|---|
| `AsciidoctorAdapter` | 10 秒 | subprocess 実行全体 | deterministic 変換。timeout = 失敗とみなす |
| `DocutilsAdapter` | 10 秒 | subprocess 実行全体 | 同上 |
| `Git2Adapter` (clone) | 60 秒 | sparse checkout clone | retry 1 回あたり 60 秒 |
| `Git2Adapter` (fetch/diff/blame) | 10 秒 | git2 I/O 操作 | blame timeout は git log fallback (基本設計書 §8.2) |
| `HuggingFaceModelDownloader` | 300 秒 | model ファイル DL (1 chunk) | resume があれば再開、なければ全 DL |
| `CandleAdapter` (inference) | 5 秒 | forward pass 1 テキスト | deterministic CPU 計算。timeout = InferenceFailed |

### 6.2 Retry 設定

| Adapter | max retry | backoff | retry 条件 |
|---|---|---|---|
| `AsciidoctorAdapter` | **0** (retry なし) | — | deterministic fail (exit code は再実行しても変わらない) |
| `DocutilsAdapter` | **0** (retry なし) | — | 同上 |
| `Git2Adapter` (clone) | **3** | exponential (base 1s: 1→2→4s) | network / timeout 系のみ。auth / not-found は retry しない |
| `Git2Adapter` (blame) | **1** | fixed 1s | timeout のみ。その他は retry しない |
| `HuggingFaceModelDownloader` | **3** | exponential (base 2s: 2→4→8s) | network / timeout。resume 対応のため再開 DL |
| `CandleAdapter` (inference) | **0** (retry なし) | — | deterministic CPU/GPU 計算 |

> **MEDIUM-6 対応: worst case 総所要時間**: `HuggingFaceModelDownloader` は timeout 300 秒 × 最大 4 回 (初回 + retry 3) = 1200 秒 + backoff 合計 14 秒 ≈ **約 20 分**。
> ユーザーが待機する可能性のある最大時間として CLI の progress 表示で明示すること。
> resume DL が機能する場合は実際には大幅に短縮される。

### 6.3 Retry 実装 (Git2Adapter の例)

```rust
// polydocs-infrastructure/src/git/retry.rs

use std::time::Duration;
use polydocs_domain::domain::port::ClonerError;

pub async fn with_retry<F, T, Fut>(
    max_retries: u32,
    base_delay: Duration,
    operation: F,
) -> Result<T, ClonerError>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<T, ClonerError>>,
{
    let mut attempt = 0;
    loop {
        match operation().await {
            Ok(val) => return Ok(val),
            Err(e) if is_retryable(&e) && attempt < max_retries => {
                attempt += 1;
                let delay = base_delay * 2u32.pow(attempt - 1);
                tracing::warn!(
                    attempt = attempt,
                    max_retries = max_retries,
                    delay_ms = delay.as_millis(),
                    error = %e,
                    "retrying operation"
                );
                tokio::time::sleep(delay).await;
            }
            Err(e) => return Err(e),
        }
    }
}

fn is_retryable(error: &ClonerError) -> bool {
    matches!(error,
        ClonerError::Network(_) | ClonerError::Timeout { .. }
        // auth / not-found は retry しない
    )
}
```

### 6.4 blame timeout フォールバック

git blame が 10 秒で timeout した場合、`last_updated` を file の最新 commit (git log) にフォールバックし、`metrics_events` に `status='fallback'` として記録する (基本設計書 §8.2、§9.2)。

```rust
// polydocs-infrastructure/src/git/git_client.rs (blame timeout fallback)

pub async fn blame_with_fallback(
    &self,
    repo_path: &std::path::Path,
    file_path: &DocsPath,
    library: &LibraryIdentifier,
) -> BlameEntry {
    // HIGH-8 対応: trait の blame() に library 引数を渡す
    match tokio::time::timeout(
        Duration::from_secs(10),
        self.blame(repo_path, library, file_path)
    ).await {
        Ok(Ok(entry)) => entry,
        Ok(Err(e)) => {
            tracing::warn!(
                library = library.as_str(),
                file = file_path.as_str(),
                error = ?e,
                "blame failed, falling back to git log"
            );
            // git log fallback: file の最新 commit を全行に適用
            self.blame_fallback_from_log(repo_path, library, file_path).await
                .unwrap_or_else(|_| {
                    // BlameEntry::all_unknown は domain.md に未定義のため、最小限の placeholder を構築
                    // (HIGH-8: all_unknown() は使わずインライン構築)
                    BlameEntry {
                        library: library.clone(),
                        file_path: file_path.clone(),
                        commit_sha: CommitSha::new("0000000").expect("static valid sha"),
                        blame_lines: std::collections::HashMap::new(),
                        cached_at: chrono::Utc::now(),
                    }
                })
        }
        Err(_timeout) => {
            tracing::warn!(
                library = library.as_str(),
                file = file_path.as_str(),
                "blame timed out, falling back to git log"
            );
            self.blame_fallback_from_log(repo_path, library, file_path).await
                .unwrap_or_else(|_| BlameEntry {
                    library: library.clone(),
                    file_path: file_path.clone(),
                    commit_sha: CommitSha::new("0000000").expect("static valid sha"),
                    blame_lines: std::collections::HashMap::new(),
                    cached_at: chrono::Utc::now(),
                })
        }
    }
}
```

---

## 7. テスト戦略

### 7.1 モック/スタブ方針

- **ユニットテスト**: port trait の mock impl を使用し、Use Case / Domain Service のロジックを検証
- **結合テスト**: Adapter ごとに subprocess / git2 / candle を実際に呼び出す integration test
- **contract テスト**: asciidoctor / docutils の出力フォーマットが変化した場合にテスト失敗で検知

### 7.2 テストダブル一覧

| ポート名 | 種別 | クラス名 | 配置 | 用途 |
|---|---|---|---|---|
| `Parser` | Mock | `MockParser` | `polydocs-domain/tests/` | Use Case + Domain Service ユニットテスト |
| `GitClient` | Mock | `MockGitClient` | `polydocs-domain/tests/` | StalenessCalculator / SyncLibraryUseCase テスト |
| `Embedder` | Mock | `MockEmbedder` | `polydocs-domain/tests/` | HybridSearchService テスト |
| `DocStore` | Mock | `MockDocStore` | `polydocs-domain/tests/` | Use Case ユニットテスト |
| `VectorStore` | Mock | `MockVectorStore` | `polydocs-domain/tests/` | Use Case ユニットテスト |
| `Cloner` | Mock | `MockCloner` | `polydocs-domain/tests/` | AddLibraryUseCase テスト |
| `AsciidoctorAdapter` | Integration | 実 subprocess | `polydocs-infrastructure/tests/parsers/` | asciidoctor binary が存在する場合のみ実行 |
| `DocutilsAdapter` | Integration | 実 subprocess | `polydocs-infrastructure/tests/parsers/` | docutils binary が存在する場合のみ実行 |
| `Git2Adapter` | Integration | 実 git2 | `polydocs-infrastructure/tests/git/` | テスト用 bare repo (temp dir) |
| `CandleAdapter` | Integration | 実 candle | `polydocs-infrastructure/tests/embed/` | model DL が完了している場合のみ実行 |

### 7.3 Mock 実装例

```rust
// polydocs-domain/tests/mock/mock_parser.rs

use polydocs_domain::domain::port::{Parser, ParsedDocument, CodeBlock, ParserError};
use polydocs_domain::domain::value_object::DocsPath;

pub struct MockParser {
    pub result: Result<ParsedDocument, ParserError>,
    pub extension: String,
}

impl MockParser {
    pub fn success(title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            result: Ok(ParsedDocument {
                title: Some(title.into()),
                headings: vec![],
                plain_text: content.into(),
                code_blocks: vec![],
            }),
            extension: "md".into(),
        }
    }

    pub fn failure(error: ParserError, extension: impl Into<String>) -> Self {
        Self { result: Err(error), extension: extension.into() }
    }
}

/// HIGH-3 対応: Parser が async 化されたため MockParser も async_trait を実装
#[async_trait]
impl Parser for MockParser {
    async fn parse(&self, _content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        self.result.clone()
    }
    fn supported_extension(&self) -> &str { &self.extension }
}

// polydocs-domain/tests/mock/mock_embedder.rs

use async_trait::async_trait;
use polydocs_domain::domain::port::{Embedder, EmbedderError};
use polydocs_domain::domain::value_object::Embedding;

pub struct MockEmbedder {
    pub dim: usize,
    pub fail: bool,
}

impl MockEmbedder {
    pub fn working() -> Self { Self { dim: 384, fail: false } }
    pub fn unavailable() -> Self { Self { dim: 384, fail: true } }
}

#[async_trait]
impl Embedder for MockEmbedder {
    async fn embed(&self, _text: &str) -> Result<Embedding, EmbedderError> {
        if self.fail {
            return Err(EmbedderError::Unavailable);
        }
        let vec = vec![0.0f32; self.dim];
        Embedding::new(vec).map_err(|e| EmbedderError::InferenceFailed(e.to_string()))
    }

    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Embedding>, EmbedderError> {
        let mut results = Vec::with_capacity(texts.len());
        for text in texts {
            results.push(self.embed(text).await?);
        }
        Ok(results)
    }
}

// HIGH-6: 残り 4 件の Mock skeleton

// polydocs-domain/tests/mock/mock_git_client.rs

pub struct MockGitClient {
    pub blame_result: Result<BlameEntry, GitClientError>,
    pub commits_behind: u64,
}

impl MockGitClient {
    pub fn with_blame(entry: BlameEntry) -> Self {
        Self { blame_result: Ok(entry), commits_behind: 0 }
    }
    pub fn failing(error: GitClientError) -> Self {
        Self { blame_result: Err(error), commits_behind: 0 }
    }
}

#[async_trait]
impl GitClient for MockGitClient {
    async fn blame(
        &self,
        _repo_path: &std::path::Path,
        _library: &LibraryIdentifier,
        _file_path: &DocsPath,
    ) -> Result<BlameEntry, GitClientError> {
        self.blame_result.clone()
    }

    async fn log_commits_behind(
        &self,
        _repo_path: &std::path::Path,
        _from_sha: &CommitSha,
        _to_sha: &CommitSha,
        _docs_path: &DocsPath,
    ) -> Result<u64, GitClientError> {
        Ok(self.commits_behind)
    }
}

// polydocs-domain/tests/mock/mock_doc_store.rs

pub struct MockDocStore {
    pub libraries: Vec<Library>,
    pub documents: Vec<Document>,
    pub fts5_results: Result<Vec<(i64, f64)>, DocStoreError>,
}

impl MockDocStore {
    pub fn empty() -> Self {
        Self { libraries: vec![], documents: vec![], fts5_results: Ok(vec![]) }
    }
}

#[async_trait]
impl DocStore for MockDocStore {
    async fn fts5_search(&self, _: &str, _: Option<&LibraryIdentifier>, _: usize) -> Result<Vec<(i64, f64)>, DocStoreError> {
        self.fts5_results.clone()
    }
    async fn fetch_documents(&self, doc_ids: &[i64]) -> Result<Vec<Document>, DocStoreError> {
        Ok(self.documents.iter().filter(|d| doc_ids.contains(&d.identifier.as_i64())).cloned().collect())
    }
    async fn list_libraries(&self) -> Result<Vec<Library>, DocStoreError> { Ok(self.libraries.clone()) }
    async fn upsert_document(&self, _: &Document) -> Result<i64, DocStoreError> { todo!() }
    async fn delete_by_path(&self, _: &LibraryIdentifier, _: &DocsPath) -> Result<(), DocStoreError> { todo!() }
    async fn get_library(&self, _: &LibraryIdentifier) -> Result<Option<Library>, DocStoreError> { todo!() }
    async fn upsert_library(&self, _: &Library) -> Result<(), DocStoreError> { Ok(()) }
    async fn delete_library(&self, _: &LibraryIdentifier) -> Result<(), DocStoreError> { todo!() }
    async fn get_blame_entry(&self, _: &LibraryIdentifier, _: &DocsPath, _: &CommitSha) -> Result<Option<BlameEntry>, DocStoreError> { Ok(None) }
    async fn upsert_blame_entry(&self, _: &BlameEntry) -> Result<(), DocStoreError> { Ok(()) }
    async fn gc_blame_cache(&self, _: &LibraryIdentifier, _: &DocsPath, _: &CommitSha) -> Result<u64, DocStoreError> { Ok(0) }
}

// polydocs-domain/tests/mock/mock_vector_store.rs

pub struct MockVectorStore {
    pub search_results: Result<Vec<(i64, f64)>, VectorStoreError>,
}

impl MockVectorStore {
    pub fn with_results(results: Vec<(i64, f64)>) -> Self { Self { search_results: Ok(results) } }
    pub fn unavailable() -> Self { Self { search_results: Err(VectorStoreError::Unavailable) } }
}

#[async_trait]
impl VectorStore for MockVectorStore {
    async fn upsert(&self, _: i64, _: &Embedding) -> Result<(), VectorStoreError> { Ok(()) }
    async fn search(&self, _: &Embedding, _: Option<&LibraryIdentifier>, _: usize) -> Result<Vec<(i64, f64)>, VectorStoreError> {
        self.search_results.clone()
    }
    async fn delete(&self, _: i64) -> Result<(), VectorStoreError> { Ok(()) }
    async fn delete_by_library(&self, _: &LibraryIdentifier) -> Result<(), VectorStoreError> { Ok(()) }
}

// polydocs-domain/tests/mock/mock_cloner.rs

pub struct MockCloner {
    pub clone_result: Result<CommitSha, ClonerError>,
    pub head_sha: Result<CommitSha, ClonerError>,
    pub diff_paths_result: Result<Vec<DocsPath>, ClonerError>,
}

impl MockCloner {
    pub fn with_sha(sha: CommitSha) -> Self {
        Self { clone_result: Ok(sha.clone()), head_sha: Ok(sha), diff_paths_result: Ok(vec![]) }
    }
    pub fn network_error() -> Self {
        Self {
            clone_result: Err(ClonerError::Network("mock network error".into())),
            head_sha: Err(ClonerError::Network("mock network error".into())),
            diff_paths_result: Ok(vec![]),
        }
    }
}

#[async_trait]
impl Cloner for MockCloner {
    async fn clone_sparse(&self, _: &BaseUrl, _: &str, _: &DocsPath, _: &std::path::Path) -> Result<CommitSha, ClonerError> {
        self.clone_result.clone()
    }
    async fn fetch_head_sha(&self, _: &BaseUrl, _: &str) -> Result<CommitSha, ClonerError> {
        self.head_sha.clone()
    }
    async fn diff_paths(&self, _: &std::path::Path, _: &CommitSha, _: &CommitSha, _: &DocsPath) -> Result<Vec<DocsPath>, ClonerError> {
        self.diff_paths_result.clone()
    }
}
```

### 7.4 Adapter 結合テスト方針

```rust
// polydocs-infrastructure/tests/parsers/adoc_integration.rs

#[tokio::test]
#[ignore = "requires asciidoctor binary"]
async fn test_adoc_parser_parses_basic_document() {
    // asciidoctor が PATH にあれば実行、なければ skip
    if which::which("asciidoctor").is_err() {
        return;
    }
    let parser = AdocParser;
    let content = "= My Title\n\nHello world\n\n[source,rust]\n----\nfn main() {}\n----\n";
    // HIGH-3 対応: Parser は async fn になったため .await が必要
    let result = parser.parse(content, &DocsPath::new("test.adoc").unwrap()).await;
    assert!(result.is_ok());
    let doc = result.unwrap();
    assert_eq!(doc.title.as_deref(), Some("My Title"));
    assert_eq!(doc.code_blocks.len(), 1);
    assert_eq!(doc.code_blocks[0].language.as_deref(), Some("rust"));
}

#[tokio::test]
async fn test_adoc_parser_returns_adaptor_missing_when_binary_absent() {
    // asciidoctor が PATH にない環境でのテスト
    // PATH を空にして実行
    std::env::set_var("PATH", "");
    let parser = AdocParser;
    let result = parser.parse("= Test\n", &DocsPath::new("test.adoc").unwrap());
    assert!(matches!(result, Err(ParserError::AdaptorMissing { binary }) if binary == "asciidoctor"));
}
```

---

## 8. 可観測性 (tracing 連携)

全 Adapter の呼び出しは `tracing` で構造化ログを出力する。

| ログ項目 | タイミング | レベル | フィールド |
|---|---|---|---|
| subprocess 起動 | `Command::spawn` 前 | DEBUG | `binary`, `file_path` |
| subprocess 完了 | `wait_with_output` 後 | INFO (成功) / WARN (失敗) | `exit_code`, `elapsed_ms` |
| git2 clone 開始 | clone 前 | INFO | `repo_url`, `branch`, `docs_path` |
| git2 clone 完了 | clone 後 | INFO | `sha`, `elapsed_ms` |
| git2 blame 開始 | blame 前 | DEBUG | `file_path` |
| blame timeout フォールバック | fallback 発生時 | WARN | `file_path`, `library` |
| Retry 実行 | retry 前 | WARN | `attempt`, `delay_ms`, `error` |
| model DL 開始 | DL 前 | INFO | `model_id`, `dest_path` |
| model DL 完了 | DL 後 | INFO | `model_id`, `elapsed_ms`, `sha256_ok` |
| inference 実行 | embed 前 | DEBUG | `text_len` |
| EmbedderError::Unavailable | FTS5-only 切替時 | WARN | `reason` |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review 反映: HIGH-3 (AdocParser を async fn + tokio::process::Command に書き直し、stdlib 非実在 wait_with_output_timeout を排除)、HIGH-6 (MockGitClient / MockDocStore / MockVectorStore / MockCloner の skeleton 追加)、HIGH-8 (Git2GitClient::blame に library 引数追加、LibraryIdentifier::new("").unwrap() / BlameEntry::all_unknown() 排除)、rmcp 1.7.0 version pin 明記、MEDIUM-6 (HuggingFace DL worst case ~20 分の脚注追加) |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映: version 1.2.0、status: review (iter 3 reviewer 待ち)。acl.md 自体への直接変更は無し (iter 2 指摘は use-case.md / infrastructure.md 側の修正)。 |
| 1.3.0 | 2026-05-25 | lihs | crate 命名を Layer 名と統一: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 旧 crate (`polydocs-core` / `polydocs-preset` / `polydocs-cli` / `polydocs-mcp` / `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git`) を Layer crate + 内部 mod に集約。 ADR-001 v2.0.0 と整合 |

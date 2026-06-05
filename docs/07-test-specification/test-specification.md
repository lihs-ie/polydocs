---
title: テスト仕様書 — polydocs
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# テスト仕様書 — polydocs

## 1. はじめに

### 1.1 目的

本文書は、polydocs のテスト戦略・テストレベル・カバレッジ目標・Mock 設計・Integration test 設計・Eval harness・Property-based test・CI 統合・テストデータ管理・テストケース総覧を定義する。

TDD (Red-Green-Refactor) を厳守し、80%+ coverage を CI で gate する方針とする。

### 1.2 テスト範囲

**対象:**

- `polydocs-domain` crate: Domain entity / value object / domain service / trait port 定義
- `polydocs-infrastructure` (dal/ mod): SqliteDocStore / SqliteVecStore / SqliteUnitOfWork / SqliteWriter
- `polydocs-infrastructure` (parsers/ mod): 5 形式 parser (md/mdx/rst/adoc/lhs)
- `polydocs-infrastructure` (embed/ mod): CandleEmbedder
- `polydocs-infrastructure` (git/ mod): Git2Cloner / Git2GitClient
- `polydocs-use-case` crate: Use Case 10 件 + YamlPresetRegistry
- `polydocs-presentation` (cli/ mod): CLI argument parsing、exit code
- `polydocs-presentation` (mcp/ mod): MCP tool schema、response format

**対象外 (v1 スコープ外):**

- E2E テスト (Playwright を使った MCP client との実通信テスト) — v2 検討
- 負荷テスト (criterion ベンチマークで代替)
- Windows / Linux arm64 での結合テスト (CI matrix で補完)

### 1.3 関連文書

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) — REQ-001〜013、REQ-NF-001〜052
- [基本設計書 v1.4.0](../02-system-design/system-design.md) — §10.8 テスト戦略
- [詳細設計書 — domain](../03-detailed-design/domain.md) — trait 定義 (DD-050〜DD-060)
- [詳細設計書 — use-case](../03-detailed-design/use-case.md) — UC 10 件 (DD-101〜DD-111)
- [詳細設計書 — infrastructure](../03-detailed-design/infrastructure.md) — Infrastructure impl
- [詳細設計書 — acl](../03-detailed-design/acl.md) — Mock / テストダブル設計 §7
- [DB 設計書](../05-database-design/database-design.md) — スキーマ、DDL

---

## 2. テスト戦略

### 2.1 TDD 方針

TDD サイクル (Red-Green-Refactor 100%) を全機能に適用する。

```mermaid
flowchart TD
    Red["RED: テストを先に書く\n#[test] fn failing_test()"] -->|cargo test: FAIL| Green
    Green["GREEN: 最小限の実装でテストを通す\nimpl minimum code"] -->|cargo test: PASS| Refactor
    Refactor["REFACTOR: 設計を改善\ntest が通ることを維持"] -->|cargo test: PASS| Red
    Refactor -->|新機能追加| Red
```

### 2.2 テストピラミッド

```
        /  Eval  \          ← 少数: retrieval quality 計測 (nightly)
       /----------\
      / Integration \      ← 中程度: trait 実装 × real SQLite / subprocess
     /----------------\
    /    Unit Tests     \  ← 多数: domain logic / value object / use case (mock)
   /--------------------\
```

| テストレベル | ツール | 対象 | 実行タイミング |
|---|---|---|---|
| Unit | `cargo test` (`#[cfg(test)]`) | domain logic / value object / use case (mock DI) | 毎コミット (CI PR) |
| Integration | `tests/` ディレクトリ (per-test tempfile) | trait 実装 × real SQLite / subprocess | 毎コミット (CI PR) |
| Eval harness | `polydocs eval` (内蔵コマンド) | 5 library × 4 質問 (= 20 質問) + REQ-013 staleness 検証用 古い API 5 質問 = 計 25 質問の retrieval quality | nightly cron、PR マージ前手動 |
| Benchmark | criterion (dev-dependency) | search latency p95 / index throughput | nightly cron |
| CI全体 | 層名 4 crate 統一 | crate 依存関係の ADR-001 v2.0.0 遵守 (Domain ownership) | 毎コミット (CI PR) |

### 2.3 設計判断台帳 v3 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 4 | Mock 戦略: mockall crate | §5 Mock 設計 |
| 5 | Test DB: per-test isolated temp file | §6 Integration test 設計 |
| 6 | Eval golden set: 5 library + 20 + 5 質問 | §7 Eval harness 設計 |
| 7 | Coverage: cargo-llvm-cov | §4 テストカバレッジ目標 |
| 8 | Proptest: 3 領域限定採用 | §8 Property-based test |

---

## 3. テストレベル詳細

### 3.1 Unit テスト

| 対象 crate | 配置 | テスト対象 |
|---|---|---|
| `polydocs-domain` | `src/**/*.rs` 内 `#[cfg(test)]` | value object smart constructor / domain service / RRF 計算 / staleness 計算 |
| `polydocs-use-case` | `src/**/*.rs` 内 `#[cfg(test)]` | Use Case (mockall mock DI) / DTO 変換 / error enum |
| `polydocs-infrastructure` (parsers/ mod) | `src/parsers/**/*.rs` 内 `#[cfg(test)]` | parser ロジック (pure text) |
| `polydocs-presentation` (cli/ mod) | `src/cli/**/*.rs` 内 `#[cfg(test)]` | CLI argument parsing (clap assert) |
| `polydocs-presentation` (mcp/ mod) | `src/mcp/**/*.rs` 内 `#[cfg(test)]` | tool schema validation |

### 3.2 Integration テスト

| 対象 crate | 配置 | テスト対象 |
|---|---|---|
| `polydocs-infrastructure` (dal/ mod) | `tests/` | SqliteDocStore / SqliteVecStore / SqliteUnitOfWork (real SQLite tempfile) |
| `polydocs-infrastructure` (parsers/ mod) | `tests/` | AsciidoctorAdapter / DocutilsAdapter (real subprocess、`#[ignore]` で optional) |
| `polydocs-infrastructure` (git/ mod) | `tests/` | Git2Cloner / Git2GitClient (real git2、bare repo fixture) |
| `polydocs-infrastructure` (embed/ mod) | `tests/` | CandleEmbedder (real model、`#[ignore]` で model DL 済み環境のみ) |
| `polydocs-use-case` | `tests/` | AddLibraryUseCase / SyncLibraryUseCase (mock Cloner + real SQLite) |

### 3.3 Eval harness (nightly)

`polydocs eval` コマンドで実行する retrieval quality 計測。5 library 横断で 20 質問 + staleness 5 質問 = **計 25 質問**の golden set に対して top1/top3/top10 hit rate と p50/p95 latency を計測する (論点 6)。詳細は §7 参照。

---

## 4. テストカバレッジ目標 (論点 7)

### 4.1 ツール

**論点 7 の採用案**: `cargo-llvm-cov` (LLVM source-based coverage、cross-platform、LCOV 出力 → Codecov 連携)

```bash
# インストール
cargo install cargo-llvm-cov

# LCOV 形式でカバレッジ計測
cargo llvm-cov --all-features --workspace --lcov --output-path lcov.info

# HTML レポート生成 (ローカル確認用)
cargo llvm-cov --all-features --workspace --html --output-dir coverage/
```

### 4.2 カバレッジ目標

| 対象 | 目標 | CI gate |
|---|---|---|
| ドメインモデル (polydocs-domain) | **80%+** 必須 | PR で threshold 未達の場合 fail |
| Use Case (polydocs-use-case) | **80%+** 必須 | PR で threshold 未達の場合 fail |
| Infrastructure (polydocs-infrastructure) | **70%+** 推奨 | 警告のみ (real DB 依存部分は integration test) |
| Presentation (polydocs-presentation) | **70%+** 推奨 | 警告のみ (CLI/MCP は integration test) |
| Workspace 全体 | **75%+** 必須 | PR で threshold 未達の場合 fail |

### 4.3 Codecov 連携

```yaml
# .github/workflows/ci.yml (抜粋)
- name: Generate coverage
  run: cargo llvm-cov --all-features --workspace --lcov --output-path lcov.info

- name: Upload to Codecov
  uses: codecov/codecov-action@v4
  with:
    files: lcov.info
    fail_ci_if_error: true
    token: ${{ secrets.CODECOV_TOKEN }}
```

---

## 5. Mock 設計 (論点 4)

### 5.1 mockall による自動 mock 生成

**論点 4 の採用案**: `mockall` crate。`#[automock]` attribute を trait に付与することで `MockXxx` 型が自動生成される。`UnitOfWork` は GAT/HRTB + boxed closure を使うため `mockall` が `Fn` object を mock できない。`UnitOfWork` だけは手書き `MockUnitOfWork` を `mock` feature で公開する。

`polydocs-use-case` (use case テスト) から `MockXxx` 型にアクセスするため、`#[cfg(test)]` ではなく `mock` feature で条件付きにする。これにより `polydocs-use-case` の `dev-dependencies` で `polydocs-domain` に `features = ["mock"]` を指定して `MockXxx` を参照できる。

```toml
# polydocs-domain/Cargo.toml
[features]
mock = ["mockall"]

[dependencies]
mockall = { version = "0.x", optional = true }
```

```toml
# polydocs-use-case/Cargo.toml
[dev-dependencies]
polydocs-domain = { path = "../polydocs-domain", features = ["mock"] }
```

### 5.2 trait × Mock 対応表 (11 trait 全件)

| ID | trait 名 | Mock 型名 | 配置 | 主な利用 Use Case |
|---|---|---|---|---|
| DD-050 | `VectorStore` | `MockVectorStore` | `polydocs-domain/src/domain/port/mod.rs` | SearchUseCase / AddLibraryUseCase |
| DD-051 | `DocStore` | `MockDocStore` | 同上 | SearchUseCase / ListLibraries / SyncLibrary |
| DD-052 | `Cloner` | `MockCloner` | 同上 | AddLibraryUseCase / SyncLibraryUseCase |
| DD-053 | `Parser` | `MockParser` | 同上 | AddLibraryUseCase / SyncLibraryUseCase |
| DD-054 | `ParserRegistry` | `MockParserRegistry` | 同上 | AddLibraryUseCase |
| DD-055 | `Chunker` | `MockChunker` | 同上 | AddLibraryUseCase |
| DD-056 | `Embedder` | `MockEmbedder` | 同上 | SearchUseCase / AddLibraryUseCase |
| DD-057 | `Writer` | `MockWriter` | 同上 | AddLibraryUseCase / SyncLibraryUseCase |
| DD-058 | `GitClient` | `MockGitClient` | 同上 | SyncLibraryUseCase / StalenessCalculator |
| DD-059 | `PresetRegistry` | `MockPresetRegistry` | 同上 | AddLibraryUseCase / ValidatePresets |
| DD-060 | `UnitOfWork` | `MockUnitOfWork` (manual) | 同上 | AddLibraryUseCase / SyncLibraryUseCase |

### 5.3 #[automock] 適用例

```rust
// polydocs-domain/src/domain/port/mod.rs

// cfg(feature = "mock") により:
//   - polydocs-use-case の dev-dependencies で features = ["mock"] を指定した際に MockXxx が生成される
//   - 通常の cargo test では optional dependency の mockall を有効化しない
#[cfg_attr(feature = "mock", mockall::automock)]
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

#[cfg_attr(feature = "mock", mockall::automock)]
#[async_trait]
pub trait DocStore: Send + Sync {
    // ... (all methods from domain.md §9.2)
}
```

### 5.4 stub 設定例 (SearchUseCase unit test)

```rust
// polydocs-use-case/src/use_case/search.rs のテスト
#[cfg(test)]
mod tests {
    use super::*;
    use mockall::predicate::*;
    use polydocs_domain::domain::port::{MockDocStore, MockVectorStore, MockEmbedder};

    #[tokio::test]
    async fn search_returns_hybrid_results_with_staleness() {
        let mut mock_doc_store = MockDocStore::new();
        let mut mock_vector_store = MockVectorStore::new();
        let mut mock_embedder = MockEmbedder::new();

        // FTS5 結果をスタブ
        mock_doc_store
            .expect_fts5_search()
            .with(eq("Next.js routing"), eq(None), eq(10usize))
            .returning(|_, _, _| Ok(vec![(1i64, 0.9), (2i64, 0.7)]));

        // embedding をスタブ
        mock_embedder
            .expect_embed()
            .returning(|_| Ok(Embedding::new(vec![0.0f32; 384]).unwrap()));

        // vector 検索をスタブ
        mock_vector_store
            .expect_search()
            .returning(|_, _, _| Ok(vec![(1i64, 0.85), (3i64, 0.6)]));

        // fetch_documents をスタブ
        mock_doc_store
            .expect_fetch_documents()
            .returning(|ids| {
                Ok(ids.iter().map(|&id| make_test_document(id)).collect())
            });

        let use_case = SearchUseCase::new(mock_doc_store, mock_vector_store, mock_embedder);
        let result = use_case.execute(SearchInput {
            query: "Next.js routing".to_string(),
            library: None,
            limit: Some(5),
            mode: Some(SearchModeDto::Hybrid),
        }).await;

        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(!output.results.is_empty());
        // RRF スコア順になっていること
        assert!(output.results[0].score >= output.results.last().unwrap().score);
    }
}
```

---

## 6. Integration テスト設計 (論点 5)

### 6.1 per-test isolated temp file

**論点 5 の採用案**: `tempfile::NamedTempFile` でテストごとに独立した SQLite ファイルを作成する。parallel test safe で、テスト終了時に自動削除される。

```toml
# polydocs-infrastructure/Cargo.toml
[dev-dependencies]
tempfile = "3.x"
```

```rust
// polydocs-infrastructure/tests/sqlite_doc_store_test.rs

use tempfile::NamedTempFile;
use polydocs_infrastructure::dal::connection::open_connection;
use polydocs_infrastructure::dal::migration::run_migrations;

async fn setup_test_db() -> (NamedTempFile, SqliteDocStore) {
    let temp_file = NamedTempFile::new().expect("tempfile creation failed");
    let conn = open_connection(temp_file.path()).expect("connection failed");
    // sqlite-vec extension load
    load_sqlite_vec(&conn).expect("sqlite-vec load failed");
    // migration 実行
    run_migrations(&conn).expect("migration failed");

    let store = SqliteDocStore::new(Arc::new(tokio::sync::Mutex::new(conn)));
    (temp_file, store)
}

#[tokio::test]
async fn upsert_library_and_list_returns_correct_data() {
    let (_temp_file, store) = setup_test_db().await;

    let library = Library::new(
        LibraryIdentifier::new("nextjs").unwrap(),
        LibraryName::new("Next.js").unwrap(),
        BaseUrl::new("https://github.com/vercel/next.js").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://nextjs.org/docs").unwrap(),
    );

    store.upsert_library(&library).await.expect("upsert failed");
    let libraries = store.list_libraries().await.expect("list failed");
    assert_eq!(libraries.len(), 1);
    assert_eq!(libraries[0].identifier.as_str(), "nextjs");
}
```

### 6.2 sqlite-vec load 各テストファイルで実行

`documents_vec` CREATE VIRTUAL TABLE が必要なため、各 integration test の setup で sqlite-vec extension をロードする。`open_connection` 内でロードを行う設計とし、テストコードで個別に呼ぶ必要がないようにする。

```rust
// polydocs-infrastructure/src/dal/connection.rs

pub fn open_connection(db_path: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(db_path, ...)?;
    configure_pragmas(&conn)?;
    load_sqlite_vec(&conn)?; // extension load (migration 前に必須)
    Ok(conn)
}
```

### 6.3 FTS5 全文検索の integration test

```rust
#[tokio::test]
async fn fts5_search_returns_bm25_ranked_results() {
    let (_temp_file, store) = setup_test_db().await;
    // ... library と document を upsert
    // FTS5 検索実行
    let results = store.fts5_search("routing", None, 10).await.unwrap();
    assert!(!results.is_empty());
    // BM25 スコア (rank) は負値: 小さい方が高スコア
    // rusqlite FTS5 の rank は負値 float として返る
}
```

### 6.4 UnitOfWork transaction rollback の integration test

```rust
#[tokio::test]
async fn unit_of_work_rolls_back_on_error() {
    let (_temp_file, uow, store) = setup_test_uow_with_store().await;

        let result = uow.execute(Box::new(|repos| Box::pin(async move {
            repos.doc_store().upsert_library(&make_library()).await?;
            // 意図的にエラーを発生させる
            Err::<(), _>(UnitOfWorkError::Operation("intentional error".into()))
        }))).await;

    assert!(result.is_err());
    // library が挿入されていないことを確認 (rollback 検証)
    // uow の外側から同じ connection を持つ store で list_libraries を呼ぶ
    let libraries = store.list_libraries().await.unwrap();
    assert!(libraries.is_empty());
}

// helper: UoW と同一 connection を持つ store を返す
async fn setup_test_uow_with_store() -> (NamedTempFile, SqliteUnitOfWork, SqliteDocStore) {
    let temp_file = NamedTempFile::new().unwrap();
    let conn = open_connection(temp_file.path()).unwrap();
    verify_sqlite_vec(&conn).unwrap();
    run_migrations(&conn).unwrap();
    let conn = Arc::new(tokio::sync::Mutex::new(conn));
    let uow = SqliteUnitOfWork::new(Arc::clone(&conn));
    let store = SqliteDocStore::new(Arc::clone(&conn));
    (temp_file, uow, store)
}
```

---

## 7. Eval harness 設計 (論点 6)

### 7.1 golden set 構成

**論点 6 の採用案**: (全 library 共通の) 20 質問 + staleness 5 質問 = **計 25 質問** (5 library × 4 質問 + staleness 専用 5 質問)

| library | 質問数 | 内容 |
|---|---|---|
| `bun` | 4 | Bun バンドラー API / lockfile v3 仕様 |
| `fastapi` | 4 | FastAPI Annotated / Depends / typing |
| `prisma` | 4 | Prisma 新記法 / schema.prisma / migrate |
| `nextjs` | 4 | Next.js App Router / Turbopack default 化 / Server Actions |
| `typescript` | 4 | TypeScript satisfies / infer / template literal |
| staleness (library 横断) | 5 | Next.js Pages Router (旧) / Bun 0.x lockfile / Prisma v4 / FastAPI 0.94 以前 / TS 4.x |

合計: 5 library × 4 質問 = 20 質問、staleness 専用 = 5 質問、**grand total = 25 質問**。

**staleness 5 質問の目的**: stale/outdated chunk に適切に `⚠️` 警告が付くことを検証する (REQ-013)。

### 7.2 golden set ファイル

```
tests/fixtures/eval/
├── questions.yaml          # 全 25 質問の定義
└── golden_answers.json     # 期待する正解文書パス (top1 判定用)
```

```yaml
# tests/fixtures/eval/questions.yaml (抜粋)
questions:
  - id: Q001
    library: nextjs
    query: "How does App Router handle server-side rendering?"
    expected_docs:
      - "app/building-your-application/rendering/server-components.md"
    staleness_check: false

  - id: Q021
    library: nextjs
    query: "How to use getServerSideProps in Next.js?"
    expected_docs:
      - "pages/building-your-application/data-fetching/get-server-side-props.md"
    staleness_check: true  # outdated chunk に警告が付くことを検証
```

### 7.3 retrieval scoring

| スコア種別 | 定義 | 目標値 |
|---|---|---|
| top1 hit rate | 正解 doc が rank 1 に含まれる質問数 / 全質問数 | **95%+** (REQ-NF-006) |
| top3 hit rate | 正解 doc が rank 1〜3 に含まれる質問数 / 全質問数 | 98%+ 推奨 |
| top10 hit rate | 正解 doc が rank 1〜10 に含まれる質問数 / 全質問数 | 99%+ 推奨 |
| p50 latency | search 実行時間の中央値 | — (計測のみ) |
| p95 latency | search 実行時間の 95 パーセンタイル | 100ms 以下 (REQ-NF-001) |

### 7.4 LLM-as-judge 設計

`polydocs eval` は 2 つの採点モードをサポートする:

| モード | 採点方法 | 必要なもの |
|---|---|---|
| keyword overlap (デフォルト) | 正解 doc パスの文字列マッチ | なし (offline 可) |
| LLM-as-judge | Anthropic Claude Opus で accuracy / hallucination / completeness を採点 | `ANTHROPIC_API_KEY` env |

```bash
# keyword overlap 採点 (offline)
polydocs eval --library nextjs --questions tests/fixtures/eval/questions.yaml

# LLM-as-judge 採点 (Anthropic API 使用)
ANTHROPIC_API_KEY=... polydocs eval --library nextjs --judge llm
```

LLM-as-judge のプロンプト (Anthropic Claude Opus、REQ-006 整合: 3 軸 0-5 scale):

```
Given the query "{query}" and the retrieved document snippet:
"{retrieved_content}"

Rate the following dimensions on a scale of 0-5 (0=worst, 5=best):
- accuracy: Is the information factually correct?
- completeness: Does it answer the query fully?
- hallucination_risk: Does it contain fabricated information? (0=none, 5=high risk)

Output JSON: {"accuracy": N, "completeness": N, "hallucination_risk": N}
Scores must be integers 0-5.
```

> REQ-006 / 設計判断台帳 v3 論点 6 に従い、LLM-as-judge は Anthropic Claude Opus を使用し、accuracy / completeness / hallucination_risk の 3 軸で 0-5 スコアを付与する。threshold: accuracy ≥ 4 かつ hallucination_risk ≤ 1 を合格とする。

### 7.5 grid search (RRF パラメータ最適化)

```bash
# α ∈ {0.5, 1.0, 2.0} × β ∈ {0.5, 1.0, 2.0} × k ∈ {30, 60, 120} = 27 通り
polydocs eval --grid-search --library nextjs
# 結果: best params が ~/.config/polydocs/config.toml に書き出される
```

---

## 8. Property-based test (論点 8)

### 8.1 proptest の限定採用

**論点 8 の採用案**: 3 領域に限定して property-based test を採用する。全面採用は避け、ランダム入力で有意なインバリアントを検証できる箇所のみに適用する。

```toml
# polydocs-domain/Cargo.toml
[dev-dependencies]
proptest = "1.x"
```

### 8.2 3 領域の property test

#### (a) Value object smart constructor (random string/Vec<f32> で valid/invalid)

```rust
// polydocs-domain/src/domain/value_object/library_identifier.rs

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn library_identifier_accepts_valid_kebab_case(
            name in "[a-z][a-z0-9-]{0,30}"
        ) {
            let result = LibraryIdentifier::new(name);
            prop_assert!(result.is_ok());
        }

        #[test]
        fn library_identifier_rejects_invalid_format(
            name in "[A-Z_].*"  // 大文字 or アンダースコア始まり
        ) {
            let result = LibraryIdentifier::new(name);
            prop_assert!(result.is_err());
        }

        #[test]
        fn embedding_rejects_wrong_dim(
            dim in 0usize..1000usize
        ) {
            prop_assume!(dim != 384);
            let vec = vec![0.0f32; dim];
            let result = Embedding::new(vec);
            prop_assert!(result.is_err());
        }
    }
}
```

#### (b) RRF score 不変量 (上位 k 件が下位より score 高)

```rust
// polydocs-domain/src/domain/service/hybrid_search_service.rs

#[cfg(test)]
mod proptest_tests {
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn rrf_scores_are_monotonically_decreasing(
            fts5_count in 1usize..50,
            vec_count in 1usize..50,
            limit in 1usize..20,
        ) {
            let fts5_results: Vec<(i64, f64)> = (0..fts5_count as i64)
                .map(|i| (i, 1.0 / (i + 1) as f64))
                .collect();
            let vec_results: Vec<(i64, f64)> = (0..vec_count as i64)
                .map(|i| (i * 2, 0.9 / (i + 1) as f64))
                .collect();

            let rrf = RrfParameters::default();
            let scored = rrf_fuse_test(&rrf, fts5_results, vec_results, limit);

            // 上位 k 件のスコアが単調非増加であること
            for window in scored.windows(2) {
                prop_assert!(window[0].score >= window[1].score,
                    "RRF scores must be monotonically non-increasing: {} < {}",
                    window[0].score, window[1].score);
            }
        }
    }
}
```

#### (c) Chunking 文字数保存 (input 全文字数 == output chunk 合計字数 + overlap)

```rust
// polydocs-domain/src/domain/service/chunking_service.rs

#[cfg(test)]
mod proptest_tests {
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn chunking_preserves_all_content(
            content in "([^\x00]{1,200}\n){1,20}",  // 改行区切り文章
        ) {
            let service = ChunkingService::default();
            let parsed = ParsedDocument {
                title: Some("Test".into()),
                headings: vec![],
                plain_text: content.clone(),
                code_blocks: vec![],
            };
            let chunks = service.chunk(&parsed, &DocsPath::new("test.md").unwrap());
            prop_assume!(chunks.is_ok());

            // 全 chunk の content を結合すると元のテキストの文字が全て含まれること
            // (overlap 許容: chunk 境界で同一テキストが重複する場合あり)
            let all_chunk_text: String = chunks.unwrap()
                .iter()
                .map(|c| c.content.as_str())
                .collect::<Vec<_>>()
                .join(" ");

            for word in content.split_whitespace().take(50) {
                prop_assert!(all_chunk_text.contains(word),
                    "chunk output must contain all input words: missing '{}'", word);
            }
        }
    }
}
```

---

## 9. CI integration

### 9.1 CI フロー

```mermaid
flowchart TD
    Push["git push\n(PR / main)"] --> CheckFormat

    subgraph PR_CI["PR CI (.github/workflows/ci.yml)"]
        CheckFormat["cargo fmt --check"] --> Clippy
        Clippy["cargo clippy --all-targets -- -D warnings"] --> Test
        Test["cargo test --all-features --workspace"] --> Coverage
        Coverage["cargo llvm-cov --workspace --lcov\n→ Codecov upload\n(Linux x86_64 のみで計測)"] --> CoverageGate
        CoverageGate{"coverage >= 80%?\n(workspace + domain + use-case)"}
        CoverageGate -->|Yes| Build
        CoverageGate -->|No| FailCI["CI FAIL: coverage below threshold"]
        Build["cargo build --release\n(各 platform)"] --> Done["PR CI PASS"]
    end

    subgraph Nightly["Nightly Cron (.github/workflows/nightly.yml)"]
        NightlyTrigger["schedule: 0 2 * * *"] --> NightlyTest
        NightlyTest["cargo test --all-features\n(全 platform × 全 Rust バージョン)"] --> Bench
        Bench["cargo bench (criterion)"] --> Eval
        Eval["polydocs eval\n(計 25 質問: 20 + staleness 5)"] --> EvalGate
        EvalGate{"top1 hit rate >= 95%?"} -->|Yes| NightlyPass
        EvalGate -->|No| NightlyFail["WARN: retrieval quality degraded"]
        NightlyPass["Nightly PASS"]
    end
```

### 9.2 PR ブロック条件

| 条件 | 処置 |
|---|---|
| `cargo fmt --check` 失敗 | PR ブロック |
| `cargo clippy -D warnings` 失敗 | PR ブロック |
| `cargo test` 失敗 | PR ブロック |
| workspace coverage < 75% | PR ブロック |
| polydocs-domain coverage < 80% | PR ブロック |

### 9.3 Nightly 専用ジョブ

| ジョブ | 目的 |
|---|---|
| `cargo test` (25 platform × Rust version matrix) | 全 OS / 全 Rust version の互換確認 |
| `cargo bench` (criterion) | search latency p95 / index throughput の回帰検出 |
| `polydocs eval` | retrieval quality 95%+ の維持確認 |
| `cargo audit` | RustSec advisory DB 照合 (SEC-009) |
| sqlite-vec stable watcher | weekly cron で sqlite-vec 新 stable release を検出 (INF-011) |

### 9.4 テスト並列化設定

```toml
# .cargo/config.toml
[test]
# integration test は per-test tempfile で isolation するため並列実行可能
# (論点 5)
```

```bash
# 並列テスト実行 (デフォルト: CPU 数)
cargo test --all-features --workspace -- --test-threads=auto
```

---

## 10. テストデータ管理

### 10.1 fixture 配置

```
tests/fixtures/
├── eval/
│   ├── questions.yaml        # 25 質問 golden set (論点 6)
│   └── golden_answers.json   # 期待正解 doc パス
├── presets/
│   ├── nextjs.yaml           # テスト用 preset YAML
│   ├── fastapi.yaml
│   └── invalid_preset.yaml   # バリデーション失敗テスト用
├── repos/
│   └── sample_bare.git/      # git2 integration test 用 bare repo
└── docs/
    ├── sample.md             # Markdown parser テスト用
    ├── sample.mdx            # MDX parser テスト用
    ├── sample.rst            # RST parser テスト用
    ├── sample.adoc           # AsciiDoc parser テスト用
    └── sample.lhs            # LHS parser テスト用
```

### 10.2 golden set YAML 仕様

```yaml
# tests/fixtures/eval/questions.yaml
version: "1.0"
questions:
  - id: "Q001"
    library: "nextjs"
    query: "<自然言語クエリ>"
    expected_top1_doc: "<期待する rank1 の doc path>"
    expected_top3_docs:
      - "<doc path 1>"
      - "<doc path 2>"
    staleness_check: false
    tags:
      - "app-router"
      - "routing"
```

### 10.3 テストデータ生成

```rust
// tests/helpers/mod.rs

pub fn make_test_library(name: &str) -> Library {
    Library::new(
        LibraryIdentifier::new(name).unwrap(),
        LibraryName::new(name.to_uppercase()).unwrap(),
        BaseUrl::new("https://github.com/test/repo").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://example.com/docs").unwrap(),
    )
}

pub fn make_test_document(id: i64, library: &str, content: &str) -> Document {
    Document {
        identifier: DocumentIdentifier::from(id),
        library: LibraryIdentifier::new(library).unwrap(),
        path: DocsPath::new("test.md").unwrap(),
        chunk_index: 0,
        title: Title::new("Test Title").unwrap(),
        content: ChunkContent::new(content).unwrap(),
        url: Url::new("https://example.com/docs/test").unwrap_or_default(),
        line_start: 1,
        line_end: 10,
        last_updated: chrono::Utc::now(),
        function_signatures: vec![],
        embedding: None,
    }
}
```

---

## 11. テストケース総覧

### 11.1 Value Object テスト

| ID | テスト対象 | テスト内容 | 種別 | 優先度 | 関連設計 |
|---|---|---|---|---|---|
| TST-001 | `LibraryIdentifier::new` | 有効な kebab-case を受け入れる | Unit | 高 | DD-020 |
| TST-002 | `LibraryIdentifier::new` | 大文字・スペースを拒否する | Unit | 高 | DD-020 |
| TST-003 | `LibraryIdentifier::new` | 空文字列を拒否する | Unit | 高 | DD-020 |
| TST-004 | `Embedding::new` | dim=384 を受け入れる | Unit | 高 | DD-029 |
| TST-005 | `Embedding::new` | dim≠384 を拒否する | Unit | 高 | DD-029 |
| TST-006 | `ChunkContent::new` | 空文字列を拒否する | Unit | 高 | DD-025 |
| TST-007 | `ChunkContent::new` | 65537 バイト超過を拒否する | Unit | 中 | DD-025 |
| TST-008 | `CommitSha::new` | 7〜64 文字 hex を受け入れる | Unit | 中 | DD-024 |
| TST-009 | `CommitSha::new` | 6 文字 hex を拒否する | Unit | 中 | DD-024 |
| TST-010 | `DocsPath::new` | `..` パストラバーサルを拒否する | Unit | 高 | DD-022 |
| TST-011 | `BaseUrl::new` | `http://` を拒否 (https 必須) | Unit | 高 | DD-023 |
| TST-012 | `StalenessThresholds::new` | fresh < recent < stale の不変条件を強制 | Unit | 高 | DD-033 |

### 11.2 Domain Service テスト

| ID | テスト対象 | テスト内容 | 種別 | 優先度 | 関連設計 |
|---|---|---|---|---|---|
| TST-020 | `StalenessCalculator::calculate` | age_days=25 → Fresh | Unit | 高 | DD-041 |
| TST-021 | `StalenessCalculator::calculate` | age_days=100 → Recent | Unit | 高 | DD-041 |
| TST-022 | `StalenessCalculator::calculate` | age_days=200 → Stale | Unit | 高 | DD-041 |
| TST-023 | `StalenessCalculator::calculate` | age_days=400 → Outdated | Unit | 高 | DD-041 |
| TST-024 | `StalenessCalculator::calculate` | 固定時刻 DI で決定論的テスト | Unit | 高 | DD-041、基本設計 §10.8 |
| TST-025 | `HybridSearchService::search` | FTS5 + vector 結果を RRF で統合 | Unit (mock) | 高 | DD-040 |
| TST-026 | `HybridSearchService::search` | EmbedderError → FTS5 only fallback | Unit (mock) | 高 | DD-040 |
| TST-027 | `HybridSearchService::search` | mode=Keyword → vector 検索をスキップ | Unit (mock) | 中 | DD-040 |
| TST-028 | `ChunkingService::chunk` | heading で分割される | Unit | 高 | DD-042 |
| TST-029 | `ChunkingService::chunk` | コードブロックが分断されない (REQ-009) | Unit | 高 | DD-042、DD-073 |
| TST-030 | `ChunkingService::chunk` | token cap 512 で分割される | Unit | 高 | DD-042 |
| TST-031 | `RrfParameters::default` | α=1.0 / β=1.0 / k=60.0 | Unit | 中 | SD-005 |

### 11.3 Use Case テスト (mockall)

| ID | テスト対象 | テスト内容 | 種別 | 優先度 | 関連設計 |
|---|---|---|---|---|---|
| TST-040 | `SearchUseCase::execute` | Hybrid 検索で RRF 統合結果を返す | Unit (mock) | 高 | DD-101 |
| TST-041 | `SearchUseCase::execute` | Fts5SyntaxError → auto tokenize retry | Unit (mock) | 高 | DD-101、use-case §10.1 |
| TST-042 | `SearchUseCase::execute` | limit > 20 → 20 に clamp | Unit (mock) | 中 | DD-101 |
| TST-043 | `AddLibraryUseCase::execute` | preset lookup → clone → parse → write | Unit (mock) | 高 | DD-102 |
| TST-044 | `AddLibraryUseCase::execute` | ClonerError::AuthenticationFailed → AddLibraryUseCaseError::Clone | Unit (mock) | 高 | DD-102 |
| TST-045 | `AddLibraryManualUseCase::execute` | unknown origin → UntrustedOrigin error | Unit (mock) | 高 | DD-103、REQ-011 |
| TST-046 | `ListLibrariesUseCase::execute` | staleness 情報付きで返す | Unit (mock) | 高 | DD-104 |
| TST-047 | `SyncLibraryUseCase::execute` | last_synced_sha == head → no-op | Unit (mock) | 高 | DD-105 |
| TST-048 | `SyncLibraryUseCase::execute` | 変更ファイルのみ再 index | Unit (mock) | 高 | DD-105 |
| TST-049 | `SyncLibraryUseCase::execute` | write 失敗 → UnitOfWork rollback | Unit (mock) | 高 | DD-105 |
| TST-050 | `SyncLibraryUseCase::execute` | POLYDOCS_OFFLINE=1 → OfflineModeActive | Unit (mock) | 中 | DD-105 |
| TST-051 | `ManageTrustUseCase::execute` | trust add → allowlist.yaml に追加 | Unit (mock) | 高 | DD-110、REQ-011 |
| TST-052 | `ValidatePresetsUseCase::execute` | invalid preset → ValidationFailed | Unit (mock) | 中 | DD-108 |
| TST-053 | `EvalRetrievalUseCase::execute` | 25 質問 × top1 hit rate 集計 | Unit (mock) | 中 | DD-109 |
| TST-054 | `ReadDocumentUseCase::execute` | doc_id で単一 chunk 取得 | Unit (mock) | 高 | DD-111 |
| TST-055 | `GetMetricsUseCase::execute` | 直近 24h の search count 集計 | Unit (mock) | 中 | DD-107 |

### 11.4 Infrastructure (Integration) テスト

| ID | テスト対象 | テスト内容 | 種別 | 優先度 | 関連設計 |
|---|---|---|---|---|---|
| TST-060 | `SqliteDocStore::upsert_library` | library upsert → list で取得できる | Integration | 高 | DD-111 |
| TST-061 | `SqliteDocStore::fts5_search` | BM25 順に結果が返る | Integration | 高 | DD-111 |
| TST-062 | `SqliteDocStore::fts5_search` | library フィルタが機能する | Integration | 高 | DD-111 |
| TST-063 | `SqliteVecStore::upsert` | embedding upsert → search で取得できる | Integration | 高 | DD-112 |
| TST-064 | `SqliteVecStore::search` | 最近傍ベクトルが上位に来る | Integration | 高 | DD-112 |
| TST-065 | `SqliteWriter::write_documents` | documents + documents_fts (trigger) + documents_vec が 1 tx で書かれる | Integration | 高 | DD-115 |
| TST-066 | `SqliteUnitOfWork::execute` | 正常系で COMMIT される | Integration | 高 | DD-114 |
| TST-067 | `SqliteUnitOfWork::execute` | エラー時に ROLLBACK される | Integration | 高 | DD-114 |
| TST-068 | `FTS5 trigger` | documents DELETE → documents_fts からも削除される | Integration | 高 | DB-TRG-002 |
| TST-069 | `SqliteDocStore::gc_blame_cache` | 古い commit_sha 行が削除される | Integration | 中 | DD-111、基本設計 §8.2 |
| TST-070 | `MdParser::parse` | heading / code block / plain text を抽出 | Integration | 高 | DD-120 |
| TST-071 | `AdocParser::parse` | asciidoctor binary 使用 (ignore annotation) | Integration | 中 | DD-123 |
| TST-072 | `RstParser::parse` | rst_parser crate でパース | Integration | 中 | DD-122 |
| TST-073 | `Git2Cloner::clone_sparse` | bare repo fixture から clone | Integration | 高 | DD-116 |
| TST-074 | `Git2GitClient::blame` | blame_lines が全行分返る | Integration | 高 | DD-117 |

### 11.5 Acceptance テスト (REQ trace)

| ID | 対応 REQ | テスト内容 | 種別 | 優先度 |
|---|---|---|---|---|
| TST-080 | REQ-005, REQ-NF-006 | top1 hit rate >= 95% (eval harness) | Eval | 高 |
| TST-081 | REQ-NF-001 | search p95 latency <= 100ms (FTS5 only) | Eval / Benchmark | 高 |
| TST-082 | REQ-NF-003 | index throughput >= 100 chunks/sec | Benchmark | 高 |
| TST-083 | REQ-009 | コードブロックが分断されない (chunking property test) | Unit / Proptest | 高 |
| TST-084 | REQ-011 | unknown origin → trust 確認 prompt が表示される | Unit (mock) | 高 |
| TST-085 | REQ-013 | stale chunk に staleness_band='stale' が付く | Unit | 高 |
| TST-086 | REQ-013 | outdated chunk に ⚠️ 警告が付く (staleness eval) | Eval | 中 |
| TST-087 | REQ-NF-011 | index 途中クラッシュ後に partial index が残らない (WAL rollback) | Integration | 高 |
| TST-088 | REQ-NF-012 | Embedder 失敗 → FTS5 only で search が継続する | Unit (mock) | 高 |

### 11.6 TST → REQ 逆引き表 (双方向トレーサビリティ)

全 REQ に対して最低 1 件の TST がカバーしていることを確認するための逆引き表。

| REQ ID | 対応 TST | カバー種別 |
|---|---|---|
| REQ-001 (add/remove) | TST-043, TST-044, TST-060 | Unit, Integration |
| REQ-002 (list) | TST-046, TST-060 | Unit, Integration |
| REQ-003 (sync) | TST-047, TST-048, TST-073 | Unit, Integration |
| REQ-004 (preset-validate) | TST-052 | Unit |
| REQ-005 (search quality) | TST-040, TST-041, TST-080 | Unit, Eval |
| REQ-006 (eval harness) | TST-053, TST-080 | Unit, Eval |
| REQ-007 (metrics) | TST-055 | Unit |
| REQ-008 (citation) | TST-061, TST-074 | Integration |
| REQ-009 (code block) | TST-029, TST-083 | Unit, Proptest |
| REQ-010 (setup) | — (v1 スコープ: CLI argument test で代替) | — |
| REQ-011 (trust) | TST-045, TST-051, TST-084 | Unit |
| REQ-012 (prometheus) | TST-055 (GetMetricsUseCase) | Unit |
| REQ-013 (staleness) | TST-020〜TST-024, TST-085, TST-086 | Unit, Eval |
| REQ-NF-001 (latency FTS5) | TST-081 | Benchmark/Eval |
| REQ-NF-003 (throughput) | TST-082 | Benchmark |
| REQ-NF-006 (top1 95%) | TST-080 | Eval |
| REQ-NF-011 (partial index) | TST-087 | Integration |
| REQ-NF-012 (degraded mode) | TST-088 | Unit |

### 11.7 Property-based テスト (論点 8)

| ID | テスト対象 | property | 種別 | 優先度 |
|---|---|---|---|---|
| TST-090 | `LibraryIdentifier::new` | 有効 kebab-case 入力は常に Ok | Proptest | 中 |
| TST-091 | `Embedding::new` | dim≠384 は常に Err | Proptest | 中 |
| TST-092 | RRF score | 上位 k 件のスコアが単調非増加 | Proptest | 中 |
| TST-093 | `ChunkingService::chunk` | 入力テキストの全単語が chunk 出力に含まれる | Proptest | 中 |
| TST-094 | `ChunkingService::chunk` | NUL 文字を含む入力が安全に処理される (Err or NUL 除外) | Proptest | 低 |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review CRITICAL 8 + HIGH 13 + MEDIUM 5 反映: [HIGH-6] eval 質問数を "5 library × 25 質問" → "5 library × 4 質問 + staleness 5 質問 = 計 25 質問" に統一 (§3.3 / §7.1)。[HIGH-12] mockall #[cfg_attr(test,...)] → #[cfg_attr(any(test, feature="mock"),...)] に変更、polydocs-core に [features] mock セクション追加、polydocs-preset dev-dependencies に features=["mock"] 指定方針追加。[MEDIUM-3] §11.6 TST → REQ 逆引き表 (全 REQ × TST カバー確認) 追加。[MEDIUM-6] UnitOfWork rollback テストの repos_outside 未定義変数を setup_test_uow_with_store() helper で解消。CI coverage gate を 80% に明確化 (Linux x86_64 のみ計測)。LLM-as-judge scoring を REQ-006 整合の 3 軸 0-5 scale に修正。TST-094 NUL 文字 proptest 追加。 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review HIGH 2 + MEDIUM 1 反映: [07 TST 残 HIGH-6] §2.2 表の「5 library × 25 質問」を「5 library × 4 質問 (= 20 質問) + REQ-013 staleness 検証用 古い API 5 質問 = 計 25 質問」に修正。§16.2 mermaid の「5 library × 25 質問」ラベルを「計 25 質問: 20 + staleness 5」に修正。「5 library × 25 質問」残存 0 確認。status: review (iter 3 reviewer 待ち) |
| 1.3.0 | 2026-05-25 | lihs | crate 命名統一に追従: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。ADR-001 v2.0.0 と整合。§1.2 テスト範囲を新 crate + 内部 mod に修正、§3.1/§3.2 対象 crate テーブル 更新、§5.1/§5.2 Cargo.toml comment + code comment を polydocs-domain / polydocs-use-case に修正、§5.2 trait 配置を polydocs-domain に、§6.1 test DB setup を polydocs-infrastructure に、§9.4 CI flow の「4 crate 集約」row を mermaid flow 内に追加。 |

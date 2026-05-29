# TODO.md — polydocs 実装計画

> 設計文書参照元: docs/01-requirements (v1.3.0) / docs/02-system-design (v1.3.0) / docs/03-detailed-design (v1.2.0) /
> docs/05-database-design (v1.2.0) / docs/07-test-specification (v1.2.0) / docs/08-infrastructure-design (v1.2.0) /
> docs/09-security-design (v1.2.0) / docs/11-adr (ADR-001〜003)

---

## v1 scope cut (合意済み)

1. **tree-sitter 関数シグネチャ抽出 (REQ-008 / SD-008)**: v1 は **Rust + TypeScript の 2 言語のみ**。残り 4 言語 (Python / JavaScript / Go / Haskell) は v1.1+ TODO に移動
2. **多形式 parser (REQ-001 / SD-001)**: v1 は **md / mdx / lhs の 3 形式のみ**。rst (rst_parser 0.4.2 + docutils subprocess) と adoc (asciidoctor Ruby subprocess) は v1.1+ TODO に移動 (subprocess fallback chain を v1 で抱えない)
3. **retrieval top1 hit rate (REQ-NF-006)**: v1 は **「FTS5 only 比 +5pt 以上」を目標**に格下げ。95% 達成主張は v1.1+ TODO へ (20 質問 eval では統計的に確証できないため)
4. **Prometheus 互換 metrics (REQ-NF-052)**: v1 は **JSON 出力のみ**。`--format prometheus` は v1.1+ TODO

---

## Phase 0: Bootstrap (Cargo workspace / CI / pkfire / 開発環境)

---

### TODO-000a: [spec sync] exit code 体系を use-case.md §9.2 に統一する

**タイトル**: api-spec §5.1 の exit code 表を use-case.md §9.2 (SoT) と整合させる

**Why**: [HIGH-1] use-case.md §9.2 と api-spec §5.1 で exit code 体系が割れている。use-case.md §9.2 を SoT として api-spec §5.1 を修正することで spec 間の矛盾を解消し、TODO-028 の実装者が正しい mapping を参照できるようにする。

**関連仕様書 ref**: use-case.md §9.2 (SoT) / api-spec §5.1 / TODO-028 DoD

**DoD**:
- api-spec §5.1 の exit code 表が use-case.md §9.2 の正確な mapping (`1=NotFound` / `2=Clone系(network/auth)` / `3=UntrustedOrigin` / `4=Offline` / `5=Internal/Transaction` / `64=ConfigError`) と一致すること
- api-spec §5.1 の旧表記 (`2=UserError` / `4=NetworkError` / `5=AuthError` / `64=ConfigError`) が削除されていること
- api-spec §4.2 (add) / §4.6 (sync) / §4.9 (preset-validate) / §4.10 (eval) / §4.11 (trust) / §4.12 (serve) / §4.13 (auth) の各 subcommand 終了コード記述も use-case.md §9.2 に整合すること (例: §4.6 L401「5=認証エラー」 → use-case.md §9.2 SoT では 5=Internal/Transaction のため修正要)

**依存 TODO**: なし

**見積感**: XS

---

### TODO-000b: [spec sync] rusqlite version を 0.39 に統一する

**タイトル**: database-design.md §8.3 / infrastructure-design.md §4.2 の rusqlite 0.31.0 表記を 0.39 に修正する

**Why**: [HIGH-8] system-design.md v1.3.0 では `rusqlite 0.39` が正として記載されているが、database-design.md §8.3 および infrastructure-design.md §4.2 には古い `0.31.0` 表記が残っている。実装者が混乱しないよう spec を揃える。

**関連仕様書 ref**: system-design.md §4.3 (rusqlite 0.39 — SoT) / database-design.md §8.3 / 08-infrastructure-design §4.2

**DoD**:
- database-design.md §8.3 および 08-infrastructure-design §4.2 の `rusqlite = "0.31.0"` が `rusqlite = "0.39"` に修正されていること
- system-design.md §4.3 と全 spec が `rusqlite 0.39` で一致していること

**依存 TODO**: なし

**見積感**: XS

---

### TODO-000c: [spec sync] REQ-NF-006 / REQ-005 受入基準を v1 scope cut と整合させる

**タイトル**: requirements-specification.md の REQ-NF-006 と REQ-005 受入基準を「v1=FTS5only 比 +5pt 以上 / v1.1+=top1 95%+McNemar 検定」の二段化に修正する

**Why**: [HIGH-B] requirements-specification.md REQ-NF-006 (L555) は「95% 以上 (+10pt 改善)」、REQ-005 受入基準 (L440) は「(v1 必須) +10pt 以上の点推定改善 (95% 以上)」のまま。v1 scope cut #3 (L13) で FTS5only 比 +5pt 以上に格下げ合意済みにもかかわらず、REQ を読んだ実装者が「v1 で 95% 必須」と誤解する矛盾が残っている。api-spec §4.10 の eval exit code 閾値 (L460: `0=top1_hit_rate ≥ 0.95`) も v1 scope cut と連動して修正が必要。

**関連仕様書 ref**: requirements-specification.md REQ-NF-006 (L555) / REQ-005 受入基準 (L440) / TODO.md v1 scope cut #3 (L13) / api-spec §4.10 (L460)

**DoD**:
- requirements-specification.md REQ-NF-006 が「v1: FTS5only 比 +5pt 以上 (点推定) / v1.1+: 95% 以上 + McNemar 統計検定 p < 0.05」に修正されていること
- requirements-specification.md REQ-005 受入基準 (L440) が「v1 必須: FTS5only 比 +5pt 以上 / v1.1+ 必須: top1 hit rate 95% 以上 + McNemar 検定」に修正されていること
- api-spec §4.10 の eval 終了コード記述 (L460) が「v1: FTS5only baseline 比 +5pt 以上で exit 0 / v1.1+: top1_hit_rate ≥ 0.95 で exit 0」の動的判定に修正されていること

**依存 TODO**: なし

**見積感**: XS

---

### TODO-000d: [spec sync] system-design.md §4.2 / §6.1 を 11 subcommand + 4 エディタに同期する

**タイトル**: system-design.md §4.2 (polydocs-cli 説明) と §6.1 (CLI コマンド一覧 + setup --editor 値域) を api-spec・TODO-027/028 と整合させる

**Why**: [HIGH-C] system-design.md §6.1 (L265) の `--editor {claude-code|cursor|cline}` で codex が欠落している (api-spec §4.7 は 4 エディタに更新済、TODO-027 は 4 エディタ要求)。system-design.md §6.1 (L256-270) と §4.2 (L176) が 10 subcommand のまま `polydocs auth` が未追加 (api-spec §1 は「11 + serve」、TODO-028 は 11 subcommand 要求)。さらに §6.1 L264 の `polydocs sync --schedule` を `--experimental-schedule` (Experimental 宣言付き) に修正する必要がある (TODO-025 と整合)。

**関連仕様書 ref**: system-design.md §4.2 (L176) / §6.1 (L256-270, L264, L265) / api-spec §1 (11 subcommand + serve) / api-spec §4.6 (--experimental-schedule) / api-spec §4.7 (4 エディタ: claude-code/cursor/cline/codex) / TODO-025 DoD / TODO-027 DoD / TODO-028 DoD

**DoD**:
- system-design.md §4.2 (polydocs-cli 説明) が「11 subcommand + serve」に修正されていること (`auth` 追加)
- system-design.md §6.1 の CLI コマンド一覧に `polydocs auth login/logout/status` が追加されていること
- system-design.md §6.1 の `setup --editor` 値域が `{claude-code|cursor|cline|codex}` (4 エディタ) に修正されていること
- system-design.md §6.1 L264 の `polydocs sync --schedule '<crontab>'` が `polydocs sync --experimental-schedule '<crontab>'` (Experimental 宣言付きコメント) に修正されていること

**依存 TODO**: なし

**見積感**: XS

---

### TODO-000e: [spec sync] api-spec §5.2 の MCP error code mapping を use-case.md §9.2 SoT に整合させる

**タイトル**: api-spec §5.2 の MCP error code 1003〜1005 の意味を use-case.md §9.2 variant 名ベースに再採番・修正する

**Why**: [HIGH-E] api-spec §5.2 (L528-532) と use-case.md §9.2 の MCP error code mapping が乱立している。api-spec §5.2 では `1003=Network / 1004=Auth / 1005=Config` だが、use-case.md §9.2 では `UntrustedOrigin → PERMISSION_DENIED` / `OfflineModeActive → OFFLINE_MODE` / `EmbeddingUnavailable → DEGRADED` となっており、意味的に異なる。use-case.md §9.2 を SoT として api-spec §5.2 を修正することで実装者の混乱を防ぐ。

**関連仕様書 ref**: api-spec §5.2 (L528-532) / use-case.md §9.2 変換テーブル (SoT) / TODO-030 DoD

**DoD**:
- api-spec §5.2 の MCP error code 表が use-case.md §9.2 SoT ベースの以下の mapping に修正されていること:
  - `1001` = RESOURCE_NOT_FOUND (LibraryNotFound / DocumentNotFound)
  - `1002` = RESOURCE_NOT_FOUND (DocumentNotFound 専用に分離 — 現行維持)
  - `1003` = PERMISSION_DENIED (UntrustedOrigin) ← 旧: Network
  - `1004` = EXTERNAL_ERROR (Clone::AuthenticationFailed / Clone::NotFound) ← 旧: Auth
  - `1005` = OFFLINE_MODE (OfflineModeActive) ← 旧: Config
- api-spec §5.2 から旧 `1003=Network / 1004=Auth / 1005=Config` の意味定義が削除されていること
- DEGRADED / INTERNAL_ERROR / ALREADY_EXISTS の variant も §5.2 に補記されていること

**依存 TODO**: なし

**見積感**: XS

---

### TODO-001: Cargo workspace 初期セットアップ

**タイトル**: 8 crate Rust workspace の骨格を作成し開発環境を整備する

**Why**: 実装の出発点となる workspace 構造なしには何も実装できない。8 crate の依存方向 (Infrastructure → Domain 一方向) を Cargo.toml で正しく定義することで、ADR-001 (DIP) の機械的な強制を workspace 構成レベルで実現する。

**関連仕様書 ref**: SD-001〜SD-013 (§4.2 crate 一覧) / ADR-001 §決定 / REQ-NF-040 (Rust 1.75+, Edition 2021)

**DoD**:
- `workspace/Cargo.toml` に 8 crate (`polydocs-core` / `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git` / `polydocs-cli` / `polydocs-mcp` / `polydocs-preset`) が列挙されていること
- `rust-toolchain.toml` が Rust 1.75 以上を指定していること
- `cargo build --workspace` が通ること (全 crate が空でも `lib.rs` または `main.rs` を持つ)
- `grep '^polydocs-' crates/polydocs-core/Cargo.toml` が空行のみを返すこと (DIP チェック CI)
- `polydocs-core/Cargo.toml` に `[features] mock = ["dep:mockall"]` が定義されていること (test-spec §5.1)
- `polydocs-preset/Cargo.toml` の `[dev-dependencies]` に `polydocs-core = { path = "../polydocs-core", features = ["mock"] }` が追加されていること (test-spec §5.1)

**依存 TODO**: なし

**見積感**: S

---

### TODO-002: pkfire (Taskfile.pkl) セットアップ

**タイトル**: pkfire で開発タスク (fmt / lint / test / build / eval) を管理する

**Why**: CLAUDE.md の指針に従い pkfire を第一候補とする。開発者が `pkf run test` 一発でフォーマット・lint・テストを通せる環境を整備することで、pre-commit verification (git-workflow.md §Pre-Commit Verification) の摩擦をゼロにする。

**関連仕様書 ref**: CLAUDE.md §ツール / REQ-NF-040 (cargo fmt / clippy / test)

**DoD**:
- `Taskfile.pkl` に `fmt` / `lint` / `test` / `build` / `eval` タスクが定義されていること
- `pkf run lint` が `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings` を実行すること
- `pkf run test` が `cargo test --all` を実行すること

**依存 TODO**: TODO-001

**見積感**: S

---

### TODO-003: GitHub Actions PR CI matrix 初期構成

**タイトル**: PR CI (5 platform × stable) と nightly cron (fmt / clippy / test / coverage gate 80%) を設定する

**Why**: コントリビューターが安心して PR を送れる CI 環境を早期に整備することで、その後の TDD サイクルが CI で常に保護された状態で進む。coverage gate 80% は TST-020〜TST-022 の受入条件。

**関連仕様書 ref**: 08-infrastructure-design §3.1 INF-001 / REQ-NF-040 / REQ-NF-042 (macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64) / TST §2.2

**DoD**:
- `.github/workflows/ci.yml` が macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64 の 5 matrix で `cargo test --all` を実行すること
- `cargo-llvm-cov` による coverage が 80% 未満の場合に PR が block されること
- `cargo fmt --all --check` と `cargo clippy --all-targets -- -D warnings` が CI で実行されること
- `grep '^polydocs-' crates/polydocs-core/Cargo.toml` DIP チェックが CI に含まれること

**依存 TODO**: TODO-001 / TODO-002

**見積感**: M

---

### TODO-004: SQLite DB ファイルパス解決とマイグレーション基盤

**タイトル**: XDG Base Directory 準拠の DB パス解決と rusqlite_migration による schema versioning を実装する

**Why**: 全 infrastructure crate が SQLite を利用するため、DB 接続・PRAGMA 設定・migration を最初に共通基盤として確立する必要がある。後から変えると DAL 全体に影響する。

**関連仕様書 ref**: DB-設計書 §2.1 (XDG_DATA_HOME/polydocs/polydocs.db) / §2.3 (パス決定ロジック) / §8 (PRAGMA: WAL + NORMAL + busy_timeout=5000 + foreign_keys=ON) / §9 (rusqlite_migration) / ADR-003

**DoD**:
- `$POLYDOCS_DB_PATH` → `$XDG_DATA_HOME/polydocs/polydocs.db` → `~/.local/share/polydocs/polydocs.db` の優先順でパス決定されること
- `rusqlite_migration` による schema_version 管理 (migration 1: 全 6 テーブル DDL) が実行されること
- `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;` が接続時に設定されること
- `cargo test` の DB テストが `tempfile::tempdir()` で isolated DB を使い、並列実行できること

**依存 TODO**: TODO-001

**見積感**: M

---

## Phase 1: Domain Foundation (polydocs-core: Entity / VO / Trait / Domain 内 impl)

---

### TODO-005: 値オブジェクト (Value Object) 全件実装 + ユニットテスト

**タイトル**: `polydocs-core` の 14 値オブジェクト (DD-020〜DD-033) を smart constructor + バリデーションルール付きで実装する

**Why**: 値オブジェクトは Domain 層の不変条件を型で表現する最初の砦。これがなければ Entity・ドメインサービス・trait のいずれも実装できない。illegal state unrepresentable (Partial DMMF) を型レベルで保証する。

**関連仕様書 ref**: domain.md §6 値オブジェクト (DD-020〜DD-033) / ADR-001 / ADR-002 / REQ-009 (ChunkContent 不変条件) / REQ-005 (Embedding dim=384 不変)

**DoD**:
- `LibraryIdentifier` (`^[a-z][a-z0-9-]*$`)、`LibraryName` (1-100 文字)、`DocsPath` (path traversal 禁止)、`BaseUrl` (`https://` 始まり)、`CommitSha` (7-64 hex)、`ChunkContent` (非空、最大 65536 バイト)、`Title` (最大 512 文字、空許容)、`Url`、`FunctionSignature`、`Embedding` (dim=384 不変)、`StalenessBand` enum、`PresetIdentifier`、`DocumentIdentifier`、`StalenessThresholds` の全 14 VO が実装されること
- 各 VO の `ValidationError` (InvalidFormat / OutOfRange / EmptyValue) が返ること
- `cargo test` ユニットテストが全 VO の正常系・異常系をカバーし、80%+ coverage を達成すること
- proptest TST-090: `LibraryIdentifier::new` に有効な kebab-case 入力を与えると常に `Ok` を返すことを proptest で検証すること (test-spec §8.1 TST-090)

**依存 TODO**: TODO-001

**見積感**: M

---

### TODO-006: Entity 実装 (Library / Document / Chunk / BlameEntry / Preset)

**タイトル**: 4 集約根と Chunk 子エンティティの Rust struct を定義し不変条件を整備する

**Why**: Entity は Domain 層の中心的なデータ構造。Use Case・ドメインサービス・Infrastructure の全レイヤーがこれを参照する。早期に確定することで後工程の型エラーを防ぐ。

**関連仕様書 ref**: domain.md §4 集約設計 (AGG-001〜AGG-004) / §5 エンティティ (DD-010〜DD-014) / §5.1 Rust 定義

**DoD**:
- `Library` (AGG-001) / `Document` (AGG-002) / `Chunk` (AGG-002 子) / `BlameEntry` (AGG-003) / `Preset` (AGG-004) の Rust struct が実装されること
- Entity は infallible `new` (smart constructor は Value Object のみ)
- `Library::update_synced_sha` メソッドが実装されること
- CLAUDE.md のフィールド命名規則 (`identifier` / 他 entity 参照は entity 名のみ) に従うこと
- `cargo test` でユニットテストが通ること

**依存 TODO**: TODO-005

**見積感**: S

---

### TODO-007: Domain trait ポート全件定義 (polydocs-core/src/domain/port)

**タイトル**: `polydocs-core` に 11 trait (DD-050〜DD-060) と per-trait error enum を定義する

**Why**: ADR-001 の Interface Ownership Rule に従い、全 trait は Domain が所有する必要がある。これが存在しないと Infrastructure crate が impl 先を持てず、DIP の恩恵 (mock DI によるテスト容易性・backend 差し替え) が得られない。

**関連仕様書 ref**: domain.md §9 trait 定義 (DD-050〜DD-060) / ADR-001 / ADR-003 (VectorStore trait 隠蔽)

**DoD**:
- `VectorStore` (DD-050) / `DocStore` (DD-051) / `Cloner` (DD-052) / `Parser` / `ParserRegistry` (DD-053/054) / `Chunker` (DD-055) / `Embedder` (DD-056) / `Writer` (DD-057) / `GitClient` (DD-058) / `PresetRegistry` (DD-059) / `UnitOfWork` (DD-060) の 11 trait が `polydocs-core/src/domain/port/mod.rs` に定義されること
- 各 trait に `thiserror 2.0` を用いた per-trait error enum (VectorStoreError / DocStoreError / ClonerError 等) が定義されること
- `UnitOfWork` は GAT (`type Repositories<'a>`) + HRTB (`for<'a>`) を使用した定義であること
- `polydocs-core/Cargo.toml` に他の `polydocs-*` crate が含まれていないこと (DIP check)
- 全 11 trait に `#[cfg_attr(any(test, feature = "mock"), mockall::automock)]` 注釈が付与されていること (test-spec §5.1 / §5.3)
- `cargo build -p polydocs-core` が通ること

**依存 TODO**: TODO-006

**見積感**: M

---

### TODO-008: StalenessCalculator 実装 (Domain 内 impl — ADR-002)

**タイトル**: `StalenessCalculator` の純粋ロジック実装と時刻 DI による unit test を作成する

**Why**: ADR-002 の Domain 内 impl 例外 4 条件 (外部 IO 無し / 外部 crate 依存無し / stateless+deterministic / 200 行以下) を全て満たす。staleness 情報は REQ-013 の Must 要件であり、`search` response の全 chunk に付与される。時刻を DI で受け取る設計にすることで固定時刻テストが可能。

**関連仕様書 ref**: domain.md §7.2 StalenessCalculator / SD-013 / REQ-013 / ADR-002 / system-design.md §10.8 (staleness テスト方針: chrono::Utc::now を DI)

**DoD**:
- `StalenessCalculator::calculate(document, now, thresholds, library_last_synced_sha, origin_head_sha, commits_behind_count) -> StalenessInfo` が実装されること
- `StalenessBand` の閾値: fresh < 30d / recent 30-180d / stale 180-365d / outdated > 365d (StalenessThresholds のデフォルト値)
- `is_latest = library_last_synced_sha == origin_head_sha` の判定ロジックが正確であること
- `commits_behind = 0` when `is_latest = true`
- `commits_behind_count` は `SearchUseCase` が `GitClient::log_commits_behind` から取得して `StalenessCalculator` に注入すること (LOW-2)
- `now` を固定値で注入したユニットテストが各 `StalenessBand` 境界値 (29d/30d/179d/180d/364d/365d/366d) を網羅すること

**依存 TODO**: TODO-006 / TODO-007

**見積感**: S

---

### TODO-009: ChunkingService 実装 (Domain 内 impl — ADR-002)

**タイトル**: heading-first + token cap 512 + code block intact chunking の純粋ロジック実装

**Why**: REQ-009 の Must 要件。コードブロックを chunk 境界で分断しない (fenced code block の開始・終了タグが同一 chunk 内に収まる) ことは retrieval 品質に直結する。library-docs の弱点を解消する中核ロジック。ADR-002 の 4 条件を満たすため Domain 内 impl。

**関連仕様書 ref**: domain.md §7.3 ChunkingService / SD-009 (hybrid chunking: heading-first + token cap 512 + code block boundary preserve) / REQ-009 / ADR-002 / DD-073 (CodeBlockIntactPolicy)

**DoD**:
- `ChunkingService::chunk(content: &str, base_line: u32) -> Result<Vec<Chunk>, ChunkerError>` が実装されること
- token cap が **512** であること (SD-009 の値をそのまま使用)
- 全 chunk で ` ``` ` fenced code block の開始タグと終了タグの対が同一 chunk 内に収まること
- コードブロック途中での切断が発生しないことをプロパティベーステスト (proptest または自前の境界値テスト) で検証すること
- proptest TST-093: 入力テキストの全単語が chunk 出力に含まれること (test-spec §8.1 TST-093)
- proptest TST-094: NUL 文字を含む入力が安全に処理されること (Err を返すか NUL を除外すること) (test-spec §8.1 TST-094)
- `cargo test` で unit test が通ること

**依存 TODO**: TODO-007

**見積感**: M

---

### TODO-010: HybridSearchService 実装 (polydocs-core ドメインサービス)

**タイトル**: FTS5 BM25 + Vector RRF の統合 search ロジックを Domain Service として実装する

**Why**: REQ-005 の中核。RRF の計算ロジック自体は純粋関数だが、DocStore / VectorStore / Embedder trait を呼び出す非同期コードのため、ドメインサービスとして Domain 内に置きつつ trait 越しに Infrastructure を呼ぶ設計。v1 scope cut の +5pt 目標を達成するための根幹。

**関連仕様書 ref**: domain.md §7.1 HybridSearchService / SD-005 (RRF 計算式: α=1.0/β=1.0/k=60 デフォルト) / REQ-005 / ADR-001

**DoD**:
- `HybridSearchService::search(query, library?, limit, mode) -> Result<Vec<ScoredDocument>, HybridSearchError>` が実装されること
- RRF 計算式: `score = α / (k + rank + 1) + β / (k + rank + 1)` で デフォルト α=1.0 / β=1.0 / k=60.0
- `SearchMode::Hybrid` / `Keyword` / `Semantic` の 3 モードが実装されること
- `Hybrid` モードで FTS5 と Vector 検索が `tokio::join!` で並行実行されること
- mock `DocStore` / `VectorStore` / `Embedder` を DI したユニットテストで RRF fuse ロジックが検証されること
- proptest TST-092: 上位 k 件の RRF score が単調非増加であることを proptest で検証すること (test-spec §8.1 TST-092)

**依存 TODO**: TODO-007 / TODO-008

**見積感**: M

---

## Phase 2: Infrastructure

### Phase 2a: polydocs-dal (SqliteDocStore / SqliteVecStore / Writer / UnitOfWork)

---

### TODO-011: SQLite 6 テーブル DDL とトリガー実装

**タイトル**: `polydocs-dal` に 6 テーブルの DDL・INDEX・FTS5 トリガーを rusqlite_migration で実装する

**Why**: 全 DAL impl の土台。DDL が確定していないと SqliteDocStore / SqliteVecStore の実装が始められない。FTS5 external content table + trigger による `documents` と `documents_fts` の自動同期はデータ整合性の要。

**関連仕様書 ref**: DB-設計書 §3〜§6 (6 テーブル DDL) / SD-005 §8 (INDEX 設計) / system-design.md §8 (FTS5 trigger 定義) / ADR-003 (sqlite-vec =0.1.10-alpha.4 厳格 pin)

**DoD**:
- `libraries` / `documents` / `documents_fts` / `documents_vec` / `blame_cache` / `metrics_events` の 6 テーブル DDL が `rusqlite_migration` **V001** migration として実装されること
- **V002** migration (`V002__metrics_event_type_expand.sql`): `metrics_events.event_type` に `auth` / `trust` 値を追加 (SEC-003 / database-design.md §9.3)
- 各テーブルが STRICT table として定義されていること
- `documents` の `UNIQUE(library, path, chunk_index)` 制約と `INDEX(library)` が定義されること
- `documents_ai` / `documents_au` / `documents_ad` の 3 trigger が documents_fts を自動同期すること
- `blame_cache` の PK が `(library, file_path, commit_sha)` の複合 PK であること
- `metrics_events` に `INDEX(timestamp)` が定義されること
- sqlite-vec `=0.1.10-alpha.4` が `polydocs-dal/Cargo.toml` で厳格 pin されていること
- `rusqlite = "0.39"` (`bundled` feature) が `polydocs-dal/Cargo.toml` で明示 pin されていること (HIGH-8 / system-design.md §4.3 SoT)
- `cargo test` の統合テストで tempfile DB に対して全テーブルが正常作成されること

**依存 TODO**: TODO-004

**見積感**: M

---

### TODO-012: SqliteDocStore 実装 (`DocStore` trait impl)

**タイトル**: `polydocs-dal` に `DocStore` trait の SQLite 実装 `SqliteDocStore` を作成する

**Why**: `SearchUseCase` / `AddLibraryUseCase` / `SyncLibraryUseCase` など全主要 Use Case が `DocStore` に依存する。FTS5 BM25 検索の実装と `DocStoreError::Fts5SyntaxError` ハンドリングは REQ-NF-030 (CLI エラー透過防止) の前提。

**関連仕様書 ref**: domain.md §9.2 `DocStore` trait (DD-051) / infrastructure.md §3 `SqliteDocStore` / DB-設計書 §3〜§6 / SD-005 (FTS5 BM25)

**DoD**:
- `upsert_document` / `fts5_search` / `fetch_documents` / `delete_by_path` / `get_library` / `upsert_library` / `list_libraries` / `delete_library` / `get_blame_entry` / `upsert_blame_entry` / `gc_blame_cache` の全メソッドが実装されること
- `fts5_search` が記号含む query (例: `Bun.serve`、`:>`) で `Fts5SyntaxError` を返し、呼び出し元 (SearchUseCase) が tokenize して再試行できること
- `cargo test` の統合テストで tempfile DB を用いた全メソッドの正常系・異常系が通ること

**依存 TODO**: TODO-011

**見積感**: L

---

### TODO-013: SqliteVecStore 実装 (`VectorStore` trait impl)

**タイトル**: `polydocs-dal` に `VectorStore` trait の sqlite-vec 実装 `SqliteVecStore` を作成する

**Why**: Hybrid 検索の vector 側を担う。sqlite-vec は alpha pin (=0.1.10-alpha.4) で API 変更リスクがあるため (ADR-003)、DAL trait で完全に隠蔽して Application / Domain コードから concrete 依存を排除する設計が必須。

**関連仕様書 ref**: domain.md §9.2 `VectorStore` trait (DD-050) / ADR-003 / SD-005 / system-design.md §4.4 DAL 抽象レイヤー / system-design.md §8 (documents_vec の Writer stage 明示書き込み方針)

**DoD**:
- `upsert` / `search` / `delete` / `delete_by_library` の全メソッドが実装されること
- sqlite-vec が利用不可な環境で `VectorStoreError::Unavailable` が返ること
- `polydocs serve` 起動時に `CREATE VIRTUAL TABLE _vec_health_check USING vec0(val FLOAT[1])` で sqlite-vec availability を health check すること
- dim mismatch 時に `VectorStoreError::DimensionMismatch` が返ること
- `cargo test` の統合テストで tempfile DB を用いた vector upsert / search が通ること

**依存 TODO**: TODO-011

**見積感**: M

---

### TODO-014: SqliteWriter 実装 (`Writer` trait impl) と UoW 統合

**タイトル**: `Writer` trait の `SqliteWriter` と `UnitOfWork` trait の `SqliteUnitOfWork` を実装する

**Why**: AddLibrary / SyncLibrary の indexing pipeline の最終ステージ。`write_documents` が documents / documents_fts (trigger 経由) / documents_vec を 1 transaction にまとめる責務を持つ。`UnitOfWork` は Use Case がトランザクション境界を管理する抽象 (use-case.md §6.1)。

**関連仕様書 ref**: domain.md §9.2 `Writer` (DD-057) / `UnitOfWork` (DD-060) / use-case.md §6 トランザクション境界 / infrastructure.md §5 / system-design.md §8 (FTS5/sqlite-vec 同期戦略) / REQ-NF-011 (crash 時ロールバック保証)

**DoD**:
- `SqliteWriter::write_documents` が `documents` / `documents_fts` (trigger 経由) / `documents_vec` への書き込みを 1 DEFERRED transaction にまとめること
- `documents_fts` への直接 INSERT は禁止。FTS5 trigger (`documents_ai` / `documents_au` / `documents_ad`) 経由のみで同期すること (database-design.md §6.3 / system-design.md §8)
- `SqliteWriter::delete_documents_by_path` が実装されること
- `SqliteUnitOfWork::execute` が GAT + HRTB の `UnitOfWork` trait を impl し、内部エラー時に ROLLBACK されること
- `cargo test` の統合テストで transaction rollback シナリオが検証されること

**依存 TODO**: TODO-012 / TODO-013

**見積感**: M

---

### Phase 2b: polydocs-git (Git2Cloner / blame amortize cache)

---

### TODO-015: Git2Cloner 実装 (`Cloner` trait impl — sparse checkout)

**タイトル**: `polydocs-git` に git2 を用いた sparse checkout と HEAD SHA 取得・diff paths を実装する

**Why**: REQ-003 (自動同期) の核。sparse checkout で docs_path 配下のみを取得することで大規模リポジトリのクローンコストを最小化する。`diff_paths` は diff index (REQ-NF-005: full rebuild の 20% 以下) を可能にする。

**関連仕様書 ref**: domain.md §9.2 `Cloner` trait (DD-052) / SD-003 / REQ-003 / infrastructure.md §3 `Git2Cloner` / REQ-NF-005

**DoD**:
- `clone_sparse(repo_url, branch, docs_path, dest)` が git2 で sparse checkout を実行すること
- `fetch_head_sha(repo_url, branch)` が `git ls-remote origin <branch>` 相当の HEAD SHA を返すこと
- `diff_paths(repo_path, from_sha, to_sha, docs_path)` が `git log --oneline <from>..<to> -- <docs_path>` の変更ファイル一覧を返すこと
- `GITHUB_TOKEN` 環境変数からの認証が機能すること
- acl.md §6.1 に従い clone 操作に 60 秒 timeout を設定し、acl.md §6.2 に従い network/timeout 系エラーに対して exponential backoff retry (base 1s: 1→2→4s、max 3 回) を実装すること (MEDIUM-6)
- `cargo test` の統合テストで local bare repo を用いた clone / diff が動作すること

**依存 TODO**: TODO-007

**見積感**: L

---

### TODO-016: Git2GitClient 実装 (blame amortize cache — `GitClient` trait impl)

**タイトル**: file 単位 `git blame --porcelain` の amortize キャッシュ実装 (DB 永続 + in-memory LRU)

**Why**: REQ-013 (ドキュメント鮮度の可視化) の基盤。chunk 単位で blame を呼ぶ naive 実装は REQ-NF-003 (100 chunks/sec) を満たせないため、file 単位 1 回実行・全行キャッシュの amortize 実装が必須 (DD-072 BlameAmortizePolicy)。blame_cache GC も sync 完了時に実行する。

**関連仕様書 ref**: domain.md §9.2 `GitClient` trait (DD-058) / SD-013 (blame amortize 設計) / REQ-013 受入基準 / REQ-NF-003 / DB-設計書 §8.2 blame_cache 設計 / system-design.md §8.2 (in-memory LRU 1000 file / blame timeout 10 秒 / GC 戦略) / DD-072

**DoD**:
- `GitClient::blame(repo_path, library, file_path)` が file 単位で `git blame --porcelain` を 1 回実行し `BlameEntry` を返すこと
- blame 結果が `blame_cache` table に永続保存されること
- in-memory LRU キャッシュ (lru 0.18 crate、容量 **1000 file**) でキャッシュヒット時は DB / git アクセスをスキップすること
- blame timeout が **10 秒** (file あたり) で、timeout 時は git log fallback + `metrics_events` に `fallback` 記録されること (acl.md §6.1 / §6.2)
- `log_commits_behind(repo_path, from_sha, to_sha, docs_path)` が docs_path path-filtered commit 数を返すこと (MEDIUM-6)
- `cargo test` の統合テストで local repo を用いた blame + GC が動作すること

**依存 TODO**: TODO-012 / TODO-015

**見積感**: L

---

### Phase 2c: polydocs-parsers (md / mdx / lhs のみ — rst/adoc は v1.1+)

---

### TODO-017: MdParser 実装 (`Parser` trait impl — pulldown-cmark)

**タイトル**: `polydocs-parsers` に pulldown-cmark 0.13.4 を用いた `.md` パーサーを実装する

**Why**: `.md` は最も多く使われるドキュメント形式。library-docs が既に対応しているが、polydocs は ParsedDocument DTO (title / headings / plain_text / code_blocks + line_start/end) を返す独自設計で実装する。REQ-001 の md 対応 Must 要件。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait (DD-053) / `ParsedDocument` DTO / SD-001 / REQ-001 / system-design.md §4.3 (pulldown-cmark 0.13.4)

**DoD**:
- `MdParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- `ParsedDocument` に title / headings / plain_text / code_blocks (language / content / line_start / line_end) が抽出されること
- `.md` サンプルファイル 10 件以上でタイトル・本文・コードブロック位置が正確に抽出されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-007

**見積感**: M

---

### TODO-018: MdxParser 実装 (`Parser` trait impl — mdxjs 1.0.4)

**タイトル**: `polydocs-parsers` に mdxjs 1.0.4 を用いた `.mdx` パーサーを実装する

**Why**: Next.js / React 等のモダンなライブラリが `.mdx` を採用している。mdxjs は Rust native MDX サポートの唯一の選択肢 (基本設計書 §4.3)。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait / SD-001 / REQ-001 / system-design.md §4.3 (mdxjs 1.0.4)

**DoD**:
- `MdxParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- JSX 構文を含む `.mdx` ファイルでも title / plain_text / code_blocks が抽出されること
- `.mdx` サンプルファイル 10 件以上で正常 parse されること

**依存 TODO**: TODO-017

**見積感**: M

---

### TODO-019: LhsParser 実装 (`Parser` trait impl — 自作 Bird-track + LaTeX scanner)

**タイトル**: `polydocs-parsers` に Literate Haskell の Bird-track (`> ` 行) と LaTeX (`\begin{code}`) 両形式をサポートする `.lhs` パーサーを実装する

**Why**: Haskell エコシステム (servant / Yesod / persistent docs) は `.lhs` が多用される。library-docs が対応不可で gap を起こしていた形式。v1 scope に含まれる 3 形式のうちの 1 つ。

**関連仕様書 ref**: domain.md §9.2 `Parser` trait / SD-001 / REQ-001 (Bird-track + LaTeX 両形式) / system-design.md §4.3 (LHS parser: 自作)

**DoD**:
- `LhsParser::parse(content, path) -> Result<ParsedDocument, ParserError>` が実装されること
- Bird-track 形式 (`> ` 行) と LaTeX 形式 (`\begin{code}` 〜 `\end{code}`) の両方のコードブロックが抽出されること
- 散文部分が plain_text として、コードブロックが code_blocks として分離されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-017

**見積感**: M

---

### TODO-020: DefaultParserRegistry 実装 (拡張子 dispatch)

**タイトル**: 拡張子で適切な Parser を dispatch する `ParserRegistry` 実装を作成する

**Why**: 5-stage pipeline の Parser ステージが `ParserRegistry::get_parser(extension)` を呼んで形式ごとのパーサーを取得する。未対応拡張子は skip してログ記録し、エラーで停止しない (REQ-001 受入基準) 動作が必要。

**関連仕様書 ref**: domain.md §9.2 `ParserRegistry` trait (DD-054) / SD-001 / REQ-001

**DoD**:
- `DefaultParserRegistry` が md / mdx / lhs の 3 形式に対して適切な Parser を返すこと
- 未対応拡張子で `None` を返し、呼び出し元が skip してログ記録できること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-017 / TODO-018 / TODO-019

**見積感**: S

---

### Phase 2d: polydocs-embed (CandleEmbedder / HuggingFace DL)

---

### TODO-021: CandleEmbedder 実装 (all-MiniLM-L6-v2、384 dim)

**タイトル**: `polydocs-embed` に candle-core 0.10.2 + tokenizers 0.23.1 を用いた all-MiniLM-L6-v2 推論を実装する

**Why**: REQ-005 の vector 検索側。all-MiniLM-L6-v2 は 384 dim / ~80MB / Apache-2.0 ライセンスで、accuracy・軽量性のバランスが最適 (基本設計書 §4.3 設計判断 #3)。`embed_batch` 利用で AddLibrary / SyncLibrary の chunking 後に一括 embed することで N 回推論を削減する。

**関連仕様書 ref**: domain.md §9.2 `Embedder` trait (DD-056) / infrastructure.md §3 `CandleEmbedder` / SD-005 / REQ-005 / system-design.md §4.3 (candle-core 0.10.2, tokenizers 0.23.1, all-MiniLM-L6-v2 ~80MB) / use-case.md §10.3 (embed_batch 利用) / DD-074 (EmbeddingDimInvariantPolicy)

**DoD**:
- `CandleEmbedder::embed(text) -> Result<Embedding, EmbedderError>` と `embed_batch` が実装されること
- 出力の `Embedding` が dim=384 の不変条件を満たすこと (DD-074)
- proptest TST-091: `Embedding::new` に dim≠384 のベクタを渡すと常に `Err` を返すことを proptest で検証すること (test-spec §8.1 TST-091)
- `--no-embed` / `POLYDOCS_OFFLINE=1` 時に `EmbedderError::Unavailable` が返り、FTS5 only で継続できること
- model file が XDG_DATA_HOME 準拠のパス (`$XDG_DATA_HOME/polydocs/models/`) に配置されること (infrastructure.md §7.3 設計判断 #10)
- embedding model ロード失敗時に `EmbedderError::ModelNotFound` が返ること

**依存 TODO**: TODO-007

**見積感**: L

---

### TODO-022: HuggingFace モデルダウンロード実装

**タイトル**: all-MiniLM-L6-v2 の初回ダウンロード・キャッシュ機構を実装する

**Why**: `--offline` フラグや制限環境での動作保証のために、モデルが既にローカルに存在する場合はダウンロードをスキップする仕組みが必要。RISK-002 (initial download ~80MB が CI / 制限環境で問題になる) の mitigation。

**関連仕様書 ref**: infrastructure.md §3 `HuggingFaceModelDownloader` / SD-010 / system-design.md §10.1 (all-MiniLM-L6-v2 ~80MB 初回ロード) / RISK-002

**DoD**:
- 初回 `polydocs add` または `polydocs serve` 時に all-MiniLM-L6-v2 が HuggingFace から自動ダウンロードされること
- キャッシュ済みの場合はダウンロードをスキップすること
- `POLYDOCS_OFFLINE=1` 時にダウンロードを試みないこと (EmbedderError::Unavailable)

**依存 TODO**: TODO-021

**見積感**: M

---

## Phase 3: Application (polydocs-preset — 10 use case + DTO)

---

### TODO-023: YamlPresetRegistry 実装 + preset YAML schema 初期セット

**タイトル**: `polydocs-preset` に serde_yaml_ng 0.10 + validator 0.20 を用いた preset YAML ローダーと初期 preset (nextjs / react 等) を実装する

**Why**: `polydocs add <library-name>` の礎。preset が存在しないと AddLibraryUseCase がテストできない。prisma preset の path 陳腐化 (評価で発見した bug) の再発防止として validator による必須フィールド検証が必要。

**関連仕様書 ref**: domain.md §9.2 `PresetRegistry` trait (DD-059) / SD-004 / REQ-004 / system-design.md §4.3 (serde_yaml_ng 0.10, validator 0.20)

**DoD**:
- `YamlPresetRegistry::load(presets_dir)` が `presets/<lib>.yaml` ファイルを読み込み `PresetRegistry` を返すこと
- 必須フィールド (repo / branch / docs_path) 欠落時に `PresetError::ValidationFailed` が返ること
- `is_trusted_origin(url)` が preset registry に登録済みの origin に対して `true` を返すこと
- nextjs / react / servant 等の初期 preset が 3 件以上作成されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-007

**見積感**: M

---

### TODO-024: AddLibraryUseCase 実装 (UC-002 / UC-003)

**タイトル**: `AddLibraryUseCase` (preset 一括 index) と `AddLibraryManualUseCase` (手動 index + trust チェック) を実装する

**Why**: `polydocs add <library>` は polydocs の最初にユーザーが実行するコマンド。5-stage pipeline (Cloner → ParserRegistry → ChunkingService → Embedder → Writer) を UnitOfWork でトランザクション管理しながら順次実行する。REQ-NF-032 (5 ステップ以内の初回 search) の出発点。

**関連仕様書 ref**: use-case.md §3.1 DD-102 / DD-103 / §5.2 DTO / §6.2 トランザクション境界 / §9.1 AddLibraryUseCaseError / REQ-001 / REQ-004 / REQ-011 (trust チェック)

**DoD**:
- `AddLibraryUseCase::execute(AddLibraryInput) -> Result<AddLibraryOutput, AddLibraryUseCaseError>` が実装されること
- preset registry からの設定取得 → trust チェック → Cloner → ParserRegistry (async) → ChunkingService → embed_batch → Writer の 5 stage が UoW で 1 transaction にまとめられること
- 既に index 済みの library への `add` は `AddLibraryUseCaseError::AlreadyExists { identifier }` を返すこと。UC-002 代替フロー: `"Library '{name}' is already indexed.\nRun 'polydocs sync {name}' to update."` を出力して exit code 1 で終了する (use-case.md §9.1)
- `AddLibraryManualUseCase` で url 必須 + trust チェック (allowlist 外は interactive 確認または `--ci` で非ゼロ exit) が動作すること
- mock DI を使った unit test と real SQLite を使った統合テストが通ること

**依存 TODO**: TODO-014 / TODO-015 / TODO-020 / TODO-021 / TODO-023

**見積感**: L

---

### TODO-025: SyncLibraryUseCase 実装 (UC-005)

**タイトル**: 差分 index (`polydocs sync`) と blame_cache GC を実装する

**Why**: REQ-003 の自動同期。`last_synced_sha` == origin HEAD なら no-op、差分がある場合のみ変更ファイルを再 index する。sync 完了時に staleness 情報を再計算し blame_cache GC を実行する (UC-005 基本フロー step 7)。REQ-NF-005 (full rebuild の 20% 以下) の達成根拠。

**関連仕様書 ref**: use-case.md §3.1 DD-105 / §6.3 SyncLibraryUseCase トランザクション詳細 / §9.1 SyncLibraryUseCaseError / SD-003 / REQ-003 / REQ-013 (staleness 再計算) / REQ-NF-005

**DoD**:
- no-op チェック (last_synced_sha == new_sha) が実装されること
- docs_path path-filtered diff で変更ファイルのみが再 index されること
- 削除ファイルの chunk が `delete_documents_by_path` で DB から削除されること
- UoW で `write_documents` + `upsert_library` + `gc_blame_cache` が 1 transaction にまとめられること
- `POLYDOCS_OFFLINE=1` 時に `SyncLibraryUseCaseError::OfflineModeActive` が返ること
- `polydocs sync` に `--experimental-schedule '<crontab>'` フラグ (Experimental 宣言付き) を実装すること。crontab 形式でデーモン起動し、Stable になるまで破壊的変更があり得ることを help テキストに明示すること (api-spec §4.6 API-014 / REQ-003)
- mock DI を使った unit test と real SQLite を使った統合テストが通ること

**依存 TODO**: TODO-024 / TODO-016

**見積感**: L

---

### TODO-026: SearchUseCase 実装 (UC-001)

**タイトル**: `SearchUseCase` の hybrid 検索 / FTS5 syntax error 自動 tokenize retry / staleness 情報付与を実装する

**Why**: polydocs の中核機能。MCP `search` tool と CLI `polydocs search` 両方が利用する。FTS5 syntax error の自動 tokenize retry (記号含む query でエラーを透過しない — REQ-NF-030) と staleness 情報 (REQ-013) の chunk 付与が必須。

**関連仕様書 ref**: use-case.md §10.1 DD-101 SearchUseCase / §9.1 SearchUseCaseError / §5.2 DTO / SD-005 / REQ-005 / REQ-013

**DoD**:
- `SearchUseCase::execute(SearchInput) -> Result<SearchOutput, SearchUseCaseError>` が実装されること
- limit の min(input.limit, 20) バリデーションが実装されること
- `DocStoreError::Fts5SyntaxError` 時に自動 tokenize して keyword モードで retry すること。retry の際、`metrics_events` に `event_type=search, status=degraded, error_kind=fts5_syntax` を 1 行記録すること (use-case.md §9.2 MEDIUM-9 注記)
- `EmbedderError::Unavailable` 時に FTS5 only にフォールバックし OK (exit code 0) を返すこと
- 各 `SearchResultItem` に `last_updated` / `age_days` / `staleness_band` / `is_latest` / `commits_behind` / `function_signatures` が含まれること
- rendered `content` フィールドの先頭に `[updated: <ISO date>, <age_days> days ago, <staleness_band>]` が付与されること
- `staleness_band` が stale / outdated の chunk に `⚠️` marker + `[WARNING: this doc is N days old, verify against upstream]` が付与されること

**依存 TODO**: TODO-010 / TODO-008 / TODO-012

**見積感**: M

---

### TODO-027: 残り Use Case 実装 (DD-104 / DD-106 / DD-107 / DD-108 / DD-109 / DD-110 / DD-111)

**タイトル**: ListLibrariesUseCase / SetupEditorUseCase / GetMetricsUseCase / ValidatePresetsUseCase / EvalRetrievalUseCase (eval harness 除く基盤) / ManageTrustUseCase / ReadDocumentUseCase を実装する

**Why**: CLI 10 subcommand と MCP 3 tools の完成に必要な残り Use Case。`polydocs list` の commits_behind / oldest_age_days 表示 (REQ-013) や `polydocs trust` の allowlist 管理 (REQ-011) が含まれる。

**関連仕様書 ref**: use-case.md §3.1 DD-104/106/107/108/109/110/111 / §5.2 全 DTO / §9.1 全エラー enum / SD-011 (trust allowlist) / REQ-012 (metrics JSON 出力) / REQ-013 (list の freshness summary)

**DoD**:
- `ListLibrariesUseCase`: `commits_behind > 0` の library に `Run 'polydocs sync <lib>' to update.` hint を出力すること
- `SetupEditorUseCase`: **claude-code / cursor / cline / codex の 4 エディタ**への設定自動追記が動作すること (api-spec §4.7 API-015 — editor 値域は 4 種)
- `GetMetricsUseCase`: search_count_24h / avg_latency_ms / p95_latency_ms / index_error_count_24h が JSON で出力されること。加えて library 別の `chunk_count` / `last_indexed` / `last_synced_sha` も出力すること (REQ-012 受入基準 / use-case.md §5.2 `GetMetricsOutput`)。v1 は JSON のみ、Prometheus は v1.1+ TODO-045。v1 で `--format prometheus` を渡された場合は `MetricsFormatDto::Prometheus` を accept しつつ「Not implemented in v1, see TODO-045」エラー (exit code 64 = ConfigError) を返すこと
- `ValidatePresetsUseCase`: GitHub API で docs_path / branch の現存確認が実装されること
- `ManageTrustUseCase`: `~/.polydocs/allowlist.yaml` への add / remove / list が動作すること
- `ReadDocumentUseCase`: doc_id または (library, path, chunk_index) で Document + staleness を返すこと
- 各 Use Case の per-UC error enum が use-case.md §9.1 に従い実装されること

**依存 TODO**: TODO-026 / TODO-023

**見積感**: L

---

## Phase 4: Presentation

### Phase 4a: polydocs-cli (10 subcommand + serve, clap derive)

---

### TODO-028: polydocs-cli 11 subcommand 実装 (clap 4.6 derive)

**タイトル**: clap 4.6 derive を用いて **11 subcommand** (`add` / `remove` / `list` / `search` / `sync` / `setup` / `metrics` / `preset-validate` / `eval` / `trust` / **`auth`**) と `serve` を実装する

**Why**: ユーザーが直接触れるインターフェース。各コマンドが対応する Use Case を呼び出し、エラーを use-case.md §9.2 の exit code に変換する。REQ-NF-030 (エラーメッセージ 3 行以内) と REQ-NF-032 (5 ステップ以内の初回 search) の達成に直結する。

**関連仕様書 ref**: system-design.md §6.1 CLI コマンド一覧 / use-case.md §9.2 exit code 変換テーブル (SoT) / api-spec §4.13 API-021 `auth login/logout/status` / REQ-NF-030 / REQ-NF-031 (MCP 設定自動生成) / REQ-NF-032

**DoD**:
- 全 **11 subcommand** と `serve` が clap derive で定義され、`polydocs help <subcommand>` が動作すること
- 各コマンドが対応 Use Case を呼び出し、**use-case.md §9.2 を SoT** として exit code に変換すること: `1=NotFound` / `2=Clone系(network/auth)` / `3=UntrustedOrigin` / `4=Offline` / `5=Internal/Transaction` / `64=ConfigError`
- `polydocs list` の出力フォーマットが system-design.md §6.2 の表形式と一致すること
- `polydocs search` の出力フォーマットが system-design.md §6.2 の例と一致すること
- `polydocs help` に「手動 DB バックアップは `sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>` を実行してください」の案内を含めること (v1 は手動案内のみ。自動 backup は TODO-055 v1.1+)
- `cargo test` で CLI argument parsing の unit test が通ること

**依存 TODO**: TODO-027 / TODO-053

**見積感**: M

---

### TODO-029: composition root 実装 (concrete inject)

**タイトル**: `polydocs-cli` と `polydocs-mcp` の main 関数に concrete impl を `Arc<dyn Trait>` で inject する composition root を実装する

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

---

### TODO-053: polydocs auth subcommand + OS keychain (keyring crate) 統合

**タイトル**: `polydocs auth login/logout/status` サブコマンドと OS キーチェーン (keyring crate) による GitHub token 管理を実装する

**Why**: [HIGH-3] api-spec §4.13 API-021 / security-design.md §4 SEC-004〜006 / REQ-NF-022 (Must)。GitHub token をプレーンテキストで設定ファイルに保存することなく OS 鍵ストア (macOS Keychain / Linux secret-tool / Windows DPAPI) に安全に保存・取得する。`GITHUB_TOKEN` 環境変数 fallback も維持する。

**関連仕様書 ref**: api-spec §4.13 API-021 `auth login/logout/status` / security-design.md §4 SEC-004 (keyring crate) / SEC-005 / SEC-006 / REQ-NF-022 (GITHUB_TOKEN は OS keychain または env var のみ)

**DoD**:
- `polydocs-cli/Cargo.toml` に `keyring = "X.Y"` を追加すること (security-design.md SEC-005 参照、version は crates.io 最新 stable)
- `polydocs auth login` が GitHub token を対話入力し OS 鍵ストア (`keyring` crate) に保存すること
- `polydocs auth logout` が OS 鍵ストアから token を削除すること
- `polydocs auth status` が token の有無と取得元 (keychain / env) を表示すること
- token 取得優先順: OS keychain → `GITHUB_TOKEN` 環境変数の順で fallback すること
- `GITHUB_TOKEN` が設定ファイル (`~/.config/polydocs/config.toml`) にプレーンテキストで保存される API を提供しないこと (SEC-006)
- `cargo test` で unit test が通ること

**依存 TODO**: TODO-001

**見積感**: S

---

### Phase 4b: polydocs-mcp (3 tools, rmcp 1.7.0 stdio)

---

### TODO-030: polydocs-mcp MCP server 実装 (3 tools — rmcp 1.7.0 stdio)

**タイトル**: rmcp 1.7.0 を用いて MCP stdio transport で `search` / `read` / `list_libraries` の 3 tools を実装する

**Why**: REQ-002 の Must 要件。Claude Code / Cursor / Cline が polydocs を MCP server として認識し tools/call できることで polydocs の主目的 (AI agent への docs context 提供) が達成される。MCP spec 2025-11-25 準拠が必要。

**関連仕様書 ref**: system-design.md §6.3 MCP Tool Response Schema / SD-002 / REQ-002 / REQ-NF-004 (600 req/min 以上) / REQ-NF-041 (MCP spec 2025-06-18 以降)

**DoD**:
- `polydocs serve` が stdio transport で起動し、`initialize` / `tools/list` / `tools/call` に応答すること
- `search` tool が system-design.md §6.3 の JSON schema と一致するレスポンスを返すこと
- `read` tool が対象ドキュメントの全 chunk + citation metadata を返すこと
- `list_libraries` tool が `libraries` 配列 + `commits_behind` を返すこと
- use case error → MCP error code 変換テーブルを完全実装すること。**mapping の SoT は use-case.md §9.2**、api-spec §5.2 は TODO-000e で同期予定。実装時の mapping: `LibraryNotFound/NotFound` → `1001` (RESOURCE_NOT_FOUND) / `DocumentNotFound` → `1002` (RESOURCE_NOT_FOUND) / `UntrustedOrigin` → `1003` (PERMISSION_DENIED) / `Clone::AuthenticationFailed` → `1004` (EXTERNAL_ERROR) / `OfflineModeActive` → `1005` (OFFLINE_MODE) / `EmbeddingUnavailable` → `DEGRADED` / `Transaction/Write` → `INTERNAL_ERROR` / Invalid params → `-32602` / storage failure → `-32603`。標準外エラーは `-32603` にフォールバックすること
- Claude Code の MCP 設定で `polydocs serve` が認識されること (手動または `polydocs setup` で設定)
- `cargo test` で MCP tool schema / response format の unit test が通ること

**依存 TODO**: TODO-029

**見積感**: M

---

### TODO-031: citation metadata 自動付与 (tree-sitter Rust + TypeScript — v1 scope)

**タイトル**: fenced code block から tree-sitter 0.26 で Rust / TypeScript の関数シグネチャを抽出し `function_signatures` に付与する

**Why**: REQ-008 の citation metadata 要件。agent が関数定義を直接参照できることで hallucination 低減に寄与する。v1 scope cut に従い Rust + TypeScript の 2 言語のみ実装 (残り 4 言語は TODO-041)。

**関連仕様書 ref**: SD-008 / REQ-008 / system-design.md §4.3 (tree-sitter 0.26) / REQ §9.1 制約条件 (v1: Rust + TypeScript 2 言語) / TODO.md L11 v1 scope cut #1

**DoD**:
- fenced code block の言語タグが `rust` または `typescript` の場合に tree-sitter で関数定義シグネチャを抽出し `function_signatures: Vec<FunctionSignature>` に格納されること
- それ以外の言語タグまたはタグなしの場合は `function_signatures` が空 Vec であること
- `cargo test` のユニットテストが Rust / TypeScript の代表的な関数定義で pass すること

**依存 TODO**: TODO-026

**見積感**: M

---

## Phase 5: Quality Gate (TDD / eval harness / benchmark / coverage)

---

### TODO-032: eval harness (polydocs eval) と 20 質問 benchmark 実装

**タイトル**: `EvalRetrievalUseCase` を使った `polydocs eval` コマンドと内蔵 20 質問 benchmark (5 library × 4 問) を実装し、v1 目標「FTS5 only 比 +5pt 以上」を検証する

**Why**: REQ-006 (Should) + v1 scope cut の合意目標。eval harness なしにはリリース品質の客観的な根拠が得られない。RRF パラメータ grid search (`--grid-search`: α ∈ {0.5,1.0,2.0} × β ∈ {0.5,1.0,2.0} × k ∈ {30,60,120} の 27 通り) により最適パラメータを決定する。

**関連仕様書 ref**: SD-006 / REQ-006 / REQ-NF-006 (v1 目標: FTS5 only 比 +5pt 以上) / use-case.md §3.1 DD-109 EvalRetrievalUseCase / system-design.md §10.8 (20 質問 benchmark + REQ-013 staleness 5 問 = 計 25 問)

**DoD**:
- `polydocs eval --library nextjs` が top1/top3/top10 hit rate / p50/p95 latency を JSON および Markdown 表で出力すること
- 内蔵 benchmark が 5 library × 4 問 = 20 問 + REQ-013 staleness 検証 5 問 = 計 25 問を含むこと
- `--grid-search` で 27 通りの α/β/k grid search が実行され、最適値が `~/.config/polydocs/config.toml` に書き出されること
- LLM-as-judge 採点モード (`ANTHROPIC_API_KEY` env 設定時): Anthropic Claude Opus を使用し **accuracy / completeness / hallucination_risk の 3 軸 0-5 scale** で採点すること。threshold: accuracy ≥ 4 かつ hallucination_risk ≤ 1 を合格とする (test-spec §7.4 / REQ-006)
- keyword overlap モード (デフォルト・fallback): `ANTHROPIC_API_KEY` 未設定時は正解 doc パスの文字列マッチで hit rate を算出し、LLM-as-judge API なしでも完結すること (test-spec §7.4)
- v1 目標: FTS5 + vector hybrid の top1 hit rate が FTS5 only 比 **+5pt 以上**であること (eval 実行で確認)

**依存 TODO**: TODO-026 / TODO-027

**見積感**: L

---

### TODO-033: criterion ベンチマーク (search latency / indexing throughput)

**タイトル**: criterion 0.8 を用いた search latency p95 と indexing throughput のベンチマークを実装する

**Why**: REQ-NF-001 (FTS5 p95 100ms 以下) / REQ-NF-002 (hybrid p95 200ms 以下) / REQ-NF-003 (100 chunks/sec 以上) を客観的に検証するため。60,000 chunk 規模 (10 library × 6,000 chunks/library) の実際の負荷で計測する。

**関連仕様書 ref**: REQ-NF-001 (FTS5 p95 **100ms 以下**、60,000 chunk 規模) / REQ-NF-002 (hybrid p95 **200ms 以下**) / REQ-NF-003 (**100 chunks/sec 以上**) / system-design.md §4.3 (criterion 0.8 [dev-dependencies])

**DoD**:
- `benches/search.rs` で `polydocs search` の p95 latency が 60,000 chunk index に対して FTS5 **100ms 以下** / hybrid **200ms 以下** であること
- `benches/indexing.rs` で `.md` 1,000 ファイル ≒ 6,000 chunks の indexing が **60 秒以内** (= 100 chunks/sec 以上) であること
- nightly cron (`pkf run bench`) で benchmark が自動実行されること

**依存 TODO**: TODO-032

**見積感**: M

---

### TODO-034: MCP throughput テスト (600 req/min)

**タイトル**: `search` tool の持続スループットが 600 req/min (10 req/s) を満たすことを検証するテストを追加する

**Why**: REQ-NF-004 の検証。MCP server は tokio multi-thread scheduler + SQLite WAL モード concurrent read で高スループットを実現する設計だが、実装後の計測で確認が必要。

**関連仕様書 ref**: REQ-NF-004 (**600 req/min 以上**) / SD-002 / system-design.md §10.1

**DoD**:
- `tests/mcp_throughput.rs` で `polydocs serve` プロセスに対して 10 req/s × 60 秒の持続 load をかけ、600 req/min 以上の応答が確認されること
- criterion または tokio-test を用いた測定が CI nightly に含まれること

**依存 TODO**: TODO-030

**見積感**: M

---

### TODO-035: diff index 所要時間ベンチマーク (full rebuild の 20% 以下)

**タイトル**: diff index が 10% 変更時に full rebuild の 20% 以下の所要時間を達成することを確認するベンチマークを追加する

**Why**: REQ-NF-005 の検証。path-filtered diff + UNIQUE upsert skip の設計が性能目標を達成しているかを客観的に確認する。

**関連仕様書 ref**: REQ-NF-005 (**full rebuild の 20% 以下**) / SD-003

**DoD**:
- 60,000 chunk 規模の index に対して 10% 変更 (6,000 chunk 相当) の diff index 所要時間が full rebuild の 20% 以下であること

**依存 TODO**: TODO-025 / TODO-033

**見積感**: S

---

### TODO-036: security テスト (subprocess argument injection / allowlist / token 管理)

**タイトル**: subprocess 引数 injection 防止・allowlist 境界・GITHUB_TOKEN 管理のセキュリティテストを実装する

**Why**: REQ-NF-020 (allowlist 外 URL の承認必須) / REQ-NF-022 (GitHub token をプレーンテキスト保存しない) のテスト。subprocess は `std::process::Command` 配列引数で呼ぶことで shell injection を防ぐ設計 (security-design.md §subprocess 引数 escape)。

**関連仕様書 ref**: security-design.md §4 (GitHub token 管理: keyring crate + env fallback / SEC-ID 設計判断 #14) / SD-011 / REQ-NF-020 / REQ-NF-022

**DoD**:
- allowlist 外 URL を `polydocs add --url` で指定した際に interactive 確認が表示されること
- `--ci` フラグ + allowlist 外 URL で非ゼロ exit code が返ること
- `GITHUB_TOKEN` が設定ファイルにプレーンテキストで保存されないこと
- subprocess (asciidoctor 等) に渡す引数が配列形式で渡されていること (shell injection 防止)

**依存 TODO**: TODO-027

**見積感**: M

---

## Phase 6: Release (CI matrix / Homebrew / cargo install / SBOM / 文書)

---

### TODO-037: cargo-dist によるリリースパイプライン設定

**タイトル**: cargo-dist で 5 platform バイナリ cross-compile と Homebrew tap + crates.io publish を自動化する

**Why**: OSS として REQ-NF-032 (5 ステップ以内の初回 search、`brew install lihs-ie/polydocs/polydocs`) を達成するには Homebrew tap への自動公開が必要。cargo-dist (設計判断 #12) が cross-compile + formula 生成を一括で行う。

**関連仕様書 ref**: 08-infrastructure-design §5 配布パイプライン (INF-012 cargo-dist) / SD-002 / REQ-NF-032 / REQ-NF-040 (end user: Rust 不要) / REQ-NF-042 (5 platform matrix) / IF-005/006/007

**DoD**:
- GitHub Actions tag push 時に macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64 の 5 platform binary が自動 build・GitHub Release に添付されること
- `brew install lihs-ie/polydocs/polydocs` でインストールできること
- `cargo install polydocs` (crates.io) が動作すること

**依存 TODO**: TODO-029 / TODO-030

**見積感**: M

---

### TODO-038: SBOM 生成と cargo-audit 設定

**タイトル**: cargo-cyclonedx で SBOM を GitHub Release に添付し、cargo-audit + Dependabot で脆弱性監視を設定する

**Why**: 依存パッケージの license / CVE 追跡を可能にし、MIT ライセンス配布を維持する (REQ §9.2 ライセンス制約)。RISK-005 (GPL 汚染) の継続監視として cargo-audit を nightly に組み込む。

**関連仕様書 ref**: security-design.md §7/§8 (cargo-audit + Dependabot / cargo-cyclonedx CycloneDX 1.5 / 設計判断 #15) / 08-infrastructure-design §INF-014/015 / system-design.md §10.4 (SBOM)

**DoD**:
- `cargo-cyclonedx` で生成した CycloneDX 1.5 SBOM が GitHub Release に添付されること
- `cargo audit` が nightly CI に組み込まれ、High 以上の advisory で CI が失敗すること
- Dependabot が `.github/dependabot.yml` で設定されていること

**依存 TODO**: TODO-037 / TODO-054 (SBOM 表記統一 spec sync — system-design.md §10.4 の cargo-cyclonedx 一本化が先行完了であること)

**見積感**: S

---

### TODO-039: README と MCP 設定ガイド (README.md + man page)

**タイトル**: OSS 公開用 README.md (インストール手順 / 5 ステップガイド / MCP 設定) と man page を作成する

**Why**: REQ-NF-032 (5 ステップ以内の初回 search) を README に記載することで新規ユーザーの onboarding 摩擦をゼロにする。man page は GitHub Release に同梱 (system-design.md §10.5)。

**関連仕様書 ref**: REQ-NF-031 (MCP 設定自動生成) / REQ-NF-032 (5 ステップ: brew install → add → setup → editor restart → search 確認) / system-design.md §10.5 (man polydocs man page 同梱)

**DoD**:
- README.md に 5 ステップの初回 search 手順が記載されること
- Claude Code / Cursor / Cline / **Codex** の 4 エディタ向けの MCP 設定方法が記載されること (TODO-027 SetupEditorUseCase の 4 エディタ拡張との整合)
- `man polydocs` 用の gzip man page が GitHub Release に同梱されること

**依存 TODO**: TODO-037

**見積感**: S

---

### TODO-040: preset validate weekly CI と preset registry メンテナンス手順

**タイトル**: `polydocs preset-validate --all` を weekly CI で実行し、陳腐化検出時に GitHub Issue を自動作成する仕組みを整備する

**Why**: RISK-007 (preset registry 陳腐化) の mitigation。prisma preset の path 陳腐化が評価で発見されたように、preset の自動バリデーション CI がなければメンテナコストが増大する。REQ-004 の受入基準 (100 件 60 秒以内) を週次で継続確認する。

**関連仕様書 ref**: SD-004 / REQ-004 (100 preset を 60 秒以内) / RISK-007 / 08-infrastructure-design §nightly cron

**DoD**:
- `.github/workflows/preset-validate.yml` が週次 (毎週日曜) に `polydocs preset-validate --all` を実行すること
- 陳腐化 preset (WARN 出力) を検出した場合に GitHub Issue が自動作成されること。ただし label `preset-stale` の open issue が既存の場合は重複作成を skip し、既存 issue にコメントを追記すること (RISK-007 mitigation / MEDIUM-7)
- GITHUB_TOKEN 認証付きで rate limit を考慮した実装であること
- `ValidatePresetsUseCase` は acl.md §6.1 timeout / §6.2 exponential backoff retry policy を適用すること (MEDIUM-6)

**依存 TODO**: TODO-027

**見積感**: S

---

## v1.1+ Backlog (v1 cut 分 + 設計書記載の将来項目)

---

### TODO-041 (v1.1+): tree-sitter 残り 4 言語 (Python / JavaScript / Go / Haskell)

**タイトル**: `function_signatures` 抽出対象を Python / JavaScript / Go / Haskell に拡張する

**Why**: REQ-008 の仕様では 6 言語対応だが、v1 scope cut で Rust + TypeScript の 2 言語のみ実装。残り 4 言語 (Haskell は `tree-sitter-haskell 0.23.1`) を追加することで Haskell エコシステム (servant 等) の引数シグネチャが参照可能になる。

**関連仕様書 ref**: REQ-008 (6 言語: Python/TypeScript/JavaScript/Rust/Go/Haskell) / SD-008 / system-design.md §4.3 (tree-sitter 0.26, tree-sitter-haskell 0.23.1) / REQ §9.1 (Kotlin/Swift/Java/C++/Ruby は v2 以降)

**DoD (v1.1+ で定義)**:
- `python` / `javascript` / `go` / `haskell` の言語タグに対して tree-sitter で関数定義シグネチャが抽出されること
- tree-sitter-haskell 0.23.1 を用いた Haskell 対応が含まれること

**依存 TODO**: TODO-031

**見積感**: M

---

### TODO-042 (v1.1+): rst parser (rst_parser 0.4.2 + docutils subprocess fallback)

**タイトル**: `.rst` パーサーを rst_parser 0.4.2 (主) + docutils Python subprocess (fallback) で実装する

**Why**: v1 scope cut で除外。rst は Haskell servant ドキュメントの一部 (servant-docs, hoogle) と Python エコシステムで使われる。v1 は `.lhs` で servant をカバーするが、`.rst` は v1.1 で追加する。

**関連仕様書 ref**: REQ-001 (.rst 対応) / SD-001 / system-design.md §4.3 (rst_parser 0.4.2, docutils subprocess BSD ライセンス) / RISK-005

**DoD (v1.1+ で定義)**:
- `RstParser` が rst_parser 0.4.2 でパースし、複雑な directive は docutils (BSD) Python subprocess で fallback 処理すること
- servant の `.rst` ドキュメント 39 件のうち 95% 以上が正常 chunk 化されること

**依存 TODO**: TODO-020

**見積感**: M

---

### TODO-043 (v1.1+): adoc parser (asciidoctor Ruby subprocess)

**タイトル**: `.adoc` パーサーを asciidoctor Ruby subprocess (MIT ライセンス) で実装する

**Why**: v1 scope cut で除外。GPL 汚染回避のため asciidoctor (MIT) を subprocess で呼ぶ設計 (RISK-005)。Ruby 3.0 以上が前提条件となる (REQ §10.1)。

**関連仕様書 ref**: REQ-001 (.adoc 対応) / SD-001 / system-design.md §4.3 (asciidoctor Ruby 3.x+) / RISK-005 / REQ §9.2 (GPL embed 禁止)

**DoD (v1.1+ で定義)**:
- `AdocParser` が asciidoctor Ruby subprocess を `std::process::Command` 配列引数で呼び出すこと
- subprocess 引数が shell injection safe であること
- `.adoc` サンプルファイル 10 件以上で正常 parse されること

**依存 TODO**: TODO-042

**見積感**: M

---

### TODO-044 (v1.1+): top1 hit rate 95% 達成 (eval 60 問以上 + McNemar 検定)

**タイトル**: eval 質問を 60 問以上に拡大し、採点者 3 体 (Opus/Sonnet/Haiku 多数決) + McNemar test p < 0.05 で 95% 達成を統計的に確証する

**Why**: v1 scope cut で「FTS5 only 比 +5pt 以上の点推定」に格下げ。v1.1 では RISK-008 (サンプル数不足による statistical power 不足) を解消するために 60 問以上に拡大し McNemar 検定を実施する。

**関連仕様書 ref**: REQ-NF-006 (95% 以上 / v1: FTS5 only 比 +5pt 以上) / REQ-005 受入基準 v1.1 必須 / RISK-008

**DoD (v1.1+ で定義)**:
- `polydocs eval` が 60 問以上の質問セットを処理できること
- 採点者 3 体 (Opus / Sonnet / Haiku) の多数決で top1 hit rate が 95% 以上であること
- McNemar test p < 0.05 を満たすこと

**依存 TODO**: TODO-032

**見積感**: L

---

### TODO-045 (v1.1+): Prometheus 互換 metrics 出力 (`--format prometheus`)

**タイトル**: `polydocs metrics --format prometheus` で Prometheus テキスト exposition format を出力する

**Why**: v1 scope cut で JSON 出力のみ。v1.1 で CI/CD からの polydocs 健全性監視を Prometheus 互換で実現する。

**関連仕様書 ref**: REQ-NF-052 / SD-012 / system-design.md §10.7 (`polydocs_search_total` / `polydocs_search_latency_ms_p95` / `polydocs_index_errors_total` / `polydocs_chunks_total{library}`)

**DoD (v1.1+ で定義)**:
- `polydocs metrics --format prometheus` が Prometheus テキスト exposition format を出力すること
- `polydocs_search_total` / `polydocs_search_latency_ms_p95` / `polydocs_index_errors_total` / `polydocs_chunks_total{library}` の 4 指標が含まれること

**依存 TODO**: TODO-027

**見積感**: S

---

### TODO-046 (v1.1+): MCP Streamable HTTP transport (v2 候補)

**タイトル**: stdio transport に加え MCP Streamable HTTP transport を実装する

**Why**: v1 は stdio transport のみ (SD-002 / REQ §2.2)。Streamable HTTP は v2 以降の検討課題として REQ-NF-041 で明示されている。

**関連仕様書 ref**: REQ §2.2 対象外 (v2 以降) / REQ-NF-041 / SD-002

**DoD (v1.1+ で定義)**:
- (設計書未記載、implementation 時要決定)

**依存 TODO**: TODO-030

**見積感**: L

---

### TODO-047 (v1.1+): multi-version 横断検索 (UC-006 / REQ-007)

**タイトル**: 同一 library の複数 version (例: nextjs-14 / nextjs-15) を DB 上で独立管理し `both-match` / `only-A` / `only-B` / `modified` の 4 分類タグで横断検索する

**Why**: REQ-007 (Should) は実装優先度が v1.1 以降。既存 index 構造 (`UNIQUE(library, path, chunk_index)`) は version タグ付きで拡張可能な設計だが、v1 では UX 設計を確定させてから実装する。

**関連仕様書 ref**: REQ-007 / SD-007 / UC-006 / system-design.md §SD-007 (4 分類: both-match/only-A/only-B/modified, Levenshtein 距離 > 0 を modified と判定)

**DoD (v1.1+ で定義)**:
- `polydocs add nextjs --version 14` と `--version 15` が独立して index できること
- `search --versions=all` で両 version の chunk が version タグ付きで返されること
- Levenshtein 距離 > 0 を `modified` と判定する差分タグが付与されること

**依存 TODO**: TODO-025

**見積感**: L

---

### TODO-048 (v1.1+): offline-only モード (`POLYDOCS_OFFLINE=1` / `--offline`)

**タイトル**: `POLYDOCS_OFFLINE=1` または `--offline` で external アクセスを完全遮断するモードを実装する

**Why**: REQ-010 (Should)。企業セキュリティポリシーでのネットワーク遮断環境に対応するため。v1 では sync / preset validate 等のオンライン操作で明示エラーになるが、完全遮断モードの実装は v1.1 以降に延期。

**関連仕様書 ref**: REQ-010 / SD-010 / UC-009 / REQ-NF-021 (ローカルデータ境界)

**DoD (v1.1+ で定義)**:
- Docker ネットワーク無効環境で `polydocs search` が正常に結果を返すこと
- offline モードで sync / preset validate 等のオンライン操作が明示エラーになること

**依存 TODO**: TODO-026

**見積感**: M

---

### TODO-049 (v1.1+): staleness_band 閾値のカスタマイズ (library ごとの設定)

**タイトル**: `presets/<lib>.yaml` の `staleness_thresholds` で library 単位に staleness_band 閾値を上書き可能にする

**Why**: RISK-011 (安定 library での outdated 誤判定)。TypeScript 標準ライブラリ等の安定 library では 1 年経過しても outdated 判定が出ることで agent が混乱する可能性がある。コミュニティから「安定 library」一覧を募り preset に組み込む (v1.1)。

**関連仕様書 ref**: RISK-011 / REQ-013 (StalenessThresholds library 別上書き) / SD-013

**DoD (v1.1+ で定義)**:
- `presets/<lib>.yaml` の `staleness_thresholds` フィールドで fresh_days / recent_days / stale_days が上書き可能であること
- eval harness で false positive rate が 20% 以下であることを確認すること

**依存 TODO**: TODO-023 / TODO-008

**見積感**: S

---

### TODO-050 (v1.1+): GitHub 以外のドキュメントホスト対応 (GitLab / S3 等)

**タイトル**: GitLab / Bitbucket / S3 等の GitHub 以外のドキュメントソースに対応する

**Why**: REQ §2.2 対象外 (v2 以降)。`Cloner` trait の DIP 設計により backend 差し替えが容易な設計になっているため、v1.1 で実装可能。

**関連仕様書 ref**: REQ §2.2 対象外 (v2 以降) / ADR-001 (Cloner trait 隠蔽)

**DoD (v1.1+ で定義)**:
- (設計書未記載、implementation 時要決定)

**依存 TODO**: TODO-015

**見積感**: L

---

### TODO-051 (v1.1+): sqlite-vec stable 1.0 移行評価

**タイトル**: sqlite-vec 1.0 stable リリース時に eval harness で regression を確認してバージョン pin を更新する

**Why**: ADR-003 の段階的 stable 移行手順。`=0.1.10-alpha.4` の厳格 pin から stable へ移行する際は必ず内蔵 eval harness で top1 hit rate の regression がないことを確認する。

**関連仕様書 ref**: ADR-003 / system-design.md §4.3 (sqlite-vec =0.1.10-alpha.4 厳格 pin) / RISK-003

**DoD (v1.1+ で定義)**:
- sqlite-vec 1.0 stable リリース後に `polydocs eval` で 20 問 benchmark を実行し、hit rate の regression がないことを確認すること
- `polydocs-dal/Cargo.toml` の pin を caret 記法 (`^1.0`) に更新すること

**依存 TODO**: TODO-032

**見積感**: S

---

### TODO-052 (v1.1+): MCP spec changelog watcher と互換テスト自動化

**タイトル**: MCP spec 更新を検知して互換テストを自動実行する仕組みを整備する

**Why**: RISK-006 (MCP spec breaking change)。2024〜2025 年で 4 回 spec 更新の実績があり、polydocs が対応漏れを起こすと Claude Code / Cursor 等から認識されなくなる。

**関連仕様書 ref**: RISK-006 / REQ-NF-041 / SD-002

**DoD (v1.1+ で定義)**:
- (設計書未記載、implementation 時要決定)

**依存 TODO**: TODO-030

**見積感**: M

---

### TODO-054 (v1.1+): [spec sync] system-design.md §10.4 の SBOM ツール表記を cargo-cyclonedx に統一

**タイトル**: system-design.md §10.4 の `cargo sbom または cargo cyclonedx` 両記を security-design.md SEC-014 の `cargo-cyclonedx` に一本化する

**Why**: [LOW-5] system-design.md §10.4 は `cargo sbom` / `cargo cyclonedx` を併記しているが、security-design.md §8.1 SEC-014 は `cargo-cyclonedx (CycloneDX 1.5)` に決定済み。spec 間不整合を解消して実装者が迷わないようにする。

**関連仕様書 ref**: system-design.md §10.4 (SBOM 生成) / security-design.md §8.1 SEC-014 (cargo-cyclonedx CycloneDX 1.5 — SoT)

**DoD (v1.1+ で定義)**:
- system-design.md §10.4 の SBOM ツール表記が `cargo-cyclonedx` に統一されていること
- `cargo sbom` への言及が削除されていること

**依存 TODO**: なし

**見積感**: XS

---

### TODO-055 (v1.1+): DB backup/recovery 実装 (`rusqlite::backup::Backup` API)

**タイトル**: `rusqlite::backup::Backup` API を用いたオンライン DB バックアップ機能を実装する

**Why**: [LOW-6] database-design.md §10 に `rusqlite::backup::Backup` API による backup 設計が記載されている。v1 は手動 `sqlite3 .backup` 案内のみとし、本実装は v1.1 以降。

**関連仕様書 ref**: database-design.md §10 (backup/recovery 設計)

**DoD (v1.1+ で定義)**:
- `polydocs backup <dest>` コマンドが `rusqlite::backup::Backup` API を用いてオンラインバックアップを実行すること
- v1 の `polydocs help` には「手動バックアップは `sqlite3 ~/.local/share/polydocs/polydocs.db .backup <dest>` を使用してください」の案内のみ記載すること (TODO-028 DoD 注記として既に含む)

**依存 TODO**: TODO-029

**見積感**: S

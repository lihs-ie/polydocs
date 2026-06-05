---
title: "ADR-001: DIP 採用境界 — trait は Domain 所有、 Infrastructure 実装"
version: "3.0.0"
created: 2026-05-24
last_updated: 2026-05-27
status: accepted
author: lihs
---

# ADR-001: DIP 採用境界 — trait は Domain 所有、 Infrastructure 実装

## ステータス

accepted (基本設計書 v1.4.0 / 詳細設計書 v1.3.0 / 実装着手 2026-05-27 で実装方針確定)

## コンテキスト

polydocs は Rust 製の docs context provider OSS で、 4 層 Layered Architecture (Presentation / UseCase / Domain / Infrastructure) を採用する。 4 crate からなる Rust workspace で構成される (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 各 crate は Layer 1 つに対応し、内部のサブグループは `src/` 配下の mod として分割する (例: `polydocs-presentation/src/cli/`, `polydocs-presentation/src/mcp/`, `polydocs-infrastructure/src/{dal,parsers,embed,git}/`)。

基本設計書 v1.0.0 の初版では、 `VectorStore` / `DocStore` 等の trait を Infrastructure crate に定義し、 同 crate 内で `SqliteVecStore` が implement する設計となっていた。 layered-architecture-dip skill による DIP audit で以下 3 件の CRITICAL 違反が発見された:

1. **trait の所有権違反**: trait の caller (Domain layer の `HybridSearchService` 等) が Infrastructure crate に定義された trait を import する形となり、 Domain → Infrastructure の依存方向違反 (Dependency Inversion Principle 違反)
2. **pipeline trait の所有者分散**: 5-stage indexing pipeline (Cloner / Parser / Chunker / Embedder / Writer) の trait と impl が異なる crate に分散表記され、 所有者が曖昧
3. **crate 依存方向の不整合**: `polydocs-domain → polydocs-infrastructure` 方向の依存が一部記述されており、 Domain crate が Infrastructure crate に依存する状態

これらの違反を基本設計書 v1.2.0 で反映済 (DIP-1/DIP-2/DIP-3 として patch)。 本 ADR では当該設計判断を意思決定記録として文書化し、 今後の crate 追加 / trait 追加時の判断基準とする。

v3.0.0 改訂時 (2026-05-27) に compliance 実装と Rust toolchain 前提を実装現実に合わせて修正している。 §遵守の旧 3 番目「cargo deny で workspace 内依存方向を ban-list 化」 は cargo-deny 0.19.x の `bans` ルールセットの仕様 (workspace 内 path-dependency が自動的に `wildcard` 扱いとなり、 `allow-wildcard-paths` は `publish = false` クレートにのみ適用される / workspace member を自己 ban する不整合) によって表現不能と判明したため、 hook 駆動の grep ベース check (`/Users/lihs/workspace/polydocs/.claude/hooks/lib/fitness.sh`) に差し替える。 同時に Rust toolchain を Edition 2024 stable に追従する (Edition 2024 の stable 化は Rust 1.85 で、 polydocs 開発時の最新 stable は 1.92)。

### 関連ステークホルダー

- **開発者 / コントリビューター**: 新 trait 追加時にどの crate に置くか判断する必要がある
- **レビュアー**: PR で DIP 違反を検出する基準が必要
- **CI / 自動 audit / Claude Code hooks**: workspace 内の依存方向を機械的に検証する仕組みが必要

### 技術的前提条件

- Rust 1.88+ (Edition 2024)、 GAT (Generic Associated Type) stable 利用可
- Edition 2024 で `async fn in trait` が stable 化したが、 `dyn Trait` 経由で動的ディスパッチする trait (composition root で `Arc<dyn VectorStore>` する 11 trait の大半) は `dyn-compatible` 化のため引き続き `#[async_trait]` を併用する
- Cargo workspace 機能で crate 間依存を `Cargo.toml` で明示し、 `[workspace.dependencies]` で version を集中管理する
- workspace 内 crate は全て `publish = false` (内部 application のため crates.io 公開を行わない)。 これは cargo-deny の `allow-wildcard-paths` を有効化する前提条件でもある

## 検討した選択肢

### 選択肢1: DIP 厳守 (Interface Ownership Rule)

全 trait を Domain crate (`polydocs-domain`) に定義、 Infrastructure crate (`polydocs-infrastructure`) は trait を import して `impl Trait for Concrete` のみ実装する。 依存方向は Infrastructure → Domain の一方向。 composition root は `polydocs-presentation` の cli / mcp 各 main で `Arc<dyn VectorStore>` 等の concrete を inject する。

**メリット:**

- テスト容易: trait に対する mock impl (`MockVectorStore` 等) を `tests/` 配置可能で、 unit test が DAL から完全分離できる
- vector backend 切替可能: sqlite-vec (default) → DuckDB VSS → chromadb の切替を Use Case コード変更なしで実現できる (RISK-003 sqlite-vec breaking change リスクの mitigation 手段の核)
- Domain 層の純粋性: `polydocs-domain` が他 polydocs-* crate に依存しないので、 Domain code は SQLite / candle / git2 等の concrete 知識を持たず、 ロジック理解が容易
- layered-architecture-dip skill / CLAUDE.md の global rule (architecture preference) に準拠

**デメリット:**

- trait + impl の二重定義で boilerplate がやや増 (各 trait あたり 10-30 行の `#[async_trait] impl Trait for Concrete` block が必要)
- UnitOfWork trait のような complex な抽象では GAT (Generic Associated Type) と HRTB (Higher-Ranked Trait Bound) が必要で学習コスト発生
- composition root に concrete inject コードが集中するため、 `polydocs-presentation` の cli/mcp main 関数がやや太る (3-5 つの `Arc::new(SqliteVecStore::new(...))` 列挙)

### 選択肢2: library-docs スタイル (flat、 trait なし)

`polydocs-domain` を作らず、 全 crate がフラットに concrete を直接呼び出す。 Presentation が `polydocs_infrastructure::dal::SqliteVecStore::search(...)` を直接呼ぶ形。 library-docs (Python) の `scripts/{db,index,search}.py` フラット構造に相当する Rust 版。

**メリット:**

- boilerplate ゼロ、 trait + impl の二重定義不要
- code 量最少、 初期実装速度最速
- prototype 段階の OSS には適合

**デメリット:**

- **テスト不能**: SQLite / git2 / candle 等の concrete を直接呼ぶため、 unit test で mock 化できず integration test 必須となり TDD 不能
- **vector backend 切替不可**: sqlite-vec を採用する場合 (RISK-003 で breaking change リスクあり、 [ADR-003](003-sqlite-vec-pin-strategy.md) を参照)、 backend を DuckDB VSS / chromadb に切り替える際に caller 全部 rewrite が必要
- **Layered Architecture 違反**: Presentation (CLI) が Infrastructure (SQLite) を直接呼ぶため、 4 層分離の意義が消える
- **scope 拡大時の負債**: v2 で plugin / multi-backend を追加するとき大規模 refactor になる

### 選択肢3: Hexagonal Architecture (Ports & Adapters の strict 分離)

Domain を中央に置き、 全外部依存を Port (trait) ↔ Adapter (impl) として外周に配置する。 Layered + DIP より strict な依存ルールを敷き、 例えば use case も Port (trait) として定義する。

**メリット:**

- 最も strict な依存制御、 Domain の純粋性は最高水準
- マイクロサービス / マルチ backend / プラグイン拡張に強い
- backend service (REST API、 event-driven system 等) と相性が良い

**デメリット:**

- polydocs は CLI + MCP server 中心の **ローカル単一プロセス** ツールで、 マイクロサービス分割やプラグイン拡張は v1 scope 外。 strict 分離の利得が薄い
- onion-architecture skill が `onion vs layered+DIP` で「backend は onion、 mobile / desktop tool は layered+DIP」 と明記しており、 polydocs は後者に該当
- Use Case を Port 化すると Application 層が空洞化し、 boilerplate がさらに増える

## 決定

**選択肢1 (DIP 厳守 / Interface Ownership Rule)** を採用する。

### 決定理由

- **vector backend 切替可能性が必須要件**: RISK-003 (sqlite-vec breaking change) の mitigation 手段として、 DAL trait による backend 隠蔽が要件定義書 v1.3.0 で明文化されている。 選択肢 2 (flat) ではこの mitigation を実現できず、 RISK-003 が未解決リスクとして残る
- **TDD 厳守との整合**: 設計判断台帳 #15 で「TDD 厳守 (Red-Green-Refactor 100%) + 80%+ coverage」 を確定済。 選択肢 2 ではこの方針が実現不能
- **scope 制約**: polydocs は CLI + 単一プロセス MCP server で、 選択肢 3 (Hexagonal) の strict 分離のオーバーヘッドを正当化する scope を持たない
- **CLAUDE.md / project architecture preference 準拠**: layered-architecture-dip skill が project の architecture preference として登録されており、 選択肢 1 と整合

具体的 trait 一覧 (11 trait、 全て `polydocs-domain` 所有):

| Trait | impl crate (内部 mod) | sync/async | error |
|---|---|---|---|
| `VectorStore` | polydocs-infrastructure (`dal/`) | async | `VectorStoreError` |
| `DocStore` | polydocs-infrastructure (`dal/`) | async | `DocStoreError` |
| `Cloner` | polydocs-infrastructure (`git/`) | async | `ClonerError` |
| `Parser` | polydocs-infrastructure (`parsers/`) | async | `ParserError` |
| `Chunker` | polydocs-domain (Domain 内 impl 例外、 [ADR-002](002-domain-inner-impl-exception.md) 参照) | sync | `ChunkerError` |
| `Embedder` | polydocs-infrastructure (`embed/`) | async | `EmbedderError` |
| `Writer` | polydocs-infrastructure (`dal/`) | async | `WriterError` |
| `GitClient` | polydocs-infrastructure (`git/`) | async | `GitClientError` |
| `PresetRegistry` | polydocs-use-case | sync | `PresetError` |
| `UnitOfWork` | polydocs-infrastructure (`dal/`) | async (GAT + HRTB) | `UnitOfWorkError` |

依存方向 (Cargo workspace、 v3.0.0 改訂で実装後の依存に合わせて更新):

- `polydocs-domain` → (`polydocs-*` 依存なし、 serde / serde_json / thiserror / rayon / async-trait / tokio / url / chrono のみ — ADR-002 §2 allow-list)
- `polydocs-infrastructure` → polydocs-domain (+ rusqlite 0.39、 sqlite-vec の ADR-003 で指定する pin、 pulldown-cmark、 candle-core、 tokenizers、 git2、 lru など)
- `polydocs-use-case` → polydocs-domain (+ serde_yaml、 validator)
- `polydocs-presentation` → polydocs-use-case、 polydocs-domain、 polydocs-infrastructure (composition root として全 Infrastructure concrete を `Arc<dyn Trait>` 経由で inject)。 `[[bin]]` × 2 (cli / mcp) で 2 バイナリを出力する

## 影響・トレードオフ

### ポジティブな影響

- 全 trait に対し mock impl を `tests/` 配置可能、 unit test が DAL から完全分離 → TDD サイクル高速化
- sqlite-vec の breaking change が発生しても `polydocs-infrastructure` の `dal/` mod 内のみで対応 (Domain / UseCase コードは無変更) → RISK-003 mitigation 実現
- Domain 層 (`polydocs-domain`) の純粋性が保たれ、 ロジック理解が容易 (SQLite / candle / git2 等の concrete 知識不要)
- contributor が新 Infrastructure 実装を追加する際の境界が明確 (例: 「`polydocs-infrastructure` 内に `dal_postgres/` mod を追加して PostgreSQL backend を提供」 がコンパクトに実現可能。Layer 増は伴わない)

### ネガティブな影響・受容するトレードオフ

- 全 trait に対し `#[async_trait] impl Trait for Concrete` block が必要で、 trait 1 個あたり 10-30 行の boilerplate
- `UnitOfWork` trait は GAT + HRTB が必要で複雑 (詳細設計書 use-case.md / infrastructure.md §5 参照)、 contributor 学習コスト発生
- composition root (`polydocs-presentation` の cli/mcp main) で全 Infrastructure concrete を inject するため、 main 関数が 30-50 行程度に
- Chunker は純粋ロジックなので Infrastructure 不要だが、 trait + Domain 内 impl の二重定義が boilerplate 化 ([ADR-002](002-domain-inner-impl-exception.md) で例外規約を整理)
- Infrastructure を 1 crate に集約しているため、 `dal/` `parsers/` `embed/` `git/` の各 mod 間で循環依存しないことは手動レビューと `cargo modules` で担保 (crate 境界による機械強制は失われる)

### 影響を受ける文書

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) — RISK-003 (sqlite-vec breaking change) の mitigation 手段として DAL trait 隠蔽が前提。 REQ-NF-040 / §9.1 / §10.1 / RISK-003 の CI matrix の Rust 版数は ADR-001 v3.0.0 追従済 (2026-05-27)
- [基本設計書 v1.4.0](../02-system-design/system-design.md) — §3.1 構成図 / §3.2 crate 依存図 / §4.2 crate 表 / §4.4 SD-002 / §5.1 pipeline / §9.5 DIP 遵守方針 が本 ADR を実装。 §22 / §157 / §682 の Rust 1.88+ / Edition 2024 表記は `rmcp` 1.7.0 の proc-macro dependency に追従済 (2026-05-28)
- [詳細設計書 domain.md v1.3.0](../03-detailed-design/domain.md) — §9 リポジトリインターフェースで全 trait を polydocs-domain 所有として定義
- [詳細設計書 use-case.md v1.3.0](../03-detailed-design/use-case.md) — Per-UC error enum が Domain trait の per-trait error enum と conversion チェーンを持つ
- [詳細設計書 infrastructure.md v1.3.0](../03-detailed-design/infrastructure.md) — 各 Infrastructure crate が trait を import して impl する形を全件記述
- [詳細設計書 acl.md v1.3.0](../03-detailed-design/acl.md) — Adapter pattern で 3 対象 (Parser subprocess / GitHub HTTPS / Embedder) を実装
- `CLAUDE.md` (project root) — アーキテクチャ節で 4 crate 構成 / DIP 絶対ルール / ADR-001 / ADR-002 / ADR-003 を要約。 v3.0.0 改訂で compliance 手段を fitness.sh ベースに差し替えた点を反映する必要あり
- `deny.toml` (project root) — workspace dependency direction の ban-list 化は撤去済。 license / wildcards (workspace path 例外あり) / sources / yanked / duplicates のみを残す

### 遵守 (Compliance)

- 全 PR で `polydocs-domain` の `Cargo.toml` が他 `polydocs-*` crate に依存していないことを **`.claude/hooks/lib/fitness.sh` の `fitness_dip_direction`** が grep で検証する (PostToolUse / Stop hook で発火、 違反は exit 2 でブロック)
- ADR-001 の layer 方向 (use-case と infrastructure は domain のみ依存 / presentation は use-case と domain と infrastructure に依存可) は **`fitness_layer_directions`** が各 crate Cargo.toml を allow-list と突合して検証する
- Infrastructure mod 間 (dal / parsers / embed / git) の循環依存は `cargo modules dependencies --package polydocs-infrastructure` の出力を **`fitness_infra_no_cycle`** が grep で検出する (cargo-modules 0.26+ を dev tool として要求)
- workspace dependency direction を **`cargo deny` の `bans` ルールで表現することは不採用** とする。 cargo-deny 0.19.x は (a) workspace 内 path-dependency を `wildcard` 扱いし、 `allow-wildcard-paths` は `publish = false` クレートにのみ適用される、 (b) `[[bans.deny]]` の `wrappers` は workspace member 自身を ban すると `cargo deny check bans` が落ちる、 という仕様により、 layered architecture の依存方向を素直に表現できない。 cargo-deny は引き続き license / wildcards (workspace path 例外あり) / sources / yanked / duplicates の用途で使用する
- 新 crate 追加時 (例: Layer 横断の shared utility crate) に layered-architecture-dip checklist を実行 (PR template で必須化)

## 関連情報

- [layered-architecture-dip skill](file:///Users/lihs/.claude/skills/layered-architecture-dip/SKILL.md) — Interface Ownership Rule の出典
- [onion-architecture skill](file:///Users/lihs/.claude/skills/onion-architecture/SKILL.md) — backend service 向けの代替パターン (今回不採用、 比較材料)
- Robert C. Martin, "Clean Architecture" (2017) — Dependency Inversion Principle の原典
- [ADR-002: Domain 内 impl 例外規約](002-domain-inner-impl-exception.md) — Chunker / ChunkingService 等を例外的に Domain 内に置く判断 (本 ADR と連動)
- [ADR-003: sqlite-vec pin 戦略](003-sqlite-vec-pin-strategy.md) — DAL trait 隠蔽の動機となった具体リスク (本 ADR の動機)
- `/Users/lihs/workspace/polydocs/.claude/hooks/lib/fitness.sh` — DIP / layer / ADR-002 / sqlite-vec pin / cargo-modules / cargo-deny を 5 本立てで強制する適応度関数の実装

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 (基本設計書 v1.2.0 / 詳細設計書 v1.2.0 の DIP 採用決定を ADR として文書化) |
| 2.0.0 | 2026-05-25 | lihs | 8 crate 構成 → 4 crate 構成 (Layer 名と crate 名を統一: `polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。 旧 `polydocs-cli` / `polydocs-mcp` は `polydocs-presentation` 内の `cli/` `mcp/` mod + `[[bin]]` × 2、 旧 `polydocs-dal` / `polydocs-parsers` / `polydocs-embed` / `polydocs-git` は `polydocs-infrastructure` 内の同名 mod。 DIP CI check 対象を `polydocs-domain/Cargo.toml` に変更。 Infrastructure mod 間の循環依存ガードを compliance に追加 |
| 3.0.0 | 2026-05-27 | lihs | 実装着手 (workspace skeleton + Claude Code hooks + pkfire Taskfile.pkl) に伴い、 (1) 技術前提条件を Rust 1.85+ / Edition 2024 に更新 (元 1.75+ / 2021、 Edition 2024 が Rust 1.85 で stable 化)、 (2) workspace member は全て `publish = false` を前提とすることを明記、 (3) Compliance 旧 3 番目「cargo deny で workspace 内依存方向を ban-list 化」 を撤去し、 `.claude/hooks/lib/fitness.sh` の `fitness_dip_direction` / `fitness_layer_directions` / `fitness_infra_no_cycle` に置き換え (cargo-deny の `bans` は workspace member の path-dependency と layered architecture の依存方向を素直に表現できないため)、 (4) cargo-deny は license / wildcards (workspace path 例外あり) / sources / yanked / duplicates の用途で残すと明記、 (5) Edition 2024 の `async fn in trait` stable 化を踏まえ `#[async_trait]` 併用方針 (`dyn` 互換性のため) を技術前提条件に追記、 (6) 影響を受ける文書に CLAUDE.md と deny.toml を追加。 設計駆動を保つため要件定義書 / 基本設計書 / CLAUDE.md の Rust 版数記述・compliance 記述追従を別 PR の作業項目として残す |

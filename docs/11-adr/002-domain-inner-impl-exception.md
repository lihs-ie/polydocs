---
title: "ADR-002: Domain 内 impl 例外規約 — 純粋ロジックは polydocs-domain 内に置く"
version: "1.1.0"
created: 2026-05-24
last_updated: 2026-05-25
status: accepted
author: lihs
---

# ADR-002: Domain 内 impl 例外規約 — 純粋ロジックは polydocs-domain 内に置く

## ステータス

accepted (詳細設計書 v1.2.0 で実装方針確定)

## コンテキスト

[ADR-001](001-dip-adoption-boundary.md) により、 polydocs は DIP 厳守の Layered Architecture を採用する。 原則として全 trait は Domain crate (`polydocs-domain`) で定義し、 impl は Infrastructure crate (`polydocs-infrastructure`、 内部 mod `dal/` / `parsers/` / `embed/` / `git/` に分割) で実装する。

しかし詳細設計書 v1.2.0 で 5-stage indexing pipeline (Cloner / Parser / Chunker / Embedder / Writer) を整理する際、 **Chunker** (heading-first + token cap 512 + code block intact の chunking 戦略を実行する) が以下の特性を持つことが判明した:

- **純粋ロジック**: 入力 (markdown / mdx / rst / adoc / lhs 解析後の AST or イベント列) と output (`Vec<Chunk>`) が deterministic
- **外部 IO 無し**: SQLite / network / file system / subprocess を一切呼ばない
- **外部依存無し**: pulldown-cmark (Parser stage の出力) や SQLite schema (Writer stage の入力) を知らず、 polydocs-domain の自己完結ロジック
- **stateless**: thread-safe、 reentrant、 deterministic

同様の特性を持つ Domain Service として `ChunkingService` / `StalenessCalculator` (age_days / staleness_band derive) / `HybridSearchService` の RRF score 計算部分などがある。

これらを「DIP 厳守だから別 crate (`polydocs-chunker` 等) に置く」 と機械的に分離すると以下の問題が発生する:

1. **boilerplate 増**: 純粋ロジックなのに `trait Chunker + impl Chunker for DefaultChunker` の二重定義
2. **crate 分割の過剰化**: 4 crate (Layer 1 つ = 1 crate) の workspace 設計が崩れ、純粋ロジック 1 個ずつ別 crate になり workspace が肥大化
3. **学習コスト**: 新 contributor が「なぜ Chunker だけ別 crate に?」 と疑問
4. **テスト容易性は変わらない**: Domain 内 impl でも `mod tests` で十分テスト可能 (external dependency 無いので mock 不要)

詳細設計書 v1.2.0 では「Chunker は純粋ロジックなので polydocs-domain 内 impl で OK」 と判断したが、 この **例外規約を明文化** する必要がある。 そうしないと将来の trait 追加時に「これも純粋っぽいから Domain 内 impl」 が乱用され、 ADR-001 の DIP 厳守原則が形骸化するリスクがある。

### 関連ステークホルダー

- **新 trait 追加する contributor**: trait を別 crate に分離するか Domain 内 impl にするかの判断基準が必要
- **レビュアー**: PR で「Domain 内 impl は例外規約に該当するか」 を機械的に判定する基準が必要

### 技術的前提条件

- Rust の `mod tests` で同 crate 内の private 含む全 item を test 可能
- `trait` と `impl` を同 crate に置いても、 caller が `use polydocs_domain::Chunker` で参照する形に変わりはない

## 検討した選択肢

### 選択肢1: 例外規約あり — 純粋ロジックは Domain 内 impl OK

明示的な 4 条件 (全て満たすこと) を Domain 内 impl の例外規約とする:

1. 外部 IO 無し (SQLite / network / file system / subprocess / OS API を呼ばない)
2. 外部 crate 依存は pure value / pure service に必要な最小限のみ可 (std + serde + serde_json + thiserror + rayon (CPU parallelism) + async-trait / tokio (trait signatures) + url (URL value object parser) + chrono (timestamp value fields) 程度。git2 / candle / rusqlite / rmcp 禁止)
3. stateless かつ deterministic (同入力に対し同出力、 thread-safe、 reentrant)
4. impl 行数が **200 行以下** (これを超えるなら設計を見直し別 crate 分離検討)

該当する trait / Service の例:

- `Chunker` (`ChunkingService` の trait 化) — heading 解析 + token cap + code block intact
- `StalenessCalculator` — `last_updated` (input) + `now()` (input) から `age_days` / `staleness_band` derive (pure)
- `HybridSearchService::reciprocal_rank_fusion` — RRF score 計算ロジック単体 (pure)

該当しない trait の例:

- `VectorStore` (SQLite 呼出) / `DocStore` (SQLite 呼出) / `Cloner` (git2 呼出) / `Parser` (subprocess or pulldown-cmark crate) / `Embedder` (candle 呼出) / `Writer` (SQLite 呼出) / `GitClient` (git2 呼出)

**メリット:**

- 純粋ロジック分の boilerplate 削減 (trait + impl の二重定義不要、 Domain 内 直接 fn / struct で OK)
- crate 数を増やしすぎない (4 crate のままで scope 内収まる)
- contributor の理解コスト最小 (Chunker は Domain にあって当然、 という直感に従う)
- DIP 厳守 (Infrastructure → Domain の依存方向は維持、 Chunker は trait 化された場合でも Domain 所有)

**デメリット:**

- 例外規約の境界線が判断必要 (新 trait が 4 条件に該当するか PR review でチェック必要)
- 「将来 Chunker を 別 backend に切替」 する case では trait 化 + 別 crate 分離の re-design 必要 (v1 scope では発生しないと判断)

### 選択肢2: DIP 厳守の機械適用 — Chunker も polydocs-chunker crate に分離

純粋ロジックも例外なく別 crate に置き、 `polydocs-chunker / polydocs-staleness / polydocs-rrf` 等を新設する。 trait + impl の二重定義を全件適用。

**メリット:**

- DIP 原則の機械的適用、 例外判断不要
- 将来「Chunker を別アルゴリズムに切替」 する case で改修コスト最小

**デメリット:**

- boilerplate 増 (純粋ロジック 3 個 × trait + impl で 30+ 行追加)
- crate 数が 4 → 7+ に膨らみ workspace 管理コスト増 (Layer = crate の対応関係が崩れる)
- 「外部依存が一つも無い純粋関数を別 crate に置く」 設計が contributor に違和感
- v1 scope では Chunker / StalenessCalculator / RRF の backend 切替 use case が存在しない (YAGNI 違反)

### 選択肢3: trait 無し — Chunker は単純 fn / struct として Domain に直置き

trait 化を完全に諦め、 `ChunkingService::new(...).chunk(parsed_doc) -> Vec<Chunk>` のような concrete struct を Domain に置く。 ADR-001 の Interface Ownership Rule からは外れる。

**メリット:**

- 最少 boilerplate (trait なし)
- code 量最少

**デメリット:**

- **テスト容易性低下**: 将来 ChunkingService に「token cap を user 設定で override」 等の機能拡張をするとき、 trait 抽象が無いと caller が直 impl に依存
- ADR-001 の Interface Ownership Rule との混在 (一部は trait 化、 一部は concrete struct) で contributor が混乱
- 5-stage pipeline (Cloner / Parser / Chunker / Embedder / Writer) で 1 つだけ trait なしになり、 pipeline composition の整合性が崩れる

## 決定

**選択肢1 (例外規約あり — 純粋ロジックは Domain 内 impl OK)** を採用する。

### 決定理由

- v1 scope では Chunker / StalenessCalculator / RRF score 計算 の backend 切替 use case が存在しない (YAGNI 原則準拠)
- 選択肢 2 (機械適用) は boilerplate 30+ 行と crate 数 3 増を払う対価として、 v1 では得るものが無い
- 選択肢 3 (trait なし) は pipeline composition の整合性を崩し、 詳細設計書 v1.2.0 の 5-stage trait pipeline 設計と矛盾
- 例外規約を **4 条件を全て満たす** ものに厳格化することで、 「純粋っぽいから例外」 の乱用を防ぐ
- 200 行制限により、 例外 impl が肥大化したら trait 化 + 別 crate 分離を再検討する circuit breaker を内包

### 例外規約の運用

新 trait / Service を Domain 内 impl とする場合、 PR description で以下 4 条件を満たすことを **明示宣言**:

```
[ADR-002 例外規約チェック]
- [ ] 外部 IO 無し (SQLite / network / file system / subprocess / OS API を呼ばない)
- [ ] 外部 crate 依存は pure value / pure service に必要な最小限のみ (std + serde + serde_json + thiserror + rayon + async-trait / tokio + url + chrono 程度)
- [ ] stateless かつ deterministic
- [ ] impl 行数 200 行以下 (現在 N 行)
```

reviewer は 4 条件全てに ✅ が付いていることを確認、 1 つでも該当しないなら trait 化 + 別 crate 分離を要求。

## 影響・トレードオフ

### ポジティブな影響

- Chunker / StalenessCalculator / RRF 等の純粋ロジックの boilerplate 30+ 行削減
- crate 数を 4 で維持、 workspace 管理コスト最小
- contributor の直感 (純粋ロジックは Domain にあって当然) と整合
- PR review で例外規約の機械的チェック (4 条件 ✅ list) が可能

### ネガティブな影響・受容するトレードオフ

- 例外規約の境界線判定が必要 (PR で 4 条件チェックリスト記入を強制)
- 将来「Chunker を別アルゴリズムに切替」 する場合は trait 化 + 別 crate 分離の re-design が必要 (v1 scope では発生しない)
- 「外部依存無し」 の判定で grey zone (例: `time` crate を `now()` 取得に使う = 外部依存と見なすか) がレビュアー判断に委ねられる。`chrono` は Entity の timestamp value field としてのみ許可する

### 影響を受ける文書

- [基本設計書 v1.4.0](../02-system-design/system-design.md) — §5.1 5-stage pipeline 表で「Chunker / polydocs-domain 内 impl」 を明示済、 本 ADR が裏付け
- [詳細設計書 domain.md v1.3.0](../03-detailed-design/domain.md) — §7 ドメインサービス (`HybridSearchService` / `StalenessCalculator` / `ChunkingService`) で純粋ロジック impl を Domain 内に配置
- [詳細設計書 infrastructure.md v1.3.0](../03-detailed-design/infrastructure.md) — §3 リポジトリ実装で Chunker impl が含まれないこと (Domain 内 impl のため) を確認

### 遵守 (Compliance)

- PR template に [ADR-002 例外規約チェック] セクションを追加 (4 条件 checkbox 必須)
- reviewer は 4 条件全 ✅ を確認、 1 つでも欠けるなら trait 化 + 別 crate 分離を要求
- 半期 ごとに polydocs-domain 内の Domain 内 impl をリストアップし、 200 行制限超過チェック (例: `tokei` で行数測定)

## 関連情報

- [ADR-001: DIP 採用境界](001-dip-adoption-boundary.md) — 本 ADR の前提となる原則 (本 ADR は ADR-001 の例外規約)
- [ADR-003: sqlite-vec pin 戦略](003-sqlite-vec-pin-strategy.md) — DAL trait 隠蔽の動機 (Chunker と異なり vector backend は trait 必須)
- Martin Fowler, "Refactoring" — YAGNI (You Aren't Gonna Need It) 原則の出典

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 (詳細設計書 v1.2.0 の Chunker / StalenessCalculator / RRF Domain 内 impl 判断を例外規約として文書化) |
| 1.1.0 | 2026-05-25 | lihs | crate 命名統一に追従 (`polydocs-core` → `polydocs-domain`、 Infrastructure 4 crate → `polydocs-infrastructure` 単一 + 内部 mod `dal/parsers/embed/git`)。 crate 数 8 → 4 に伴う本文表現の修正のみで例外規約の 4 条件と運用は不変 |

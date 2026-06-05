---
title: "ADR-003: sqlite-vec pin 戦略 — stable 採用 + 厳格 pin + DAL trait 隠蔽 + alpha 復帰 trigger"
version: "2.0.0"
created: 2026-05-24
last_updated: 2026-05-27
status: accepted
author: lihs
---

# ADR-003: sqlite-vec pin 戦略 — stable 採用 + 厳格 pin + DAL trait 隠蔽 + alpha 復帰 trigger

## ステータス

accepted (要件定義書 v1.3.0 / 基本設計書 v1.4.0 / 詳細設計書 v1.3.0 / 実装着手 2026-05-27 で確定)

## コンテキスト

polydocs は hybrid 検索 (FTS5 BM25 + 384-dim embedding vector の Reciprocal Rank Fusion) を提供する。 vector backend として `sqlite-vec` crate (Anthropic Engineering の Alex Garcia 氏が開発、 SQLite 拡張形式) を採用する。 採用理由は以下:

1. **SQLite と同一 DB ファイル内**: FTS5 (documents_fts) と vector index (documents_vec) を 1 transaction で同期可能、 integrity 管理が容易
2. **RAM 消費最小**: 20MB 未満、 60,000 chunk 規模の index でも CPU 推論 + 検索可能
3. **install シンプル**: Cargo 経由 `sqlite-vec` crate 1 個追加、 OS 別 binary 配布不要
4. **MIT license**: polydocs 全体の license 制約 (Cargo crate は MIT/Apache-2.0/BSD/MPL-2.0 系のみ embed 可) と整合

sqlite-vec は 2026-05 時点で pre-v1.0 で、 stable 系列 (0.1.7 / 0.1.8 / 0.1.9) と alpha 系列 (0.1.7-alpha.x / 0.1.8-alpha.x / 0.1.10-alpha.x) が並走している。 alpha 採用の利点 (機能先行) と stable 採用の利点 (build 安定性) を比較する必要がある。 以下のリスクが要件定義書 v1.3.0 §11 RISK-003 として明文化されている:

- pre-v1.0 段階で breaking change が発生する可能性 (API シグネチャ / 内部 binary format / extension 関数名等)
- 一部プラットフォーム (例: Windows ARM64) での pre-built binary 未対応
- crate 公開後 1 年未満、 production 採用事例が少ない

代替候補 (DuckDB VSS / chromadb embedded / FAISS 直接 + 自前 metadata 管理) も検討したが、 sqlite-vec を default 採用する判断が基本設計書 v1.2.0 §SD-002 で確定済。

v1.0.0 初版では「**alpha 採用 (`=0.1.10-alpha.4`) + 厳格 pin + DAL trait 隠蔽 + 段階的 stable 移行**」 を採用していた。 採用根拠は 0.1.10-alpha.x にしか含まれない最新機能 (将来 1.0 で stable 化される予定の API) を early-adopt することだった。

しかし v2.0.0 改訂時 (2026-05-27) の実装着手で **`sqlite-vec = "=0.1.10-alpha.4"` の crates.io 配布物に packaging bug が含まれる** ことが判明した。 具体的には `sqlite-vec.c:3772` で `#include "sqlite-vec-diskann.c"` しているがこのファイルが crates.io tarball に同梱されておらず、 `cargo build` が `fatal error: 'sqlite-vec-diskann.c' file not found` で fail する (rustc 1.92 / macOS arm64 / cc 26.4 で再現)。 これは RISK-003 で予期されていた alpha 採用リスクの顕在化に該当する。

本 ADR v2.0.0 では以下を再設計する:

- 採用バージョンを **`=0.1.10-alpha.4` → `=0.1.9` (現時点の stable 最新)** に変更
- 「段階的 stable 移行」 を「初期から stable を採用」 に転換
- 「alpha 復帰 trigger」 を追加 (将来 0.1.10-alpha.x の packaging bug が解消された / 0.2.x stable が出た場合の再評価条件)
- DAL trait 隠蔽 ([ADR-001](001-dip-adoption-boundary.md)) は変更なし

### 関連ステークホルダー

- **開発者**: sqlite-vec の version up を行う際の判断基準が必要
- **レビュアー**: sqlite-vec API 変更を含む PR の検証基準が必要
- **end user**: install 失敗 / runtime crash が起こる環境への degraded mode 案内が必要

### 技術的前提条件

- Cargo.toml で `=x.y.z` 形式の version pin が可能 (`^x.y.z` ではなく厳格 pin)
- DAL trait (`VectorStore`) で sqlite-vec を隠蔽済 ([ADR-001](001-dip-adoption-boundary.md) に従う)、 backend 切替で sqlite-vec 廃止も可能
- 内蔵 eval harness ([REQ-005 / REQ-006](../01-requirements/requirements-specification.md)) で retrieval quality regression を機械検証可能
- workspace 内 [workspace.dependencies] で sqlite-vec を集中管理し、 各 crate は `sqlite-vec = { workspace = true }` で参照する

## 検討した選択肢

### 選択肢1: stable 採用 (`=0.1.9`) + 厳格 pin + DAL trait 隠蔽 + alpha 復帰 trigger

`sqlite-vec` v0.1.9 (現時点の stable 最新) を default vector backend として採用、 Cargo.toml で `sqlite-vec = "=0.1.9"` と **厳格 pin** (caret `^` でなく完全一致)。 [ADR-001](001-dip-adoption-boundary.md) に従い `VectorStore` trait で隠蔽し、 stable 系列の version up (0.1.9 → 0.1.10 stable / 0.2.x / 1.0 等) と alpha 系列への復帰の両 trigger を定義する。

**stable 系列の version up 手順 (0.1.10 stable 以降)**:

1. **発見**: GitHub Release watcher CI (cron / webhook) で sqlite-vec の新 stable リリースを検知 → Cargo.toml の `[workspace.dependencies]` 更新 PR を自動起票
2. **packaging 検証**: PR で `cargo build --workspace` を全 platform (macOS x86_64 / arm64 / Linux x86_64 / arm64 / Windows x86_64) で実行、 crates.io 配布物が完全であることを確認
3. **CI regression**: 内蔵 eval harness (`polydocs eval` 20 質問 benchmark) を実行、 top1 hit rate が現 pin 比で -5pt 以上劣化していないかを check (劣化なら PR block)
4. **manual review**: 旧 → 新の breaking change を CHANGELOG で確認、 API 変更があれば `SqliteVecStore` impl 内のみで対応 (Domain / Use Case コードは無変更で済むことを DIP で担保)
5. **canary deploy**: Cargo.toml 更新 PR merge 前に 1 週間 main branch で nightly eval harness を走らせ regression 監視

**alpha 復帰 trigger (将来 0.1.10-alpha 系列の packaging bug が解消された / 新 alpha 系列が出た場合)**:

1. **packaging fix 確認**: `cargo install sqlite-vec --version 0.1.10-alpha.x --locked` (もしくは PoC project で `cargo build`) が全 CI platform で成功すること。 これが満たされない限り alpha 採用は再開しない
2. **alpha の利得確認**: 当該 alpha が stable に対し提供する機能 (例: HNSW index / metadata filtering / multi-vector support) が polydocs の要件 ([REQ-NF-006](../01-requirements/requirements-specification.md) top1 hit rate 95% target 等) に必要かレビュー
3. **採用判断**: 上記 2 つを満たす場合のみ stable → alpha への pin 切替 PR を起票。 切替時は eval harness 必須 + 1 week canary

**breaking change 緊急対応手順 (任意の version で API 変更が発生時)**:

1. CI の `cargo build` が fail → PR block で main branch を保護
2. `SqliteVecStore` impl のみを修正 (Domain / Use Case コード無変更を確認)
3. eval harness 通過後 release patch (polydocs version bump)

**メリット:**

- alpha の packaging bug を踏まない (RISK-003 顕在化の再発を防ぐ)
- stable 系列なので breaking change 頻度が alpha より低い (semver 厳格運用前提)
- DAL trait 隠蔽により、 万一 sqlite-vec が長期 maintenance に入っても DuckDB VSS / chromadb への移行が `SqliteVecStore` 改変のみで完結 (Domain / Use Case コード無変更)
- 厳格 pin (`=x.y.z`) で意図しない自動 update を防ぎ、 breaking change の影響を予測可能化
- alpha 復帰 trigger を明文化することで、 必要が出た場合の再評価経路を保持

**デメリット:**

- 0.1.10-alpha 系列にしかない先進機能 (将来の HNSW 等) は alpha 復帰 trigger が満たされるまで利用不能
- stable 系列でも pre-v1.0 のため breaking change 可能性ゼロではない (頻度は alpha より低い)
- 厳格 pin により patch 自動取り込み禁止 (security fix の取り込みが遅れる可能性、 watcher CI で検知)

### 選択肢1' (旧採用): alpha 採用 (`=0.1.10-alpha.4`) + 厳格 pin + DAL trait 隠蔽 + 段階的 stable 移行

ADR-003 v1.0.0 で採用した戦略。 0.1.10-alpha.4 を default vector backend として採用し、 stable 1.0 リリース時に切替。

**メリット (再掲):**

- alpha にしかない先進機能を early-adopt 可能
- DAL trait 隠蔽 + 厳格 pin + eval harness の 3 重 mitigation

**デメリット / 不採用理由:**

- **2026-05-27 時点で `sqlite-vec = "=0.1.10-alpha.4"` の crates.io 配布物が build 不可** — `sqlite-vec-diskann.c` 同梱漏れの packaging bug。 これは RISK-003 で予期したアルファ採用リスクの実例
- 当該 packaging bug は alpha 系列の品質保証が不十分であることを示唆しており、 同様の bug が今後の alpha 版でも発生する可能性が高い
- 0.1.10-alpha 系列にしかない機能 (上記) は v1 polydocs の要件達成に必須ではない (FTS5 + flat scan vector の RRF で REQ-NF-006 の top1 hit rate 95% target は到達可能と判断)

### 選択肢2: DuckDB VSS を default 採用 (sqlite-vec 不採用)

DuckDB VSS extension を default vector backend として採用。 DuckDB embedded mode + VSS extension を使う形。

**メリット:**

- DuckDB 1.x 系で stable リリース済 (alpha リスクなし)
- HNSW index で高速 ANN 検索 (sqlite-vec は flat scan)

**デメリット:**

- SQLite (FTS5) と DuckDB の **別 DB に分離** する必要があり、 documents (SQLite) + documents_vec (DuckDB) の同期管理が複雑化、 1 transaction で書けない
- DuckDB の library footprint が SQLite の 5-10 倍 (50MB+)、 single-binary 配布で容量増
- install で DuckDB native library を bundle する必要があり cross-compile 複雑化
- polydocs の規模 (60,000 chunk) で HNSW の利得は限定的 (flat scan で十分 50ms 以内)

### 選択肢3: chromadb embedded を default 採用

chromadb (Python ベースの vector DB) の embedded mode を Rust から呼ぶ。

**メリット:**

- chromadb は production 採用事例多数 (LangChain / LlamaIndex 等の RAG エコシステムで使用)
- metadata + vector を高レベル API で扱える

**デメリット:**

- **Python ランタイム必須** = polydocs single-binary 配布の前提 (Rust 製、 end user は Rust toolchain 不要) と矛盾
- 起動時間が SQLite 比で 5-10 倍遅い
- offline-first の要件と相性悪い (chromadb 公式は network sync を想定)

### 選択肢4: vector backend なし (FTS5 only)

embedding / vector 検索を諦め、 FTS5 BM25 のみで提供。

**メリット:**

- alpha リスクゼロ、 install 最軽量
- library-docs (Python) と同じシンプル構成

**デメリット:**

- hybrid 検索の質的優位性 (top1 hit rate 85% → 95% target、 [REQ-NF-006](../01-requirements/requirements-specification.md)) を実現できず、 polydocs の差別化点が消える
- Context7 / Deepcon との競合で性能劣位、 OSS としての ROI が薄まる

## 決定

**選択肢1 (stable 採用 (`=0.1.9`) + 厳格 pin + DAL trait 隠蔽 + alpha 復帰 trigger)** を採用する。

### 決定理由

- 選択肢 1' (旧採用 alpha) は 2026-05-27 時点で crates.io 配布物の packaging bug により build 不可、 RISK-003 が顕在化した事実から不採用が妥当
- 選択肢 2 (DuckDB VSS) は SQLite と別 DB になり 1 transaction 同期不可、 polydocs の「FTS5 + vector を 1 SQLite ファイルで完結」 の設計思想と整合しない
- 選択肢 3 (chromadb) は Python 依存で single-binary 配布矛盾
- 選択肢 4 (FTS5 only) は hybrid 検索の質的優位性 (REQ-NF-006 top1 hit rate 95% target) を放棄、 OSS 差別化点喪失
- 選択肢 1 (stable) の breaking change リスクは DAL trait 隠蔽 ([ADR-001](001-dip-adoption-boundary.md)) + 厳格 pin + 内蔵 eval harness regression テストで mitigation 可能
- alpha 復帰 trigger を残すことで、 将来 alpha 系列が安定化した場合の再評価経路を確保 (戦略の柔軟性維持)
- sqlite-vec は Alex Garcia 氏 (Anthropic Engineering、 SQLite extension 経験豊富) が積極開発中、 1.0 stable 到達見込み高い

### 採用バージョン pin

```toml
# Cargo.toml (workspace root)
[workspace.dependencies]
sqlite-vec = "=0.1.9"  # 厳格 pin (caret ^ 不可、 ADR-003 参照、 v2.0.0 で alpha → stable 最新へ)

# crates/polydocs-infrastructure/Cargo.toml (dal/ mod 配下で参照)
[dependencies]
sqlite-vec = { workspace = true }
```

### 移行 trigger

**stable 系列 (0.1.10 stable / 0.2.x / 1.0 等)** — `.github/workflows/sqlite-vec-watcher.yml` (cron `0 0 * * 0` weekly):

```yaml
name: sqlite-vec-stable-watcher
on:
  schedule: [{cron: "0 0 * * 0"}]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - name: Check sqlite-vec latest stable version
        run: |
          LATEST=$(cargo search sqlite-vec --limit 5 \
            | awk '$1 == "sqlite-vec" {print $3}' \
            | tr -d '"' \
            | grep -vE '(alpha|beta|rc)' \
            | head -1)
          PINNED=$(grep 'sqlite-vec' Cargo.toml | sed 's/.*"=\?\([^"]*\)".*/\1/' | head -1)
          if [ "$LATEST" != "$PINNED" ]; then
            gh pr create --title "deps: sqlite-vec ${PINNED} → ${LATEST} (stable)" \
              --body "ADR-003 stable 系列の version up 手順を実施。 packaging 検証 + eval harness regression 必須。"
          fi
```

**alpha 復帰 trigger** — `.claude/hooks/lib/fitness.sh` の `fitness_sqlite_vec_pin` が期待値 (`="0.1.9"`) を grep しているため、 alpha への切替は (a) 該当 alpha の packaging fix を CI 全 platform で検証し、 (b) ADR-003 の本節を再改訂して fitness の期待値を更新する両方を行わない限り PR が hook に block される。 これにより「うっかり alpha 戻り」 を防ぐ。

## 影響・トレードオフ

### ポジティブな影響

- v1 から hybrid 検索 (FTS5 + vector) を提供、 top1 hit rate 95% target ([REQ-NF-006](../01-requirements/requirements-specification.md)) に到達可能
- alpha packaging bug を踏まないため、 contributor の build 初動が引っかからない (RISK-003 顕在化の再発防止)
- breaking change リスクを DAL trait 隠蔽 + 厳格 pin + eval harness で 3 重に mitigation
- stable 系列 version up と alpha 復帰の両 trigger が文書化されており、 contributor が手戻りなく実施可能
- 万一 sqlite-vec が long-term unmaintained に陥っても backend 切替 (DuckDB VSS / chromadb / FAISS) が `SqliteVecStore` 改変のみで完結

### ネガティブな影響・受容するトレードオフ

- 0.1.10-alpha 系列にしかない先進機能 (HNSW index / metadata filtering / multi-vector support 等) は alpha 復帰 trigger が満たされるまで利用不能。 v1 要件達成には不要と判断
- stable 系列も pre-v1.0 のため breaking change 可能性ゼロではない (頻度は alpha より低い、 mitigation は CI による fast feedback)
- 厳格 pin により sqlite-vec の security patch 自動取り込み禁止 (手動更新が必要、 watcher CI で検知)
- sqlite-vec の long-term unmaintained リスクが発生した場合、 backend 切替検証コスト (DuckDB VSS / chromadb の eval harness 通過確認) が発生する可能性
- end user は polydocs install 時に sqlite-vec extension が動作しない環境 (Windows ARM64 等の未対応 platform) に遭遇する可能性 → degraded mode (`--no-vector`) で FTS5 only 案内

### 影響を受ける文書

v2.0.0 改訂で pin 値が `=0.1.10-alpha.4` → `=0.1.9` に変更されたため、 以下のドキュメントは追従更新が必要 (別 PR の作業項目とする):

- [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) — §11 RISK-003 で「sqlite-vec の crate version を厳格 pin (Cargo.toml の `=x.y.z`)」 と書く文言は変更不要。 具体的 pin 値は本 ADR を引用する形なので連動更新
- [基本設計書 v1.4.0](../02-system-design/system-design.md) — §3 / §4.2 / §4.4 SD-002 / §SD-005 等で `=0.1.10-alpha.4` を明示している箇所を `=0.1.9` に更新。 §SD-002 の「最新 stable 0.1.9 ではなく 0.1.10-alpha.4 を採用する理由は ADR-003 を参照」 という記述は逆転 (「0.1.10-alpha.4 ではなく stable 最新 0.1.9 を採用する理由は ADR-003 を参照」)
- [DB 設計書](../05-database-design/database-design.md) — §54 / §302 / §601 / §607 の `=0.1.10-alpha.4` 表記を更新
- [詳細設計書 infrastructure.md v1.3.0](../03-detailed-design/infrastructure.md) — §224 / §508 / §727 の `=0.1.10-alpha.4` 表記を更新
- [インフラ設計書](../08-infrastructure-design/infrastructure-design.md) — §311 / §314 / §374 / §381 の `=0.1.10-alpha.4` 表記を更新
- [ADR-001: DIP 採用境界](001-dip-adoption-boundary.md) — DAL trait 隠蔽の根拠 (本 ADR の前提)、 v3.0.0 改訂で本 ADR を引用する形に整合済
- `CLAUDE.md` (project root) — アーキテクチャ節で `ADR-003 (sqlite-vec pin)` と参照しているが、 具体 pin 値の記述は無いので追従不要 (本 ADR を引用する慣習を維持)
- `Cargo.toml` (workspace root) — `[workspace.dependencies]` の sqlite-vec を `=0.1.9` に変更済 (実装着手 2026-05-27)
- `.claude/hooks/lib/fitness.sh` — `fitness_sqlite_vec_pin` の期待値を `="0.1.9"` に変更済 (実装着手 2026-05-27)

### 遵守 (Compliance)

- Cargo.toml の `sqlite-vec = "=0.1.9"` 行を Claude Code hooks の `fitness_sqlite_vec_pin` が grep check (PostToolUse / Stop で発火、 caret `^` への変更や別 version への変更を hook が exit 2 で block)
- `sqlite-vec = { workspace = true }` 形式の indirection は許容 (workspace root の `[workspace.dependencies]` で pin されていることを fitness 関数が検証)
- nightly cron で 内蔵 eval harness (`polydocs eval` 20 質問 benchmark) を実行、 top1 hit rate が baseline (85% → polydocs 目標 95%) から -5pt 以上劣化したら Slack / GitHub Issue 通知
- sqlite-vec GitHub release watcher CI を設定、 stable 系列の新 version を検知時に PR 自動起票 (上記 yaml、 alpha は除外)
- alpha 復帰 trigger は本 ADR を再改訂しない限り発動しない (fitness が `="0.1.9"` を期待値として hardcode、 ADR 改訂と fitness 更新を一体で行う運用)
- alternative backend 候補 (DuckDB VSS / chromadb) の skeleton trait 適合確認を年 1 回実施

## 関連情報

- [sqlite-vec GitHub](https://github.com/asg017/sqlite-vec) — Alex Garcia 氏の repository、 開発活発度確認
- [sqlite-vec releases](https://github.com/asg017/sqlite-vec/releases) — stable / alpha 系列の把握、 watcher CI の source of truth
- [ADR-001: DIP 採用境界](001-dip-adoption-boundary.md) — DAL trait 隠蔽の原則 (本 ADR の前提)
- [ADR-002: Domain 内 impl 例外規約](002-domain-inner-impl-exception.md) — Chunker 等の例外 (本 ADR の VectorStore は trait 厳守、 例外規約に該当しない)
- [要件定義書 v1.3.0 §11 RISK-003](../01-requirements/requirements-specification.md) — 本 ADR の mitigation 対象リスク (v2.0.0 改訂は当該リスクの顕在化を契機としている)
- DuckDB VSS extension docs ([duckdb.org/docs/extensions/vss](https://duckdb.org/docs/extensions/vss)) — 代替候補 1
- chromadb embedded docs — 代替候補 2 (Python 依存で v1 採用せず)
- `/Users/lihs/workspace/polydocs/.claude/hooks/lib/fitness.sh` (関数 `fitness_sqlite_vec_pin`) — 期待値 `="0.1.9"` を grep ベースで強制する実装

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 (要件定義書 v1.3.0 RISK-003 + 基本設計書 v1.2.0 SD-002 + 詳細設計書 v1.2.0 infrastructure.md の sqlite-vec alpha 採用判断を ADR として文書化) |
| 1.0.1 | 2026-05-25 | lihs | crate 命名統一に追従 (`polydocs-dal` → `polydocs-infrastructure` の `dal/` mod)。 戦略本体に変更なし、 path 参照のみ修正 |
| 2.0.0 | 2026-05-27 | lihs | RISK-003 (sqlite-vec alpha breaking change) が `=0.1.10-alpha.4` の crates.io packaging bug (`sqlite-vec-diskann.c` 同梱漏れ → `cargo build` fail) として顕在化したことを受け、 (1) タイトルを「alpha 採用 + 厳格 pin + DAL trait 隠蔽 + 段階的 stable 移行」 → 「**stable 採用 + 厳格 pin + DAL trait 隠蔽 + alpha 復帰 trigger**」 に変更、 (2) 採用 pin 値を `=0.1.10-alpha.4` → `=0.1.9` (現時点 stable 最新) に変更、 (3) 旧 v1.0.0 採用案を「選択肢 1' (旧採用)」 として残し packaging bug を不採用理由として記録、 (4) 「stable 系列 version up trigger」 + 「alpha 復帰 trigger」 の 2 トリガを分離して定義、 (5) workspace.dependencies での集中管理形式 (`sqlite-vec = { workspace = true }`) に追従、 (6) Compliance を Claude Code hooks の `fitness_sqlite_vec_pin` ベースに変更。 設計駆動を保つため基本設計書 / DB 設計書 / infrastructure 系設計書の pin 値追従更新は別 PR の作業項目として残す |

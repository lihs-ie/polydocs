---
title: インフラストラクチャ設計書 — polydocs
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# インフラストラクチャ設計書 — polydocs

## 1. はじめに

### 1.1 目的

本文書は polydocs の CI/CD パイプライン・ビルド設計・配布パイプライン・クロスコンパイル・Homebrew tap・nightly cron・監視/観測・capacity 計画を定義する。OSS ツールとして 5 プラットフォームへの高品質バイナリ配布と、コントリビューターが安心して PR を送れる CI 環境の構築を目的とする。

### 1.2 設計判断台帳 v3 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 11 | **PR: 5 platform × stable = 5 jobs / nightly: 5 platform × 3 OS 世代 × 3 Rust = 最大 25 jobs** | §3 CI/CD 構成 |
| 12 | **cargo-dist** (release + cross-compile + Homebrew tap + crates.io publish を一括) | §5 配布パイプライン |
| 13 | **GHA native runner** (全 5 platform を native build、cargo-dist default) | §6 Cross-compile |

### 1.3 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [基本設計書 v1.4.0](../02-system-design/system-design.md) | SD-001〜013、4 crate、技術スタック |
| 上流 | [テスト仕様書](../07-test-specification/test-specification.md) | cargo-llvm-cov、coverage gate、nightly eval |
| 上流 | [DB 設計書](../05-database-design/database-design.md) | rusqlite_migration、schema_version |
| 上流 | [API 仕様書](../04-api-specification/api-specification.md) | semver policy、CLI exit codes |
| 参照 | [セキュリティ設計書](../09-security-design/security-design.md) | cargo-audit、SBOM、Dependabot |

---

## 2. インフラ概要

### 2.1 CI/CD 全体像

```mermaid
flowchart TD
    PR["Pull Request\n(feature / fix / chore)"] --> CI_PR["PR CI\n5 platform × stable\n= 5 jobs"]

    CI_PR --> Check["fmt + clippy\n+ test\n+ llvm-cov"]
    Check --> Coverage{"coverage\n≥ 80%?"}
    Coverage -->|No| Block["PR Block"]
    Coverage -->|Yes| Merge["Merge to main"]

    Merge --> Tag["git tag v1.x.0\n(semver)"]
    Tag --> Release["cargo-dist Release\n5 platform binaries + 2 binary\n(polydocs-presentation)\n+ Homebrew tap\n+ crates.io"]

    subgraph Nightly["Nightly Cron (02:00 UTC)"]
        N1["5 platform × 3 OS × 3 Rust\n最大 25 jobs"]
        N2["Eval Harness\n5 library × 25 questions"]
        N3["cargo-audit\n(RustSec advisory)"]
        N4["sqlite-vec\nstability watcher"]
    end

    Merge --> Nightly
```

### 2.2 技術スタック

| ツール | バージョン | 役割 |
|---|---|---|
| Rust | stable 最新 (MSRV 1.75) | コンパイル言語 |
| cargo-dist | latest | リリース自動化 |
| cargo-llvm-cov | latest | LLVM coverage |
| cargo-audit | latest | 脆弱性スキャン |
| cargo-cyclonedx | latest | SBOM 生成 |
| GitHub Actions | — | CI/CD ランナー |
| Codecov | — | coverage ダッシュボード |

---

## 3. CI/CD 構成

### 3.1 INF-001: PR CI matrix (論点 11)

PR をオープン / 更新するたびに以下 5 jobs が並列実行される。

| job | platform | runner | Rust |
|---|---|---|---|
| `ci-linux-x86_64` | Linux x86_64 | `ubuntu-24.04` | stable (最新) |
| `ci-linux-arm64` | Linux arm64 | `ubuntu-24.04-arm` | stable (最新) |
| `ci-macos-x86_64` | macOS x86_64 | `macos-13` | stable (最新) |
| `ci-macos-arm64` | macOS arm64 | `macos-15` | stable (最新) |
| `ci-windows-x86_64` | Windows x86_64 | `windows-2025` | stable (最新) |

各 job のステップ:

```
1. actions/checkout
2. dtolnay/rust-toolchain (stable)
3. Swatinem/rust-cache
4. cargo fmt --check
5. cargo clippy --all-targets -- -D warnings
6. cargo test --all
7. [Linux x86_64 のみ] cargo llvm-cov --workspace --lcov --output-path lcov.info
8. [Linux x86_64 のみ] Codecov upload
```

> coverage 計測は `ci-linux-x86_64` job のみで実行する。macOS runner は Linux の 10 倍のコストのため、5 platform すべてで重複計測しない (HIGH-9 対応)。

PR マージブロック条件:
- いずれか 1 job が失敗
- coverage < 80% (workspace) または < 80% (polydocs-domain / polydocs-use-case)

### 3.2 INF-002: nightly CI matrix (論点 11)

毎日 02:00 UTC に `main` ブランチで実行。最大 25 jobs。

| Rust | Linux x86_64 | Linux arm64 | macOS x86_64 | macOS arm64 | Windows x86_64 |
|---|---|---|---|---|---|
| stable (最新) | ✓ | ✓ | ✓ | ✓ | ✓ |
| stable-1 (前) | ✓ | ✓ | ✓ | ✓ | ✓ |
| 1.75.0 (MSRV) | ✓ | ✓ | ✓ | ✓ | ✓ |

MSRV 確認のため `Cargo.toml` で `rust-version = "1.75"` を宣言し、`cargo check` で検証。

#### nightly job DAG

matrix 25 jobs が全て通過した後、以下を順次 (直列) 実行する。

```mermaid
flowchart TD
    Matrix["nightly matrix\n25 jobs (5 platform × 3 Rust)"] --> AllPass{"全 25 jobs PASS?"}
    AllPass -->|No| Fail["Nightly FAIL\n(GitHub Issue 自動作成)"]
    AllPass -->|Yes| Eval["eval harness\n(INF-003: polydocs eval)"]
    Eval --> Audit["cargo-audit\n(INF-015: RustSec)"]
    Audit --> Watcher["sqlite-vec stability watcher\n(INF-013: weekly check)"]
    Watcher --> Pass["Nightly PASS"]
```

### 3.3 INF-003: nightly eval harness

nightly cron の追加ステップとして eval 実行。

```yaml
- name: Run eval harness
  run: cargo run --bin polydocs -- eval --format json > eval-results.json
- name: Upload eval results
  uses: actions/upload-artifact@v4
  with:
    name: eval-results-${{ github.run_id }}
    path: eval-results.json
- name: Assert top1 >= 0.95
  run: |
    top1=$(jq '.top1_hit_rate' eval-results.json)
    python3 -c "assert $top1 >= 0.95, f'top1={$top1} < 0.95'"
```

nightly eval 失敗時は GitHub Issue を自動作成 (`gh issue create`)。

### 3.4 INF-004: CI workflow ファイル構成

```
.github/
├── workflows/
│   ├── ci.yml          # PR CI (INF-001)
│   ├── nightly.yml     # nightly matrix + eval + audit (INF-002/003)
│   └── release.yml     # cargo-dist release (INF-005)
└── dependabot.yml      # Dependabot 設定
```

---

## 4. ビルド設計

### 4.1 cargo workspace 構成

```
polydocs/                                # workspace root
├── Cargo.toml                          # [workspace] members = [...]
├── polydocs-domain/                    # domain layer (trait + entity + service)
├── polydocs-use-case/                  # application layer (use cases + DTO)
├── polydocs-presentation/              # presentation layer (2 bin: cli/ + mcp/)
│   ├── src/cli/                        # CLI subcommand (bin: polydocs)
│   ├── src/mcp/                        # MCP server (bin: polydocs-mcp)
│   └── Cargo.toml
├── polydocs-infrastructure/            # infrastructure layer (4 modules)
│   ├── src/dal/                        # SQLite/FTS5/sqlite-vec
│   ├── src/git/                        # git2
│   ├── src/embed/                      # candle embedder
│   ├── src/parsers/                    # md/mdx/rst/adoc/lhs
│   └── Cargo.toml
└── Cargo.toml (workspace)
```

### 4.2 INF-005: cargo features

| feature | デフォルト | 説明 |
|---|---|---|
| `vector` | disabled | sqlite-vec extension を有効化。embedding + ANN search が利用可能 |
| `asciidoc` | disabled | asciidoctor subprocess adapter を有効化 (DD-201) |
| `rst` | disabled | docutils subprocess adapter を有効化 (DD-202) |

`polydocs add --no-embed` は `vector` feature の有無に関わらず embedding をスキップする (runtime flag)。Homebrew / cargo-dist 配布バイナリはデフォルトで `vector` + `asciidoc` + `rst` を有効化してビルドする。

### 4.3 INF-006: リリースバイナリサイズ目標

| 構成 | 目標サイズ | 備考 |
|---|---|---|
| `vector` 有効 (all features) | ≤ 50 MB | candle + onnx model bundle 込み |
| `vector` 無効 | ≤ 10 MB | FTS5 のみ。依存が大幅減 |

サイズ最適化設定 (`Cargo.toml` release profile):

```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = true
```

---

## 5. 配布パイプライン

### 5.1 cargo-dist 概要 (論点 12)

cargo-dist (axodotdev 製) を使用してリリース全工程を自動化する。

```mermaid
sequenceDiagram
    participant Dev as Developer
    participant GHA as GitHub Actions
    participant Dist as cargo-dist
    participant GH as GitHub Release
    participant Brew as Homebrew tap
    participant Crates as crates.io

    Dev->>GHA: git tag v1.0.0 && git push --tags
    GHA->>Dist: cargo dist build
    Dist->>GHA: 5 platform binaries + checksums
    GHA->>GH: upload binaries + SBOM + release notes
    Dist->>Brew: PR to homebrew-polydocs (formula update)
    Dist->>Crates: cargo publish
    GH-->>Dev: GitHub Release published
```

### 5.2 INF-007: cargo-dist 設定 (`Cargo.toml`)

```toml
[workspace.metadata.dist]
cargo-dist-version = "0.24.0"
targets = [
  "x86_64-unknown-linux-gnu",
  "aarch64-unknown-linux-gnu",
  "x86_64-apple-darwin",
  "aarch64-apple-darwin",
  "x86_64-pc-windows-msvc",
]
install-updater = true
github-release = true
publish-jobs = ["cargo"]
tap = "lihs-ie/homebrew-polydocs"
formula = "polydocs"

[[bin]]
name = "polydocs"
path = "crates/polydocs-presentation/src/cli/main.rs"

[[bin]]
name = "polydocs-mcp"
path = "crates/polydocs-presentation/src/mcp/main.rs"
```

### 5.3 INF-008: 5 platform バイナリ一覧

| target triple | アーキテクチャ | OS | runner |
|---|---|---|---|
| `x86_64-unknown-linux-gnu` | x86_64 | Linux (glibc 2.31+) | ubuntu-24.04 |
| `aarch64-unknown-linux-gnu` | arm64 | Linux (glibc 2.31+) | ubuntu-24.04-arm |
| `x86_64-apple-darwin` | x86_64 | macOS 13+ | macos-13 |
| `aarch64-apple-darwin` | Apple Silicon | macOS 14+ | macos-15 |
| `x86_64-pc-windows-msvc` | x86_64 | Windows 2019+ | windows-2025 |

### 5.4 INF-009: リリース成果物一覧

| 成果物 | 説明 |
|---|---|
| `polydocs-v{ver}-{target}.tar.gz` | 各 platform バイナリ |
| `polydocs-v{ver}-{target}.tar.gz.sha256` | SHA256 チェックサム |
| `polydocs-v{ver}.sbom.cdx.json` | CycloneDX 1.5 SBOM |
| `CHANGELOG.md` | バージョン別変更履歴 |

---

## 6. Cross-compile (論点 13)

### 6.1 GHA native runner 採用理由

polydocs は sqlite-vec (native extension) を動的リンクするため、cross-compile ツールチェーン (cross-rs 等) では sqlite-vec の native build が複雑になる。GHA native runner を使用することで:

- sqlite-vec の native ビルドが straightforward
- cargo-dist のデフォルト設定がそのまま使える
- MSVC toolchain / Apple SDK の正規ライセンス問題を回避

### 6.2 INF-010: sqlite-vec リンク設計 (ADR-003 参照)

sqlite-vec は loadable extension (.so / .dylib / .dll) による動的ロードではなく、`polydocs-infrastructure` crate (内部 `dal/` mod が利用) の **Cargo dependency として静的リンク**する (ADR-003 決定)。これにより end user の SQLite バージョンへの依存がなくなり、単一バイナリ配布で確実に動作する。

```toml
# polydocs-infrastructure/Cargo.toml (dal/ mod)
[dependencies]
rusqlite = { version = "0.39", features = ["bundled"] }
sqlite-vec = "=0.1.9"  # 厳格 pin (ADR-003 v2.0.0、 stable 採用)
```

> `rusqlite 0.39` と `sqlite-vec 0.1.9` の互換性が確認済み (基本設計書 §4.3 参照)。 旧版 `=0.1.10-alpha.4` は crates.io 配布物の packaging bug (`sqlite-vec-diskann.c` 同梱漏れ) のため不採用 (ADR-003 v2.0.0)。

Windows では MSVC リンカーが必要なため `windows-2025` runner を使用する。

### 6.3 INF-011: Linux arm64 runner

`ubuntu-24.04-arm` は GitHub-hosted runner (2024 年 GA)。Linux arm64 native build に使用。従来の QEMU エミュレーション不要。

---

## 7. Homebrew tap 構成

### 7.1 INF-012: homebrew-polydocs リポジトリ

- **リポジトリ**: `https://github.com/lihs-ie/homebrew-polydocs`
- **formula パス**: `Formula/polydocs.rb`
- cargo-dist が release 時に自動 PR を送る

### 7.2 formula テンプレート (cargo-dist 自動生成)

```ruby
class Polydocs < Formula
  desc "Local docs context provider for AI coding agents"
  homepage "https://github.com/lihs-ie/polydocs"
  version "1.0.0"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/lihs-ie/polydocs/releases/download/v1.0.0/polydocs-v1.0.0-aarch64-apple-darwin.tar.gz"
      sha256 "<sha256>"
    else
      url "https://github.com/lihs-ie/polydocs/releases/download/v1.0.0/polydocs-v1.0.0-x86_64-apple-darwin.tar.gz"
      sha256 "<sha256>"
    end
  end

  def install
    bin.install "polydocs"
    bin.install "polydocs-mcp"
  end

  test do
    system "#{bin}/polydocs", "--version"
  end
end
```

### 7.3 インストール手順

```bash
brew tap lihs-ie/polydocs
brew install polydocs
```

---

## 8. watcher / nightly cron

### 8.1 INF-013: sqlite-vec stability watcher

sqlite-vec は `0.1.9` (stable 最新) に厳格 pin している (ADR-003 v2.0.0)。nightly cron で **stable 系列** の新バージョンリリースを検知し、テストが通る場合は Dependabot PR を作成する。 alpha 系列は ADR-003 の「alpha 復帰 trigger」 を満たすまで自動 PR の対象から除外する。

```yaml
# .github/workflows/nightly.yml (抜粋)
- name: Check sqlite-vec latest stable version
  run: |
    LATEST=$(cargo search sqlite-vec --limit 5 \
      | awk '$1 == "sqlite-vec" {print $3}' \
      | tr -d '"' \
      | grep -vE '(alpha|beta|rc)' \
      | head -1)
    PINNED="0.1.9"
    if [ "$LATEST" != "$PINNED" ]; then
      echo "sqlite-vec $LATEST (stable) available (pinned: $PINNED)"
      gh issue create --title "sqlite-vec $LATEST (stable) available" \
        --body "Run test suite (incl. eval harness) with new version before unpinning. See ADR-003 stable 系列 version up trigger."
    fi
```

### 8.2 INF-014: Dependabot 設定

```yaml
# .github/dependabot.yml
version: 2
updates:
  - package-ecosystem: cargo
    directory: "/"
    schedule:
      interval: weekly
      day: monday
    ignore:
      # sqlite-vec は厳格 pin のため Dependabot から除外 (ADR-003)
      - dependency-name: "sqlite-vec"
    labels:
      - "dependencies"
      - "rust"
```

### 8.3 INF-015: cargo-audit (nightly)

```yaml
- name: cargo-audit
  run: cargo audit --deny warnings
```

RustSec advisory DB に登録された CVE が検出された場合、nightly が fail し GitHub Issue を自動作成する (セキュリティ設計書 §11 参照)。

---

## 9. 監視 / 観測

### 9.1 INF-016: polydocs metrics endpoint

`polydocs metrics --format prometheus` で Prometheus exposition format を標準出力に出力する。ユーザーがローカルで Prometheus + Grafana を起動する場合に利用できる (オプション機能)。

```
# HELP polydocs_search_total Total number of search requests
# TYPE polydocs_search_total counter
polydocs_search_total 1234

# HELP polydocs_search_latency_ms Search latency in milliseconds
# TYPE polydocs_search_latency_ms histogram
polydocs_search_latency_ms_bucket{le="50"} 980
polydocs_search_latency_ms_bucket{le="100"} 1200
polydocs_search_latency_ms_bucket{le="200"} 1230
polydocs_search_latency_ms_bucket{le="+Inf"} 1234
polydocs_search_latency_ms_sum 87420
polydocs_search_latency_ms_count 1234
```

### 9.2 INF-017: metrics_events テーブル

metrics は `metrics_events` テーブル (DB 設計書 DB-006) に記録される。24 時間超のレコードは nightly cron で削除する。

```sql
-- nightly cleanup (DB 設計書 DB-006: 列名は timestamp)
DELETE FROM metrics_events WHERE timestamp < datetime('now', '-24 hours');
```

### 9.3 INF-018: Codecov ダッシュボード

PR ごとに cargo-llvm-cov → LCOV → Codecov に coverage をアップロードする。Codecov が `codecov.yml` の threshold (`80%`) を下回る場合は PR にコメントを追加し、Status Check を fail にする。

```yaml
# codecov.yml
coverage:
  status:
    project:
      default:
        target: 80%
        threshold: 1%
    patch:
      default:
        target: 80%
```

---

## 10. capacity 計画

### 10.1 INF-019: GHA runner cost 試算

#### PR CI (INF-001)

| runner | 分/job | 単価 (USD/分) | 推定 PR 数/月 | 月額 |
|---|---|---|---|---|
| ubuntu-24.04 (x86_64) | 8 分 | $0.008 | 200 | $12.80 |
| ubuntu-24.04-arm | 8 分 | $0.008 | 200 | $12.80 |
| macos-13 (x86_64) | 12 分 | $0.08 | 200 | $192.00 |
| macos-15 (arm64) | 12 分 | $0.08 | 200 | $192.00 |
| windows-2025 | 10 分 | $0.016 | 200 | $32.00 |
| **PR CI 合計** | | | | **~$441.60/月** |

#### nightly CI (INF-002)

| 構成 | 分/job | jobs | 日数/月 | 月額 |
|---|---|---|---|---|
| Linux x86_64 (3 Rust) | 15 分 × 3 | 3 | 30 | $10.80 |
| Linux arm64 (3 Rust) | 15 分 × 3 | 3 | 30 | $10.80 |
| macOS x86_64 (3 Rust) | 20 分 × 3 | 3 | 30 | $144.00 |
| macOS arm64 (3 Rust) | 20 分 × 3 | 3 | 30 | $144.00 |
| Windows x86_64 (3 Rust) | 18 分 × 3 | 3 | 30 | $25.92 |
| **nightly 合計** | | | | **~$335.52/月** |

> macOS runner は Linux の 10 倍の単価のため、コスト全体の大半を占める。OSS 公開リポジトリは GitHub Actions の無料枠 (public repo: 無制限) が適用されるため、**実質コスト $0**。
>
> **private repo に切り替えた場合の参考値**: PR CI ~$441.60/月 + nightly CI ~$335.52/月 = 月額約 **$777/月**。無料枠 (月 2000 分 Linux / 月 200 分 macOS) 超過時の費用試算として参考にすること。月 1000+ PR 規模になった場合は self-hosted runner への移行を検討する。

### 10.2 INF-020: GHA free tier 制約

| 区分 | 制限 |
|---|---|
| Public repo | CI 時間・ストレージ共に **無制限** |
| Private repo | 月 2000 分 (Linux) / 月 200 分 (macOS) |

polydocs は OSS (MIT ライセンス) として public repo で管理するため、GHA 無料枠の実質的な制約はない。

### 10.3 INF-021: storage 計画

| 成果物 | サイズ概算 | 保存場所 |
|---|---|---|
| 5 platform binaries × リリース | ~50 MB × 5 = 250 MB | GitHub Release |
| SBOM (cdx.json) | ~500 KB | GitHub Release |
| Codecov coverage data | ~10 KB/PR | Codecov |
| eval results artifacts | ~100 KB/nightly | GHA artifacts (30日保持) |

GitHub Release ストレージは OSS repo で無制限。GHA artifacts は 30 日で自動削除。

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review CRITICAL 8 + HIGH 13 + MEDIUM 5 反映: [CRITICAL-1] §4.1 cargo workspace crate 名を正規 8 crate (polydocs-dal/-embed/-parsers/-git) に統一 (旧: polydocs-sqlite/-candle/-acl)。[CRITICAL-8] §6.2 sqlite-vec をloadable extension ではなく静的リンク (ADR-003 決定) に統一、Cargo.toml 例を polydocs-dal へ修正。[CRITICAL-4] §9.2 metrics_events cleanup SQL の `created_at` → `timestamp` に修正 (DB 設計書 DB-006 整合)。[HIGH-8] §3.2 末尾に nightly job DAG (mermaid flowchart) 追加。[HIGH-9] §3.1 coverage 計測を Linux x86_64 のみに限定。[MEDIUM-5] §10.1 cost 試算に private repo 切替時参考値を追記。 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review 反映 (本 file への直接変更なし): version bump のみ。関連変更は 07 TST / 09 SEC を参照。status: review (iter 3 reviewer 待ち) |
| 1.3.0 | 2026-05-25 | lihs | crate 命名統一に追従: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。旧 polydocs-cli/mcp は `polydocs-presentation` crate の `[[bin]]` × 2 として `polydocs` と `polydocs-mcp` バイナリを出力。§4.1 workspace 構成を 4 層 4 crate に集約。§5.2 cargo-dist config に `[[bin]]` 定義を追加。§6.2 sqlite-vec リンク crate 参照を dal/ mod に修正 (rusqlite 0.39 に更新)。§7.2 Homebrew formula に `polydocs-mcp` バイナリ install を追加。関連ファイル: ADR-001 v2.0.0 (infrastructure-design v1.3.0) / security-design v1.3.0。 |

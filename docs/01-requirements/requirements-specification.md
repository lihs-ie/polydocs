---
title: 要件定義書 — polydocs (docs context provider)
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-24
status: approved
author: lihs
---

# 要件定義書 — polydocs (docs context provider)

## 1. 目的

### 1.1 背景と課題

AI coding agent (Claude Code / Cursor / Codex / Cline 等) の品質はドキュメントコンテキストの質に強く依存する。既存 OSS である [um1b/library-docs](https://github.com/um1b/library-docs) を対象に実施した評価 (20 質問 × 5 library、Opus LLM-as-judge) では、ドキュメントコンテキストを付与した場合のエージェント回答精度が baseline (訓練データのみ) と比較して以下の改善を示した:

| 指標 | コンテキストあり | Baseline | 改善幅 |
|---|---|---|---|
| accuracy (0-5) | 5.00 | 4.65 | **+0.35** |
| completeness (0-5) | 4.95 | 4.30 | **+0.65** |
| hallucination_risk (0-5) | 0.05 | 0.45 | **-0.40** |
| top1 hit rate (retrieval) | 85% (17/20) | — | — |
| avg latency (offline SQLite) | 51ms | — | — |

この評価はドキュメントコンテキスト提供そのものの有効性を実証している。一方で同評価は library-docs の重大な gap も露わにした:

- **拡張子制限**: `.md`/`.mdx` のみ対応。Haskell servant (`.rst`/`.lhs` 主体) は実質 index 不可
- **preset 陳腐化**: prisma preset の `content` パスが実際の `apps/docs/content` と不一致 (5 件中 1 件で bug)
- **FTS5 keyword notch**: `Bun.serve` や `:>` 等の記号キーワードで syntax error または 0 件返却
- **手動 update**: docs 更新時のユーザーによる手動 `git pull` + re-index が必須
- **MCP 非対応**: Claude Code 専用 CLI。Cursor / Codex / Cline / GPT 系 IDE で利用不可
- **セマンティック検索なし**: embedding なし、概念検索は keyword 一致のみ

### 1.2 目的

本プロジェクト **polydocs** は上記 gap を解消し、以下を達成する次世代 documentation context provider を OSS として構築する:

1. **精度向上**: v1 では top1 hit rate を FTS5 only baseline 比 **+5pt 以上**改善し、95% 以上の達成主張は v1.1+ に延期する (FTS5 + embedding ハイブリッド検索による)
2. **多形式対応**: `.md`/`.mdx`/`.rst`/`.adoc`/`.lhs` を v1 対象とし、Haskell エコシステム (servant / Yesod / persistent docs 等) を初めて index 可能にする
3. **標準 MCP プロトコル対応**: Claude Code / Cursor / Codex / Cline / Anthropic SDK 等から統一的に利用可能にする
4. **オフライン優先**: 既存 library-docs の 51ms latency を維持しつつ、ネットワーク完全遮断環境でも動作する
5. **自動同期**: docs 更新を自動検知・差分 index し、ユーザーの手動作業を排除する

### 1.3 Context7 / Deepcon との位置付け

| | polydocs | Context7 (Upstash) | Deepcon |
|---|---|---|---|
| 動作環境 | ローカル + オフライン | SaaS (network 必須) | SaaS (有料) |
| 対応形式 | md/mdx/rst/adoc (+v2 拡張) | md 主体 | Py/JS/TS/Go/Rust のみ |
| latency | ~51ms (offline) | 数百 ms (network) | SaaS 依存 |
| プライバシー | ローカル完結 | cloud 送信 | cloud 送信 |
| 料金 | 無料 (OSS) | quota あり | 有料 |
| eval harness | 同梱 | なし | なし |

## 2. スコープ

### 2.1 対象範囲

- **MCP server**: stdio MCP プロトコルに準拠した docs context provider サーバー
- **ドキュメント形式**: Markdown (`.md`)、MDX (`.mdx`)、reStructuredText (`.rst`)、AsciiDoc (`.adoc`)
- **データソース**: GitHub リポジトリ (HTTPS / sparse checkout)
- **検索エンジン**: FTS5 keyword 検索 + embedding ベクトル検索のハイブリッド
- **preset 管理**: library ごとの docs パス・ブランチ設定の管理・バリデーション
- **自動同期**: git remote の差分検知による差分 index (scheduled cron / on-demand)
- **multi-version**: 同一 library の複数 version 並行管理と横断検索
- **citation metadata**: 検索結果への title / URL / function signature / last_updated 自動付与
- **eval harness**: retrieval quality 自動測定ツール (本評価と同等の 20 質問 benchmark を内包)
- **可観測性**: indexing failure / search latency / cache hit rate の metrics endpoint
- **配布**: GitHub Release prebuilt binary + Homebrew tap + cargo install (crates.io、 dev 用)

### 2.2 対象外

- Web UI / GUI 管理画面 (v1 では CLI + MCP のみ)
- `.org` (Org-mode)、`.html` (Rust docs) 対応 (v2 以降)。 `.lhs` (Literate Haskell) は v1 対象に含む (Haskell エコシステム対応の中核)
- クラウドホスト型 SaaS 運用 (OSS のみ提供、ホスティングは利用者責任)
- 埋め込みモデルの fine-tuning / 学習 (推論のみ)
- リアルタイムサーバー側 push 型 streaming 検索 (バッチ index + 同期 query のみ)
- MCP Streamable HTTP transport / WebSocket transport (v2 以降で検討。v1 では stdio transport のみ対応)
- GitHub 以外のドキュメントホスト (GitLab / Bitbucket / S3 等) (v2 以降)
- 有償サポート / SLA

## 3. 用語定義

| 用語 | 説明 |
|---|---|
| MCP (Model Context Protocol) | Anthropic が策定した、AI agent とコンテキストプロバイダー間の標準通信プロトコル。stdio または HTTP ベース |
| FTS5 | SQLite の全文検索拡張 (Full-Text Search 5)。BM25 スコアリングをサポート |
| sparse checkout | git の機能。リポジトリ全体ではなく特定サブディレクトリのみをクローンする手法。docs/ 配下のみ取得する際に使用 |
| embedding | テキストを多次元ベクトル空間に変換した数値表現。意味的類似度の計算に使用。polydocs では all-MiniLM-L6-v2 等の軽量ローカルモデルを使用 |
| BM25 | FTS5 で採用されている確率的ランキング関数。keyword の重要度を TF-IDF ベースで計算 |
| rank fusion | 複数の検索スコア (BM25 + vector) を統合してランキングを生成する手法 (例: Reciprocal Rank Fusion) |
| preset | 特定 library のドキュメントパス・ブランチ・base_url 等を定義した設定ファイル。手動指定を不要にする |
| chunk | ドキュメントを index / retrieval 単位に分割したテキスト断片 |
| intact chunking | コードブロック (``` fenced block) を chunk 境界で分断せず、関連説明文と同一 chunk に収める chunking 戦略 |
| citation metadata | 検索結果に付随する出典情報 (title / URL / function signature / last_updated 等)。agent の引用品質を向上させる |
| top1 hit rate | クエリに対して最も関連度の高い chunk が top-1 に返される割合。polydocs の retrieval quality 主指標 |
| hallucination_risk | LLM の回答に含まれる事実誤認のリスク評価スコア (0-5 scale、低いほど良い) |
| diff index | 前回 index 時との git diff を検知し、変更ファイルのみを再 index する差分更新処理 |
| Reciprocal Rank Fusion (RRF) | 複数の検索結果リストを順位の逆数の和でスコアリングして統合するランク融合アルゴリズム。BM25 スコアと vector スコアを組み合わせる際に使用 |
| sqlite-vec | SQLite の vector 検索拡張ライブラリ (pre-v1.0。breaking changes あり)。polydocs では抽象化 adapter 経由で利用し、将来の代替実装への差し替えを可能にする |
| MCP tools/list | MCP プロトコルの RPC メソッド。クライアントがサーバーから利用可能なツール一覧を取得するために呼び出す |
| staleness_band | chunk の鮮度を 4 段階で表す enum (`fresh` <30 日 / `recent` 30-180 日 / `stale` 180-365 日 / `outdated` >365 日)。 LLM に視覚的に「古い情報」 を伝えるための分類軸 (REQ-013) |
| commits_behind | 本 chunk が属する library の `last_synced_sha` から origin HEAD まで、 docs_path 配下に存在する commit の数。 0 = 最新追随、 正値 = 未同期 (REQ-013) |
| git blame | 各行を最後に変更した commit を追跡する git コマンド。 polydocs では file 単位で `--porcelain` 実行結果をキャッシュし、 chunk 行範囲ごとの `last_updated` 算出に使う (REQ-008 / REQ-013) |

## 4. ステークホルダー

| ステークホルダー | 役割 | 関心事 |
|---|---|---|
| OSS ユーザー (AI coding agent 利用者) | polydocs を AI coding ツールに組み込んで利用するエンジニア | 検索精度・latency・インストールの容易さ・オフライン動作 |
| OSS メンテナ (ライブラリ開発者) | polydocs の preset に自ライブラリを登録・管理する | preset の陳腐化防止・正確な docs パス管理・自動バリデーション |
| AI IDE ベンダー (Cursor / Codex / Cline 等) | MCP server として polydocs を組み込む | MCP 標準準拠・安定した stdio インターフェース |
| polydocs コントリビューター | OSS として機能追加・バグ修正 | コードの可読性・テスト容易性・CI/CD 整備 |
| 企業内 AI エンジニアリングチーム | 社内 docs + プライベート library を安全に index して利用 | オフライン・サンドボックス・権限分離 |

## 5. ユースケース一覧

| ID | ユースケース名 | アクター | 優先度 |
|---|---|---|---|
| UC-001 | ドキュメント検索 (hybrid) | OSS ユーザー | Must |
| UC-002 | library preset を使った一括 index | OSS ユーザー | Must |
| UC-003 | 任意 GitHub リポジトリの手動 index | OSS ユーザー | Must |
| UC-004 | MCP server 経由での agent 統合 | AI IDE ベンダー / OSS ユーザー | Must |
| UC-005 | 自動同期による差分再 index | CI/CD / OSS ユーザー | Must |
| UC-006 | multi-version 横断検索 | OSS ユーザー | Should |
| UC-007 | retrieval quality benchmark 実行 | OSS ユーザー / コントリビューター | Should |
| UC-008 | preset 自動生成・バリデーション | OSS メンテナ / CI | Should |
| UC-009 | オフラインモード専用での検索 | 企業内 AI エンジニアリングチーム | Should |
| UC-010 | indexing 可観測性 dashboard 参照 | OSS ユーザー / コントリビューター | Could |

### 5.1 ユースケース図

以下の図はアクターと主要ユースケースの関連を示す。

```mermaid
graph LR
    User[OSS ユーザー] --> UC1((UC-001<br>ドキュメント検索))
    User --> UC2((UC-002<br>preset 一括 index))
    User --> UC3((UC-003<br>手動 index))
    User --> UC6((UC-006<br>multi-version 検索))
    User --> UC7((UC-007<br>benchmark 実行))
    User --> UC9((UC-009<br>オフライン検索))
    IDE[AI IDE / Agent Host] --> UC4((UC-004<br>MCP server 統合))
    IDE --> UC1
    Maintainer[OSS メンテナ] --> UC8((UC-008<br>preset 生成・検証))
    CICD[CI/CD] --> UC5((UC-005<br>自動同期 diff index))
    CICD --> UC8
    Enterprise[企業内チーム] --> UC9
    Enterprise --> UC4
    Contributor[コントリビューター] --> UC7
    Contributor --> UC10((UC-010<br>可観測性参照))
```

## 6. ユースケース詳細

> **粒度方針**: Must 優先度 UC (UC-001〜UC-005) は基本フロー・代替フロー・例外フロー必須。Should 優先度 (UC-006〜UC-009) および Could 優先度 (UC-010) は概要のみ (フロー省略可)。

### UC-001: ドキュメント検索 (hybrid) {#uc-001}

| 項目 | 内容 |
|---|---|
| **ID** | UC-001 |
| **アクター** | OSS ユーザー、AI IDE / Agent Host |
| **事前条件** | 対象 library が index 済みであること。polydocs MCP server が起動していること |
| **事後条件** | 関連 chunk が citation metadata (title / URL / last_updated / function_signatures) と staleness 情報 (age_days / staleness_band / is_latest / commits_behind) とともに返される |
| **トリガー** | agent または MCP client が `search` ツールを呼び出す |

**基本フロー:**

1. MCP client が `search` ツールに query 文字列と library 名 (省略可) を渡す
2. polydocs が FTS5 BM25 検索と embedding vector 検索を並行実行する
3. Reciprocal Rank Fusion により両スコアを統合しランキングを生成する
4. 上位 N 件の chunk を citation metadata (title、source URL、function_signatures、last_updated) + staleness 情報 (age_days、staleness_band、is_latest、commits_behind、[REQ-013](#req-013) に準拠) 付きで返す
5. rendered text の chunk 末尾に `[updated: <ISO date>, <age_days> days ago, <staleness_band>]` を prepend し、 stale/outdated chunk には `⚠️` marker と警告注釈を付与する
6. MCP client (agent) が chunk を回答生成のコンテキストとして利用する

**代替フロー:**

- `mode=keyword` 指定時は FTS5 のみで検索し、embedding 計算をスキップする
- `mode=semantic` 指定時は vector 検索のみで検索する
- library 名指定時は対象 library のみを検索する (multi-library index の場合)

**例外フロー:**

- FTS5 が記号含む keyword で syntax error を起こした場合、自動 tokenize して再実行し、エラーを透過しない
- index が存在しない library を指定した場合、エラーメッセージと `add` コマンドのヒントを返す
- embedding model がロードできない場合、FTS5 のみにフォールバックしてサービスを継続する

---

### UC-002: library preset を使った一括 index {#uc-002}

| 項目 | 内容 |
|---|---|
| **ID** | UC-002 |
| **アクター** | OSS ユーザー |
| **事前条件** | インターネット接続があること (初回クローン時)。対象 preset が polydocs の preset registry に存在すること |
| **事後条件** | library の docs が SQLite DB に index され、検索可能状態になること |
| **トリガー** | ユーザーが `polydocs add <library-name>` コマンドを実行する |

**基本フロー:**

1. polydocs が preset registry から library 名に対応する設定 (repo URL / docs_path / branch / format) を取得する
2. sparse checkout で対象 docs_path のみをクローンする
3. 対象拡張子 (`.md`/`.mdx`/`.rst`/`.adoc`) のファイルを format-aware parser でパースする
4. intact chunking により コードブロックを分断しない chunk を生成する
5. FTS5 index と embedding vector index を並行構築する
6. index 完了を stdout に報告し、検索可能状態を確認するサンプルクエリを表示する

**代替フロー:**

- `--version <tag>` 指定時は指定 version の tag/branch を checkout する
- すでに index 済みの library に対して実行した場合、差分 index モードに切り替える

**例外フロー:**

- preset の docs_path が実際のリポジトリに存在しない場合 (陳腐化 bug)、エラー詳細と手動指定オプションを案内する
- ネットワークエラー時は部分的にクローン済みのデータを削除し、クリーンな失敗を保証する

---

### UC-003: 任意 GitHub リポジトリの手動 index {#uc-003}

| 項目 | 内容 |
|---|---|
| **ID** | UC-003 |
| **アクター** | OSS ユーザー |
| **事前条件** | インターネット接続があること。対象リポジトリが公開または認証済みであること |
| **事後条件** | 指定パスの docs が index され、検索可能状態になること |
| **トリガー** | ユーザーが `polydocs add --url <repo_url> --path <docs_path>` を実行する |

**基本フロー:**

1. ユーザーが repo URL / docs_path / branch / base_url / format (省略時は自動検出) を指定する
2. origin が allowlist に含まれるか確認する (sandbox チェック)
3. sparse checkout でドキュメントを取得する
4. UC-002 の手順 3-6 と同様に parse・chunk・index する
5. 新規 preset として保存するか問い合わせる (再利用可能化)

**代替フロー:**

- format 自動検出: 拡張子の多数決でフォーマットを推定し、ユーザーに確認する

**例外フロー:**

- origin が allowlist 外の場合、ユーザーに承認を求め、承認後のみクローンを実行する
- private リポジトリで認証情報がない場合、GitHub token 設定を案内する

---

### UC-004: MCP server 経由での agent 統合 {#uc-004}

| 項目 | 内容 |
|---|---|
| **ID** | UC-004 |
| **アクター** | AI IDE ベンダー、OSS ユーザー |
| **事前条件** | polydocs が `polydocs serve` コマンドで起動していること |
| **事後条件** | agent が docs コンテキストを取得して高品質な回答を生成できること |
| **トリガー** | MCP client が stdio 経由で `initialize` ハンドシェイクを開始する |

**基本フロー:**

1. MCP client が stdio で `initialize` リクエストを送信する
2. polydocs が MCP ツール一覧 (`search`, `read`, `list_libraries`, `add`) を応答する
3. agent が `search` ツールを呼び出してコンテキストを取得する
4. agent が citation metadata を使って正確な引用付き回答を生成する

**代替フロー:**

- Claude Code / Cursor / Cline の MCP 設定ファイルへの追記を自動生成するコマンドを提供する (`polydocs setup`)

**例外フロー:**

- stdio 接続が切断された場合、DB を安全にクローズして終了する

---

### UC-005: 自動同期による差分再 index {#uc-005}

| 項目 | 内容 |
|---|---|
| **ID** | UC-005 |
| **アクター** | CI/CD、OSS ユーザー |
| **事前条件** | library が index 済みであること。前回 index 時の git commit hash が記録されていること |
| **事後条件** | 変更ファイルのみが再 index され、DB が最新状態に更新されること |
| **トリガー** | cron スケジュール / `polydocs sync` コマンド手動実行 |

**基本フロー:**

1. `git ls-remote origin <branch>` で最新 HEAD hash を取得し、DB に記録済みの `last_synced_sha` と比較する
2. hash が一致する場合は no-op で完了 (docs_path 配下に変更なし)
3. hash が異なる場合は sparse checkout を更新し、`git log --oneline <last_synced_sha>..HEAD -- <docs_path>` で path-filtered diff を計算して変更ファイル一覧を取得する
4. 削除ファイルの chunk を DB から削除する
5. 変更・追加ファイルのみを parse・chunk・index し直す
6. 新しい commit hash を `last_synced_sha` として DB に記録する
7. sync 完了後、 全 chunk の `last_updated` (file 単位 `git blame --porcelain` キャッシュ経由) と `is_latest` (新 sha が origin HEAD と一致なら true) を再計算して DB を更新する ([REQ-013](#req-013) の staleness 情報の整合性を維持)
8. 同期サマリ (変更ファイル数 / chunk 増減 / 所要時間) をログに出力する

**代替フロー:**

- `--force` フラグ指定時は全ファイルを再 index する (full rebuild)

**例外フロー:**

- remote への接続失敗時は既存 index を保持し、次回 sync を予約する
- index 途中でエラーが発生した場合はロールバックして整合性を保つ

---

### UC-006: multi-version 横断検索 {#uc-006}

| 項目 | 内容 |
|---|---|
| **ID** | UC-006 |
| **アクター** | OSS ユーザー |
| **事前条件** | 同一 library の複数 version が index 済みであること |
| **事後条件** | 各 version の関連 chunk が version タグ付きで返される |
| **トリガー** | agent が `search` ツールに `versions=all` または特定 version リストを指定して呼び出す |

**基本フロー:**

1. agent が `search` に query + `library=nextjs` + `versions=[14, 15]` を渡す
2. polydocs が各 version の index を並行検索する
3. 結果を version タグ付きで返す。各 chunk には以下の 4 分類タグを付与して version 間差分を明示する: `(1) both-match` (両 version に存在し内容一致)、`(2) only-A` (version A のみ存在)、`(3) only-B` (version B のみ存在)、`(4) modified` (両方に存在するが Levenshtein 距離 > 0)

**例外フロー:**

- 指定 version が index されていない場合、index 済み version 一覧を返す

---

### UC-007: retrieval quality benchmark 実行 {#uc-007}

| 項目 | 内容 |
|---|---|
| **ID** | UC-007 |
| **アクター** | OSS ユーザー、コントリビューター |
| **事前条件** | benchmark 対象 library が index 済みであること |
| **事後条件** | top1/top3/top10 hit rate・latency・accuracy スコアが JSON および表形式で出力される |
| **トリガー** | `polydocs eval --library <name>` コマンド実行 |

**基本フロー:**

1. ユーザーが eval 対象 library と質問セット (デフォルト: 内蔵 20 問 benchmark) を指定する
2. polydocs が各質問に対して search を実行し、top-N 結果を記録する
3. LLM-as-judge (オプション) または keyword overlap で hit rate を算出する
4. latency (p50/p95) を集計する
5. JSON および Markdown 表でレポートを出力する

**代替フロー:**

- カスタム質問セット (YAML) を `--questions` で指定できる

**例外フロー:**

- LLM-as-judge API が利用できない場合、keyword overlap のみで評価を完了する

---

### UC-008: preset 自動生成・バリデーション (概要) {#uc-008}

OSS メンテナまたは CI が `polydocs preset validate <library-name>` を実行すると、preset の repo URL / docs_path / branch の現存確認を GitHub API 経由で行い、陳腐化を検出する。`polydocs preset generate --repo <url>` でリポジトリを解析して preset 候補を自動生成する。

---

### UC-009: オフラインモード専用での検索 (概要) {#uc-009}

`POLYDOCS_OFFLINE=1` 環境変数またはコマンド引数 `--offline` を設定すると、ネットワークアクセスを一切行わずに既存 index のみで検索を実行する。企業セキュリティポリシーでのネットワーク遮断環境に対応する。

---

### UC-010: indexing 可観測性 dashboard 参照 (概要) {#uc-010}

`polydocs metrics` コマンドで、直近の indexing 成否・search latency 分布・cache hit rate を JSON または Prometheus 互換テキストで出力する。CI/CD パイプラインから polydocs の健全性を監視できる。`polydocs list` 出力には各 library の `last_indexed` / `commits_behind` / 最古 `age_days` も含まれる ([REQ-013](#req-013) freshness summary)。 `commits_behind > 0` の library には sync hint を表示する。

## 7. 機能要件

### REQ-001: 多形式ドキュメントパーサー {#req-001}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-001 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-002](#uc-002), [UC-003](#uc-003) |
| **説明** | `.md`/`.mdx`/`.rst`/`.adoc`/`.lhs` の 5 形式を解析してテキストおよびメタデータ (title / headings / code blocks) を抽出する。形式ごとに専用パーサーを使用する。library-docs の `.md`/`.mdx` 限定という gap を解消し、Haskell servant (`.rst` / `.lhs` 主体) 等のエコシステムを初めて index 可能にする (改善要件 A に対応)。 `.lhs` は Bird-track (`> ` 行) と LaTeX 形式 (`\begin{code}` 〜 `\end{code}`) の両方をサポート。 |
| **受入基準** | `.md`/`.mdx`/`.rst`/`.adoc` 各形式のサンプルファイル 10 件以上を正常 parse し、title・本文・コードブロック位置が正確に抽出されること。servant の `.rst` ドキュメント 39 件を index した場合に 95% 以上のファイルが正常 chunk 化されること。未対応拡張子は skip してログに記録し、エラーで停止しないこと |

---

### REQ-002: MCP server インターフェース {#req-002}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-002 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-004](#uc-004) |
| **説明** | MCP 標準 stdio プロトコルに準拠したサーバーとして動作し、`search`・`read`・`list_libraries`・`add` の 4 ツールを提供する。Claude Code / Cursor / Cline / Anthropic SDK から統一的に利用可能にする。library-docs が CLI 専用で他 IDE から使えない gap を解消する (改善要件 B に対応)。 |
| **受入基準** | MCP spec **2025-06-18 以降** (現行 2025-11-25) の `initialize` / `tools/list` / `tools/call` に完全準拠し、stdio transport で Claude Code および Cursor の MCP 設定で polydocs が認識されること。v1 では stdio transport のみ実装。Streamable HTTP transport は v2 で検討。`search` ツールが 1 分あたり 600 リクエスト以上処理できること (10 req/s 相当) |

---

### REQ-003: 自動同期・差分 index {#req-003}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-003 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-005](#uc-005) |
| **説明** | index 済み library の git remote を定期的に確認し、前回 index 時の commit hash との diff から変更ファイルのみを再 index する。ユーザーの手動 `git pull` + re-index 作業を不要にする (改善要件 C に対応)。 |
| **受入基準** | `polydocs sync` 実行時に変更ファイルのみが再 index され、未変更ファイルは再処理されないこと。indexed docs_path 配下に変更が無い場合 (`last_synced_sha` が最新 HEAD と一致) は no-op で完了し、`git log -- <docs_path>` で差分がないことを確認できること。60,000 chunk 規模 (10 library × 6,000 chunks/library) の index での差分 10% 変更時の sync 所要時間が full rebuild の 20% 以下であること。cron スケジュールは Experimental な `polydocs sync --experimental-schedule '<crontab>'` インターフェースで設定可能とし、デフォルト値 (6 時間毎) はドキュメントに記載する (受入基準は `polydocs sync` 単発実行で差分のみ再 index される動作) |

---

### REQ-004: preset 管理・自動バリデーション {#req-004}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-004 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-002](#uc-002), [UC-008](#uc-008) |
| **説明** | library ごとの repo URL / docs_path / branch / base_url / 対応形式を管理する preset registry を持ち、GitHub API による path / branch 現存確認 (バリデーション) を実行する。prisma preset の path 陳腐化 (評価で発見した bug) のような問題を自動検出する (改善要件 D に対応)。 |
| **受入基準** | `polydocs preset validate` が対象 library の docs_path を GitHub API で確認し、存在しない場合に WARN を出力すること。CI での `polydocs preset validate --all` が 100 件の preset を 60 秒以内に検証完了すること。`polydocs preset generate --repo <url>` が docs ディレクトリを自動検出して preset 候補 YAML を出力すること |

---

### REQ-005: ハイブリッド検索 (FTS5 + embedding) {#req-005}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-005 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-001](#uc-001), [UC-006](#uc-006) |
| **説明** | SQLite FTS5 による BM25 keyword 検索と、ローカル embedding モデル (all-MiniLM-L6-v2 等) による vector 検索を並行実行し、Reciprocal Rank Fusion で統合スコアを算出する。v1 では FTS5 only baseline 比 +5pt 以上の top1 hit rate 改善を目標とし、95% 以上の達成主張は v1.1+ に延期する (改善要件 E に対応)。 |
| **受入基準** | **(v1 必須)** 内蔵 20 質問 benchmark で FTS5 + vector hybrid の top1 hit rate が library-docs v0 FTS5 only 構成 (reference retrieval: top1 85%) 比で **+5pt 以上の点推定改善** を達成すること。記号含む keyword (`Bun.serve`、`:>`) で syntax error を発生させず正常に検索完了すること。**(v1.1 必須)** 60 質問以上に拡張した拡張 benchmark で top1 hit rate 95% 以上、かつ採点者 2〜3 体 (Opus / Sonnet / Haiku の多数決) による **McNemar test p < 0.05** を満たすこと |

---

### REQ-006: retrieval quality eval harness {#req-006}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-006 |
| **カテゴリ** | 機能要件 |
| **優先度** | Should |
| **関連ユースケース** | [UC-007](#uc-007) |
| **説明** | top1/top3/top10 hit rate・latency (p50/p95)・accuracy・hallucination_risk を測定する eval harness を polydocs 本体に同梱する。本 brief の評価設計 (20 質問 × 5 library、LLM-as-judge) と同等の benchmark をユーザーが任意 library に対して実行できる (改善要件 F に対応)。 |
| **受入基準** | `polydocs eval --library <name>` が top1/top3/top10 hit rate・p50/p95 latency を JSON および Markdown 表で出力すること。カスタム質問セット (YAML) を指定可能であること。LLM-as-judge 無しの場合も keyword overlap で hit rate を算出できること |

---

### REQ-007: multi-version 並行管理 {#req-007}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-007 |
| **カテゴリ** | 機能要件 |
| **優先度** | Should |
| **関連ユースケース** | [UC-006](#uc-006) |
| **説明** | 同一 library の複数 version (例: nextjs-14 / nextjs-15) を DB 上で独立管理し、横断検索・version タグ付き結果返却・version 間差分表示を提供する。library-docs の「別 entry にするのみ」という弱い multi-version UX を改善する (改善要件 G に対応)。 |
| **受入基準** | `polydocs add nextjs --version 14` と `polydocs add nextjs --version 15` を独立して index でき、`search --versions=all` で両 version の結果が version タグ付きで返されること。同一 query に対する version 間の chunk 差分を `both-match` / `only-A` / `only-B` / `modified` の 4 分類タグで検出・表示すること (Levenshtein 距離 > 0 を `modified` と判定) |

---

### REQ-008: citation metadata 自動付与 {#req-008}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-008 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-001](#uc-001), [UC-004](#uc-004) |
| **説明** | 検索結果の各 chunk に title / source URL / function signature (コードブロックから抽出) / last_updated (git log から取得) を自動付与する。agent が手動でタイトルや URL を構築する手間を排除する (改善要件 H に対応)。 |
| **受入基準** | `search` レスポンスの各 chunk に `title`・`url`・`last_updated` フィールドが必ず含まれること。`last_updated` は **chunk 行範囲の git blame 由来**の ISO 8601 日付とし、 file 全体の最新 commit ではなく chunk が含む行範囲の最終編集 commit を採用すること (file の章ごとに編集日が異なる現実に追随)。 fenced code block の言語タグが `python` / `typescript` / `javascript` / `rust` / `go` / `haskell` のいずれかの場合に **tree-sitter** (Haskell は `tree-sitter-haskell`) で関数定義シグネチャを抽出し `function_signatures` フィールドを付与すること。それ以外の言語タグまたはタグなしの場合は `function_signatures: null`。v2 で Kotlin / Swift / Java / C++ / Ruby 等を追加予定。 `last_updated` 値の検証は `git blame -L <start>,<end> <file>` の出力と一致すること。 staleness 情報 (age_days / staleness_band / is_latest / commits_behind) は本要件のスコープ外で、 [REQ-013](#req-013) に委譲する |

---

### REQ-009: コードブロック intact chunking {#req-009}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-009 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-001](#uc-001), [UC-002](#uc-002) |
| **説明** | ` ``` ` fenced code block を chunk 境界で分断せず、コードブロック直前の説明文と同一 chunk に収める。関連コンテキストの分離による retrieval 品質低下を防ぐ。library-docs の見出し単位のみ chunking の弱点を解消する (改善要件 I に対応)。 |
| **受入基準** | chunk 化後のすべての chunk においてコードブロックが開始タグ (` ``` `) と終了タグ (` ``` `) の対が同一 chunk 内に収まること。chunk サイズ超過時はコードブロック単位を優先して分割し、コードブロック途中での切断が発生しないこと |

---

### REQ-010: オフライン優先 + offline-only モード {#req-010}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-010 |
| **カテゴリ** | 機能要件 |
| **優先度** | Should |
| **関連ユースケース** | [UC-009](#uc-009) |
| **説明** | index 済みドキュメントの検索はすべてローカル SQLite に対して実行し、ネットワークアクセスを不要にする。`POLYDOCS_OFFLINE=1` または `--offline` フラグで external アクセスを完全遮断する。library-docs が実現した 51ms offline latency を維持・改善する (改善要件 J に対応)。 |
| **受入基準** | ネットワーク完全遮断環境 (Docker ネットワーク無効) で `polydocs search` が正常に結果を返すこと。offline モードでの search latency が p95 で 100ms 以下であること (FTS5 のみ) / p95 200ms 以下 (hybrid モード)。sync / preset validate 等のオンライン操作は `--offline` フラグ時に明示的にエラーとなること |

---

### REQ-011: 権限分離 (sandbox) {#req-011}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-011 |
| **カテゴリ** | 機能要件 |
| **優先度** | Should |
| **関連ユースケース** | [UC-003](#uc-003) |
| **説明** | preset 外の任意 URL からのクローンはユーザー承認を必須とする。信頼 origin allowlist (`~/.polydocs/allowlist.yaml`) を管理し、allowlist 外の URL は interactive 確認または CI フラグ (`--trust-origin`) なしに実行しない (改善要件 K に対応)。 |
| **受入基準** | preset registry に登録済みの origin (例: `github.com/vercel/next.js`) は allowlist にデフォルト追加されること。unknown origin のみが interactive 確認の対象となること。allowlist 外 URL を `polydocs add --url` で指定した場合、cloning 前にユーザー確認プロンプトが表示されること。`--ci` フラグ付きで allowlist 外 URL を指定した場合は非ゼロ exit code でエラー終了すること。allowlist への追加が `polydocs trust <url>` で行えること |

---

### REQ-012: 可観測性 metrics endpoint {#req-012}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-012 |
| **カテゴリ** | 機能要件 |
| **優先度** | Could |
| **関連ユースケース** | [UC-010](#uc-010) |
| **説明** | indexing 成否・検索 latency 分布・cache hit rate・library ごとの chunk 数を metrics として記録し、JSON および Prometheus テキスト形式で出力する。CI での健全性監視を可能にする (改善要件 L に対応)。 |
| **受入基準** | `polydocs metrics` が直近 24 時間の search 数・平均 latency・p95 latency・indexing エラー数を JSON で出力すること。`polydocs metrics --format prometheus` が Prometheus テキスト exposition format で出力されること。各 library の chunk 数・index 日時・最新 commit hash が含まれること |

### REQ-013: ドキュメント鮮度の可視化 {#req-013}

| 項目 | 内容 |
|---|---|
| **ID** | REQ-013 |
| **カテゴリ** | 機能要件 |
| **優先度** | Must |
| **関連ユースケース** | [UC-001](#uc-001) / [UC-005](#uc-005) / [UC-010](#uc-010) |
| **説明** | 検索結果の各 chunk と library 全体に対し、 (a) ドキュメントが upstream の最新 commit に追随しているか、 (b) 個別 chunk が最後に編集された日時、 (c) 経過日数に基づく staleness 警告 — の 3 情報を **JSON フィールド + rendered text の両方** で agent に提供する。 agent が古い docs を最新と誤認するハルシネーション (例: 1 年前の API シグネチャを最新と混同) を防ぐ。 library-docs の評価では「いつ書かれた docs か」 が agent prompt に露出しない設計のため、 LLM が古い情報を rooted truth として誤用する余地があった。 本要件はその gap を閉じ、 brief §2「Context7/Deepcon との差別化」 の H (Citation metadata) と C (自動同期) を更に強化する。 |
| **受入基準** | (1) search response の各 chunk が `last_updated` (chunk 行範囲の **git blame** 由来 ISO 8601 日付、 file 全体の git log ではなく chunk が含む行範囲の最終編集 commit)、 `age_days` (UTC 当日との差)、 `staleness_band` (`fresh` (<30d) / `recent` (30-180d) / `stale` (180-365d) / `outdated` (>365d) の 4 値 enum)、 `is_latest` (本 chunk が属する library の `last_synced_sha` が origin HEAD と一致なら true、 そうでなければ false)、 `commits_behind` (`is_latest=false` 時に `last_synced_sha..HEAD` の **path-filtered commit 数**、 `is_latest=true` 時は 0) の 5 フィールドを必ず含むこと。 (2) MCP の `text` content に展開される rendered text の chunk 末尾に `[updated: <ISO date>, <age_days> days ago, <staleness_band>]` が必ず prepend されること (agent prompt で LLM の visibility に必ず入る)。 (3) `staleness_band` が `stale` または `outdated` の chunk は rendered text に `⚠️` marker が付与され、 末尾注釈に `[WARNING: this doc is N days old, verify against upstream]` を追加すること。 (4) `polydocs list` 出力に各 library の `last_indexed` (ISO 8601)、 `commits_behind` (整数)、 全 chunk のうち最古の `age_days` を表示すること。 (5) `commits_behind > 0` の library に対し `polydocs list` 出力末尾に `Run 'polydocs sync <lib>' to update.` の 1 行 hint を表示すること。 (6) 本要件の挙動は 20 質問 benchmark (REQ-005) の **古い API を含む対照 question 5 件** (Next.js Turbopack 仕様等のように 6 ヶ月以内に破壊変更があった項目) で agent が staleness 警告を無視した hallucination を起こさないことを REQ-006 eval harness で検証可能とすること。<br><br>**実装方針 (任意、 SD-013 で詳細化)**: chunk 毎に `git blame -L` を呼ぶ naive 実装は性能要件を満たさない。 file 単位で `git blame --porcelain --line-porcelain <file>` を 1 回実行して全行の commit hash + author-time を取得・キャッシュし、 indexing 時に chunk 行範囲と突き合わせて `last_updated` を導出する amortize 実装を採用すること。 これにより file 数 × git blame 1 回 (≒ 1,000 回) に削減でき、 REQ-NF-003 (100 chunks/sec) と整合する。 |

## 8. 非機能要件

### 8.1 性能要件

| ID | 要件 | 目標値 |
|---|---|---|
| REQ-NF-001 | search latency (offline / FTS5 only) p95 | **60,000 chunk 規模** (10 library × 6,000 chunks/library) の index 状態で 100ms 以下 (library-docs 実績 51ms の 2 倍以内) |
| REQ-NF-002 | search latency (offline / hybrid FTS5 + vector) p95 | **60,000 chunk 規模**の index 状態で 200ms 以下 |
| REQ-NF-003 | index throughput (`.md` 1,000 ファイル ≒ 6,000 chunks、 平均 6 chunk/file 想定) | 60 秒以内に完了 (chunk 単位換算で 100 chunks/sec 以上、 REQ-NF-001/002 と同じ chunk 単位指標で評価可能)。 **注**: `last_updated` 算出のため `git blame --porcelain` を file 単位でキャッシュする実装を前提とする (chunk 単位 blame は NG) |
| REQ-NF-004 | MCP `search` ツール throughput | 600 req/min 以上 (10 req/s 相当、持続性能) |
| REQ-NF-005 | diff index (全体 10% 変更) の所要時間 | full rebuild の 20% 以下 |
| REQ-NF-006 | retrieval top1 hit rate (20 質問 benchmark) | v1: library-docs v0 FTS5 only baseline 比 +5pt 以上の点推定改善 / v1.1+: top1 hit rate 95% 以上かつ McNemar test p < 0.05 |

### 8.2 可用性要件

| ID | 要件 | 目標値 |
|---|---|---|
| REQ-NF-010 | MCP server プロセス異常終了時の自動再起動 | プロセスマネージャー (systemd / launchd) 設定ドキュメントを提供。再起動後 30 秒以内に search 応答可能 |
| REQ-NF-011 | index 途中でクラッシュした際のデータ整合性 | SQLite トランザクション + WAL モードを前提とし、ロールバックが保証されること。部分破損 index が残らないこと |
| REQ-NF-012 | embedding model 読み込み失敗時のフォールバック | FTS5 のみモードで自動フォールバックし、search 機能が継続すること。フォールバック状態は metrics に記録されること |

### 8.3 セキュリティ要件

| ID | 要件 | 詳細 |
|---|---|---|
| REQ-NF-020 | 任意 URL クローン時のユーザー承認 | allowlist 外 URL へのアクセスは interactive 確認または明示的 trust フラグを必須とする ([REQ-011](#req-011) と連動) |
| REQ-NF-021 | ローカルデータ境界の保持 | index 済みドキュメントデータを外部 API / cloud に送信しない。embedding 計算はローカルモデルのみで実行する |
| REQ-NF-022 | GitHub token 管理 | GitHub token は環境変数 (`GITHUB_TOKEN`) または OS キーチェーンから取得し、設定ファイルにプレーンテキストで保存しない |

### 8.4 ユーザビリティ要件

| ID | 要件 | 詳細 |
|---|---|---|
| REQ-NF-030 | CLI エラーメッセージの明確性 | エラー発生時に原因・影響範囲・推奨アクションを 3 行以内で示すこと。FTS5 syntax error は透過せず自動修正またはヒントを表示すること |
| REQ-NF-031 | MCP 設定自動生成 | `polydocs setup --editor <claude-code|cursor|cline>` が各エディタの MCP 設定ファイルに必要なエントリを自動追記すること |
| REQ-NF-032 | インストール完了から初回 search まで 5 ステップ以内 | ユーザー手動操作 4 ステップ (`brew install lihs-ie/polydocs/polydocs` または GitHub Release から prebuilt binary DL → `polydocs add nextjs` → `polydocs setup` → エディタ再起動) + 1 ステップの動作確認 search で **計 5 ステップ以内** に初回 search が成功すること。 各ステップは独立した shell コマンド (または UI 操作) として CI で実行可能であること |

### 8.5 互換性要件

| ID | 要件 | 詳細 |
|---|---|---|
| REQ-NF-040 | Rust toolchain 対応 (dev) / end user 無依存 | dev build: Rust 1.88+ (Edition 2024) で cargo build / test / clippy / fmt がすべて pass すること (`rmcp` 1.7.0 の proc-macro dependency に追従)。 end user: prebuilt binary を直接実行可能で、 Rust toolchain インストール不要 (Homebrew / GitHub Release / cargo install いずれの経路でも) |
| REQ-NF-041 | MCP プロトコルバージョン対応 | MCP spec **2025-06-18 以降** (現行 2025-11-25) の stdio transport に対応すること。Streamable HTTP transport は v2 で検討 |
| REQ-NF-042 | OS 対応 | macOS (Apple Silicon / Intel)・Linux (amd64)・Windows 10+ (WSL2 含む) で動作すること |

### 8.6 可観測性要件

| ID | 要件 | 詳細 |
|---|---|---|
| REQ-NF-050 | search latency logging | 全 search リクエストの latency を SQLite に記録し、`polydocs metrics` で参照可能にすること |
| REQ-NF-051 | indexing failure tracking | indexing エラー (parse 失敗・ネットワークエラー等) をファイル・エラー種別付きで記録すること |
| REQ-NF-052 | Prometheus 互換 metrics 出力 | `polydocs metrics --format prometheus` で Prometheus テキスト exposition format を出力できること |

## 9. 制約条件

### 9.1 技術制約

- 言語: **Rust 1.88+ (Edition 2024)** (v1)。 Edition 2024 stable 化後の toolchain と `rmcp` 1.7.0 の proc-macro dependency に追従する。 workspace 構成は 4 crate (presentation / use-case / domain / infrastructure)、 全 crate `publish = false`。 single-binary 配布で end user 環境の Python / Ruby 等のランタイムに非依存 (parser subprocess を除く)。 library-docs (Python 実装) は fork せず参考のみ
- DB: SQLite (FTS5 + sqlite-vec 等の vector extension)。外部 DB サーバー (PostgreSQL / MySQL 等) への依存は禁止
- embedding モデル: ローカル実行可能な軽量モデル (all-MiniLM-L6-v2 等)。外部 embedding API (OpenAI / Cohere 等) はオプション扱いとし、デフォルト動作には不要
- ドキュメントソース: v1 では GitHub HTTPS のみ (SSH / GitLab / S3 等は v2 以降)
- 対応ドキュメント形式: v1 では `.md`/`.mdx`/`.rst`/`.adoc`/`.lhs` の 5 種 (Literate Haskell は Bird-track / LaTeX 両形式)。 `.org`/`.html` は v2 以降
- 対応プログラミング言語 (REQ-008 `function_signatures` 抽出対象、 tree-sitter ベース): v1 では **Python / TypeScript / JavaScript / Rust / Go / Haskell の 6 言語** (Haskell は `tree-sitter-haskell` を採用)。 Kotlin / Swift / Java / C++ / Ruby は v2 以降

### 9.2 ライセンス制約

- polydocs 本体: MIT ライセンスで公開する (um1b/library-docs と同一)
- 依存ライブラリ: **MIT / Apache-2.0 / BSD / MPL-2.0 系のみ**を Rust crate (Cargo.toml の `[dependencies]`) として採用する。GPL v2/v3 / AGPL 系の crate は embed 禁止。GPL 系ツール (例: AsciiDoc parser `asciidoctor`、 RST parser `docutils`) が必要な場合は外部 binary として subprocess (`std::process::Command`) 呼出に限定し、LICENSE NOTICE ファイルに明記する
- AsciiDoc パーサー: `asciidoc-py` (GPLv2+) は embed 禁止。代替として `asciidoctor` (Ruby、MIT ライセンス) を subprocess 経由で呼び出す、または `asciidoc3` (BSD) を採用する。`asciidoctor` を採用する場合は §10.1 前提条件に「Ruby 3.0 以上」を明記する
- embedding モデル: Apache-2.0 ライセンスの all-MiniLM-L6-v2 を標準採用。ユーザーが代替モデルを設定可能

### 9.3 配布形態制約

- **GitHub Release prebuilt binary** を一次配布とする (macOS x86_64/arm64 + Linux x86_64/arm64 + Windows x86_64 の 5 matrix で GitHub Actions cross-compile)。 **Homebrew tap** (`brew install lihs-ie/polydocs/polydocs`) を二次配布、 **`cargo install polydocs`** (crates.io) は dev 用途で支援する
- npm / cargo での配布は v2 以降で検討
- MCP server は単一プロセスで動作し、外部デーモンへの依存を最小化する

## 10. 前提条件

### 10.1 環境前提

- エンドユーザーは Rust toolchain 不要 (prebuilt binary を Homebrew / GitHub Release から直接 install)。 dev contributor は Rust 1.88+ + cargo + (optional) docker / nix を持つこと
- 初回 index 時にインターネット接続 (GitHub HTTPS) が可能であること
- embedding 機能使用時に CPU で all-MiniLM-L6-v2 (約 80MB) をロードできる程度のメモリ (512MB 以上) があること
- SQLite が利用可能なファイルシステム (NFS 等の一部非標準ファイルシステムは除外) であること
- `.adoc` (AsciiDoc) ファイルの index を行う場合、`asciidoctor` (Ruby 実装) を採用する構成では **Ruby 3.0 以上**が必要。`asciidoc3` (BSD) を採用する場合は不要。インストール手順にいずれかを明示する

### 10.2 依存前提

- ドキュメントソースが GitHub の公開リポジトリに存在すること (private repo は GitHub token が設定済みであること)
- preset 外 library の手動 index には docs_path・branch 等の情報をユーザーが把握していること
- eval harness の LLM-as-judge 機能には Anthropic API key が必要であること (keyword overlap 評価は不要)。v1 では Anthropic API のみ対応。OpenAI / Ollama 等の代替プロバイダーは v2 で対応予定

### 10.3 組織前提

- OSS として MIT ライセンスで公開し、コミュニティ維持の最小限のメンテナ体制 (1 名以上) があること
- preset registry のバリデーション CI を GitHub Actions で無料枠内で運用できること

## 11. リスク

| ID | リスク | 影響度 | 発生確率 | 対策 |
|---|---|---|---|---|
| RISK-001 | FTS5 + embedding hybrid で top1 hit rate 95% 目標を達成できない | 高 | 中 | rank fusion 手法 (RRF / linear blend) を複数実装して eval harness で A/B 評価する。90% 未満の場合は retrieval パイプラインの改善を優先課題として v1.1 で継続する。library-docs の top1 hit rate 85% を超えることを最低ラインとする |
| RISK-002 | embedding モデル (all-MiniLM-L6-v2) の初回ダウンロード (80MB) が CI / 制限環境で問題となる | 中 | 中 | FTS5 only モードをデフォルトにして embedding は明示的 `--enable-vector` でオプション有効化とする。CI キャッシュのドキュメントを整備する |
| RISK-003 | sqlite-vec (pre-v1.0) の breaking change 頻発・プラットフォーム対応不足により Windows / ARM 環境で動作しない (2026-05-27 顕在化: `=0.1.10-alpha.4` の crates.io 配布物 packaging bug `sqlite-vec-diskann.c` 同梱漏れにより `cargo build` fail) | 高 | 中 | (a) sqlite-vec の API を polydocs 内 adapter (DAL: Data Access Layer trait) で隠蔽し、sqlite-vec / DuckDB VSS / chromadb embedded 等の代替 vector store に差し替え可能な抽象を v1 から維持する。(b) sqlite-vec の crate version を厳格 pin (Cargo.toml の `=x.y.z`、 ADR-003 v2.0.0 で `=0.1.9` stable 採用に転換) し、 stable 系列 version up / alpha 系列復帰のいずれでも内蔵 eval harness で regression 検証必須。(c) CI マトリクスに macOS (x86_64/arm64) / Linux (x86_64/arm64) / Windows (x86_64) × Rust 1.88/stable を設定し、未対応環境は FTS5 only degraded モードで案内する |
| RISK-004 | GitHub API rate limit (unauthenticated: 60 req/h) が preset validate の大量実行で枯渇する | 中 | 高 | GitHub token を必須化した `--authenticated` モードを提供する。CI での validate は token 必須とし、rate limit ヒット時はリトライとバックオフを実装する |
| RISK-005 | GPL ライブラリ採用による license 汚染: AsciiDoc パーサーで GPLv2+ ライブラリ (`asciidoc-py`) を embed すると MIT 配布の polydocs が GPL 汚染を受ける | 高 | 低 | AsciiDoc は `asciidoctor` (MIT、Ruby subprocess 呼出) または `asciidoc3` (BSD) を採用し、GPLv2+ ライブラリは embed しない。subprocess 化した外部 binary は LICENSE NOTICE ファイルに明記する。RST は `docutils` (BSD) を採用。parse エラーは chunk 単位で隔離して全体 indexing を継続し、失敗ファイルは metrics に記録する |
| RISK-006 | MCP プロトコルの仕様変更 (breaking change) により既存クライアントとの互換性が失われる (2024〜2025 年で 4 回 spec 更新実績) | 高 | **中** | MCP spec バージョンを設定ファイルに明示し、複数バージョンのハンドシェイクをサポートする。spec 更新ごとに changelog watcher が PR を自動生成し、polydocs 側 client 互換テストを CI で実行する |
| RISK-007 | preset registry が成長するにつれ、陳腐化 preset の管理コストが増大し、メンテナが対応できなくなる | 中 | 高 | preset validate CI を weekly で全件実行し、陳腐化検出時は自動で issue を作成する。コミュニティメンテナが自身の library preset を管理できる仕組み (専用 YAML schema + CI 検証による preset PR プロセス) を整備する |
| RISK-008 | eval 採点者バイアス / サンプル数不足による statistical power 不足: LLM-as-judge 1 体・N=20 では採点バイアスが有意判定に影響する | 中 | 高 | v1 受入基準は点推定 (+5pt) のみとし、McNemar 検定は v1.1 必須に延期する。v1.1 では採点者を Opus / Sonnet / Haiku の 3 体多数決に拡張し、サンプルを 60 質問以上に増やす |
| RISK-009 | Context7 / Deepcon の機能拡張 (offline 対応・多形式対応) により polydocs の差別化が薄まる | 中 | 中 | eval harness 同梱・offline-first・プライバシー保護 (ローカル完結) を継続的差別化点として明文化する。eval harness の benchmark 結果を定期公開し、透明性で信頼を構築する |
| RISK-010 | `git blame` 算出 I/O が large repo (chrome / linux など 100k+ file) で indexing throughput を阻害 | 中 | 中 | file 単位 `git blame --porcelain` キャッシュ + 並列度を OS の CPU 数まで上げる。 sparse checkout で docs path のみに限定する既存設計 (REQ-003) が前提なので影響は限定的。 git blame timeout (file あたり 10 秒) を設定し、 timeout 時は `last_updated` を file の最新 commit (git log) にフォールバックして metrics に記録 |
| RISK-011 | `staleness_band` 閾値 (180d / 365d) が library 特性に合わず誤判定: 安定 library (TypeScript / Python 標準ライブラリ等) では 1 年経っても古くないのに `outdated` 警告が出て agent が混乱 | 中 | 中 | (a) 閾値を library ごとに設定ファイル (`presets.yaml` の `staleness_thresholds`) で上書き可能にする。 (b) v1 デフォルトは汎用閾値、 v1.1 でコミュニティから「安定 library」 一覧を募り preset に組み込む。 (c) eval harness で band 誤判定率を測定し、 false positive が 20% を超える場合は閾値再調整 |

## 12. 要件トレーサビリティ

| 要件 ID | ユースケース | 設計書参照 | テストケース |
|---|---|---|---|
| REQ-001 | [UC-002](#uc-002), [UC-003](#uc-003) | [SD-001](../02-system-design/system-design.md#sd-001) | [TST-001](../07-test-specification/test-specification.md#tst-001) |
| REQ-002 | [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-002](../07-test-specification/test-specification.md#tst-002) |
| REQ-003 | [UC-005](#uc-005) | [SD-003](../02-system-design/system-design.md#sd-003) | [TST-003](../07-test-specification/test-specification.md#tst-003) |
| REQ-004 | [UC-002](#uc-002), [UC-008](#uc-008) | [SD-004](../02-system-design/system-design.md#sd-004) | [TST-004](../07-test-specification/test-specification.md#tst-004) |
| REQ-005 | [UC-001](#uc-001), [UC-006](#uc-006) | [SD-005](../02-system-design/system-design.md#sd-005) | [TST-005](../07-test-specification/test-specification.md#tst-005) |
| REQ-006 | [UC-007](#uc-007) | [SD-006](../02-system-design/system-design.md#sd-006) | [TST-006](../07-test-specification/test-specification.md#tst-006) |
| REQ-007 | [UC-006](#uc-006) | [SD-007](../02-system-design/system-design.md#sd-007) | [TST-007](../07-test-specification/test-specification.md#tst-007) |
| REQ-008 | [UC-001](#uc-001), [UC-004](#uc-004) | [SD-008](../02-system-design/system-design.md#sd-008) | [TST-008](../07-test-specification/test-specification.md#tst-008) |
| REQ-009 | [UC-001](#uc-001), [UC-002](#uc-002) | [SD-009](../02-system-design/system-design.md#sd-009) | [TST-009](../07-test-specification/test-specification.md#tst-009) |
| REQ-010 | [UC-009](#uc-009) | [SD-010](../02-system-design/system-design.md#sd-010) | [TST-010](../07-test-specification/test-specification.md#tst-010) |
| REQ-011 | [UC-003](#uc-003) | [SD-011](../02-system-design/system-design.md#sd-011) | [TST-011](../07-test-specification/test-specification.md#tst-011) |
| REQ-012 | [UC-010](#uc-010) | [SD-012](../02-system-design/system-design.md#sd-012) | [TST-012](../07-test-specification/test-specification.md#tst-012) |
| REQ-013 | [UC-001](#uc-001), [UC-005](#uc-005), [UC-010](#uc-010) | [SD-013](../02-system-design/system-design.md#sd-013) | [TST-013](../07-test-specification/test-specification.md#tst-013) |
| REQ-NF-001 | [UC-001](#uc-001) | [SD-005](../02-system-design/system-design.md#sd-005) | [TST-020](../07-test-specification/test-specification.md#tst-020) |
| REQ-NF-002 | [UC-001](#uc-001) | [SD-005](../02-system-design/system-design.md#sd-005) | [TST-021](../07-test-specification/test-specification.md#tst-021) |
| REQ-NF-003 | [UC-002](#uc-002) | [SD-001](../02-system-design/system-design.md#sd-001) | [TST-022](../07-test-specification/test-specification.md#tst-022) |
| REQ-NF-004 | [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-023](../07-test-specification/test-specification.md#tst-023) |
| REQ-NF-005 | [UC-005](#uc-005) | [SD-003](../02-system-design/system-design.md#sd-003) | [TST-024](../07-test-specification/test-specification.md#tst-024) |
| REQ-NF-006 | [UC-001](#uc-001) | [SD-005](../02-system-design/system-design.md#sd-005) | [TST-025](../07-test-specification/test-specification.md#tst-025) |
| REQ-NF-010 | [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-030](../07-test-specification/test-specification.md#tst-030) |
| REQ-NF-011 | [UC-002](#uc-002), [UC-005](#uc-005) | [SD-003](../02-system-design/system-design.md#sd-003) | [TST-031](../07-test-specification/test-specification.md#tst-031) |
| REQ-NF-012 | [UC-001](#uc-001) | [SD-005](../02-system-design/system-design.md#sd-005) | [TST-032](../07-test-specification/test-specification.md#tst-032) |
| REQ-NF-020 | [UC-003](#uc-003) | [SD-011](../02-system-design/system-design.md#sd-011) | [TST-040](../07-test-specification/test-specification.md#tst-040) |
| REQ-NF-021 | [UC-001](#uc-001), [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-041](../07-test-specification/test-specification.md#tst-041) |
| REQ-NF-022 | [UC-003](#uc-003) | [SD-011](../02-system-design/system-design.md#sd-011) | [TST-042](../07-test-specification/test-specification.md#tst-042) |
| REQ-NF-030 | [UC-001](#uc-001) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-050](../07-test-specification/test-specification.md#tst-050) |
| REQ-NF-031 | [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-051](../07-test-specification/test-specification.md#tst-051) |
| REQ-NF-032 | [UC-002](#uc-002) | [SD-001](../02-system-design/system-design.md#sd-001) | [TST-052](../07-test-specification/test-specification.md#tst-052) |
| REQ-NF-040 | (全 UC 共通) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-060](../07-test-specification/test-specification.md#tst-060) |
| REQ-NF-041 | [UC-004](#uc-004) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-061](../07-test-specification/test-specification.md#tst-061) |
| REQ-NF-042 | (全 UC 共通) | [SD-002](../02-system-design/system-design.md#sd-002) | [TST-062](../07-test-specification/test-specification.md#tst-062) |
| REQ-NF-050 | [UC-010](#uc-010) | [SD-012](../02-system-design/system-design.md#sd-012) | [TST-070](../07-test-specification/test-specification.md#tst-070) |
| REQ-NF-051 | [UC-010](#uc-010) | [SD-012](../02-system-design/system-design.md#sd-012) | [TST-071](../07-test-specification/test-specification.md#tst-071) |
| REQ-NF-052 | [UC-010](#uc-010) | [SD-012](../02-system-design/system-design.md#sd-012) | [TST-072](../07-test-specification/test-specification.md#tst-072) |

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review 反映: AsciiDoc license 修正 (RISK-005/§9.2)、MCP spec バージョン更新 (REQ-002/REQ-NF-041/§2.2)、REQ-005 受入基準 v1/v1.1 二段化、負荷条件明記 (REQ-NF-001/002)、function_signatures 対象言語明示 (REQ-008)、version 差分定義 4 分類化 (REQ-007/UC-006)、sqlite-vec DAL abstraction (RISK-003)、git log path-filter 仕様 (REQ-003/UC-005)、RISK-008/RISK-009 新規追加 |
| 1.1.1 | 2026-05-24 | lihs | iter 2 review 残存 HIGH-1 + MEDIUM 反映 (PR レベル fix): REQ-NF-032 ステップ数の数え方明文化 (手動 4 + 動作確認 1 = 計 5)、 REQ-NF-003 単位を chunks/sec 換算で REQ-NF-001/002 と整合化、 §9.1 に対応プログラミング言語 5 言語制約 (Python/TypeScript/JavaScript/Rust/Go) を追記。 status: review → approved |
| 1.1.2 | 2026-05-24 | lihs | Haskell サポートを v1 範囲に格上げ (lihs 指示): §2.2 対象外から `.lhs` (Literate Haskell) を除外し v1 対象へ、 REQ-007 対応形式を 4 → 5 種 (`.lhs` 追加、 Bird-track + LaTeX 両形式) に拡張、 REQ-008 function_signatures 対象言語を 5 → 6 言語 (`tree-sitter-haskell` 追加) に拡張、 §9.1 制約条件を 5 種/5 言語 → 5 種/6 言語に修正。 servant コース等 Haskell エコシステムが v1 から index 可能に |
| 1.2.0 | 2026-05-24 | lihs | **ドキュメント鮮度の可視化を Must 要件として追加** (lihs 指示): REQ-013「ドキュメント鮮度の可視化」 新設 — 各 chunk に `last_updated` / `age_days` / `staleness_band` (fresh/recent/stale/outdated) / `is_latest` / `commits_behind` の 5 フィールドを必ず付与、 MCP rendered text に `[updated: <date>, N days ago, <band>]` 注釈を prepend、 stale/outdated に `⚠️` marker、 `polydocs list` に library 別 freshness summary 表示。 REQ-008 受入基準を改訂し `last_updated` を **chunk 行範囲の git blame 由来** と明文化 (従来の「git log」 = file 全体粒度を明確化)。 UC-001 事後条件 + 基本フローに staleness 情報伝搬を追加。 §12 トレーサビリティに REQ-013 追加。 status: approved → review (新規 Must 要件追加のため再 review) |
| 1.2.1 | 2026-05-24 | lihs | **iter 3 review HIGH 2 + MEDIUM 3 反映 → iter 4 review approve**: [HIGH-1] REQ-013 受入基準末尾に `git blame --porcelain` file 単位 amortize 実装方針を追記、 REQ-NF-003 に chunk 単位 blame 禁止の注記を追加。 [HIGH-2] UC-005 基本フロー step 7 (staleness 情報再計算) を新規追加 (旧 step 7 → step 8)、 UC-010 概要に `last_indexed` / `commits_behind` / `age_days` 出力の記述を追記。 [MEDIUM-1] §3 用語表に `staleness_band` / `commits_behind` / `git blame` 3 エントリを追加。 [MEDIUM-2] §11 リスク表に RISK-010 (blame I/O) を新規追加。 [MEDIUM-3] §11 リスク表に RISK-011 (band false positive) を新規追加。 iter 4 reviewer 判定: CRITICAL/HIGH/MEDIUM 0 / LOW 2 (PR fix で SD-013 吸収可) で **approve**。 status: review → approved |
| 1.3.0 | 2026-05-24 | lihs | **実装言語を Python → Rust に変更** (lihs 指示、 基本設計書 grill-me で確定): §1.1 配布記述、 REQ-NF-032 (5 ステップ install) の `pip install` を `brew install` or GitHub Release DL に置換、 REQ-NF-040 を「Python 3.11 以上」 から「Rust 1.75+ (dev) / end user は Rust 不要」 に変更、 §9.1 言語制約を Python 3.11+ → Rust 1.75+ (Edition 2021)、 §9.3 配布形態を pip install → GitHub Release prebuilt + Homebrew tap + cargo install (dev)、 §10.1 前提条件を Python 3.11+ → end user は Rust 不要 (prebuilt binary)、 RISK-003 の CI マトリクスを Python 3.11/3.12 → Rust 1.75/stable に修正、 sqlite-vec の version pin 記述を Cargo.toml `=x.y.z` 形式に明示。 library-docs は fork せず参考のみと明文化。 MINOR bump (実装言語変更は機能 scope 変更ではないが、 実装制約として影響大のため)、 status: approved 据え置き (PR fix 扱い、 既存 REQ/UC への機能影響なし) |

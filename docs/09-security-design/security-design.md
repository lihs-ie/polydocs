---
title: セキュリティ設計書 — polydocs
version: "1.3.0"
created: 2026-05-24
last_updated: 2026-05-25
status: approved
author: lihs
---

# セキュリティ設計書 — polydocs

## 1. はじめに

### 1.1 目的

本文書は polydocs のセキュリティ設計を定義する。STRIDE 脅威モデルに基づいて脅威を列挙・評価し、各脅威への対策を SEC-XXX / THR-XXX 識別子で管理する。GitHub token 管理・subprocess 引数エスケープ・preset allowlist・依存パッケージ脆弱性対策・SBOM 生成・機密情報の取り扱い・監査ログ・セキュリティ更新方針を包括的に記述する。

### 1.2 設計判断台帳 v3 との対応

| 論点 # | 採用案 | 本文書での展開箇所 |
|---|---|---|
| 14 | **OS credential store (keyring crate) + env fallback** | §4 GitHub token 管理 |
| 15 | **cargo-cyclonedx (CycloneDX 1.5) + cargo-audit + Dependabot** | §7 依存パッケージ管理、§8 SBOM 生成 |

### 1.3 関連文書

| 関係 | 文書 | 参照内容 |
|---|---|---|
| 上流 | [要件定義書 v1.3.0](../01-requirements/requirements-specification.md) | REQ-009 (認証)、REQ-011 (trust allowlist)、REQ-NF-040〜052 (セキュリティ NF) |
| 上流 | [基本設計書 v1.4.0](../02-system-design/system-design.md) | SD-010 (認証設計) |
| 上流 | [ACL 設計書](../03-detailed-design/acl.md) | DD-203 Git2Adapter (token 利用)、DD-201/202 subprocess |
| 上流 | [DB 設計書](../05-database-design/database-design.md) | metrics_events テーブル (監査ログ) |
| 上流 | [インフラ設計書](../08-infrastructure-design/infrastructure-design.md) | cargo-audit (INF-015)、Dependabot (INF-014) |
| 上流 | [API 仕様書](../04-api-specification/api-specification.md) | polydocs auth コマンド (API-021) |

---

## 2. 脅威モデル (STRIDE)

### 2.1 対象スコープ

```mermaid
graph LR
    subgraph TrustBoundary["Trust Boundary: ローカルマシン"]
        CLI["polydocs CLI\n(ユーザープロセス)"]
        MCP["polydocs MCP server\n(stdio)"]
        SQLite["SQLite DB\n(~/.local/share/polydocs/)"]
        Keychain["OS Keychain\n(GitHub token)"]
    end

    subgraph External["External (信頼しない)"]
        GitHub["GitHub API\n(git clone/fetch)"]
        HuggingFace["HuggingFace\n(model DL)"]
        PresetRepo["Preset YAML\n(外部 URL)"]
        Editor["Editor Process\n(Claude Code / Cursor)"]
    end

    CLI -->|"read/write (POSIX)"| SQLite
    CLI -->|"keyring crate"| Keychain
    MCP -->|"read (POSIX)"| SQLite
    Editor -->|"stdio JSON-RPC"| MCP
    CLI -->|"GITHUB_TOKEN / keychain"| GitHub
    CLI -->|"HTTPS"| HuggingFace
    CLI -->|"HTTPS (trust check)"| PresetRepo
```

**Trust boundary**: ローカルマシン上のプロセス / ファイルシステム。外部ネットワーク通信はすべて信頼しない。

### 2.2 STRIDE 脅威一覧

#### THR-001: Spoofing — Preset 供給元の偽装

| 項目 | 内容 |
|---|---|
| 脅威 | 悪意ある第三者が正規 preset リポジトリを模倣した YAML を公開し、ユーザーが `polydocs add` を実行する |
| 影響 | 悪意ある Git URL からドキュメントが index される。信頼できない外部リポジトリへのアクセス |
| 対策 | SEC-001 preset allowlist (REQ-011)。未知 origin の `polydocs add --url` は interactive 確認を要求 |

#### THR-002: Tampering — SQLite DB ファイルの改ざん

| 項目 | 内容 |
|---|---|
| 脅威 | ローカルの悪意あるプロセスまたはユーザーが SQLite ファイルを直接改ざんし、不正なコンテンツを inject する |
| 影響 | MCP server 経由で AI agent に不正なドキュメント内容が提供される |
| 対策 | SEC-002 ファイルシステム権限 (0600)。polydocs は DB ファイルを user-only 書き込みで作成する |

#### THR-003: Repudiation — セキュリティイベントの否認

| 項目 | 内容 |
|---|---|
| 脅威 | 誰がいつ library を追加・削除したか、どの token が使われたかが追跡できない |
| 影響 | インシデント発生時の原因特定が困難 |
| 対策 | SEC-003 監査ログ (metrics_events テーブルに security event を記録。§10 参照) |

#### THR-004: Information Disclosure — GitHub token 漏洩

| 項目 | 内容 |
|---|---|
| 脅威 | GitHub token がログファイル / プロセス環境変数 / エラーメッセージに露出する |
| 影響 | token 窃取による GitHub リポジトリへの不正アクセス |
| 対策 | SEC-004 token log masking (tracing の span に token を含めない)、SEC-005 OS keychain 保存、SEC-006 env fallback |

#### THR-005: Denial of Service — 巨大リポジトリによる disk 枯渇

| 項目 | 内容 |
|---|---|
| 脅威 | ユーザーが意図的または誤って非常に大きいリポジトリを `polydocs add` し、disk を埋め尽くす |
| 影響 | ローカルマシンの disk 枯渇 |
| 対策 | SEC-007 sparse checkout (docs-path のみ clone)、SEC-008 index サイズ上限警告 (chunk 数 > 50,000 で WARN ログ) |

#### THR-006: Denial of Service — MCP server の過負荷

| 項目 | 内容 |
|---|---|
| 脅威 | Editor (Claude Code 等) が短時間に大量の `search` call を送り、SQLite がロックされる |
| 影響 | MCP server の応答遅延 / タイムアウト |
| 対策 | SEC-009 SQLite busy_timeout=5000ms (DB 設計書 DB-PRG-003)。MCP server はシングルプロセス + WAL モードで read 並列可能 |

#### THR-007: Elevation of Privilege — subprocess injection

| 項目 | 内容 |
|---|---|
| 脅威 | asciidoctor / docutils 呼び出し時に引数 inject でシェルコマンドが実行される |
| 影響 | ローカルマシン上での任意コマンド実行 |
| 対策 | SEC-010 `std::process::Command::arg()` (shell を介さない直接 exec)。入力パスの path traversal 検証 |

---

## 3. 認証・認可

### 3.1 認証方針

polydocs は **single user CLI** である。認証対象は GitHub API アクセスのみ。

| 項目 | 設計 |
|---|---|
| 認証プロトコル | GitHub Personal Access Token (PAT) または Fine-grained token |
| 認可 | 不要。polydocs はユーザー自身のローカル環境で動作し、multi-user アクセス制御は不要 |
| 例外 | preset trust allowlist (REQ-011) は origin レベルの「信頼」管理 (認可ではなく allowlist) |

### 3.2 必要な GitHub token スコープ

| スコープ | 用途 | 必須 |
|---|---|---|
| `repo` (read) | private リポジトリの docs clone | private repo 使用時のみ |
| `public_repo` (read) | public リポジトリの docs clone | 常に必要 |
| `read:user` | token 有効性確認 (`polydocs auth status`) | 任意 |

> Public repo のみ使用する場合、token なしでも `polydocs add --url` が動作する (GitHub unauthenticated rate limit: 60 req/h)。

---

## 4. GitHub token 管理 (論点 14)

### 4.1 SEC-004: token 取得優先順位

```mermaid
flowchart TD
    A["polydocs コマンド実行"] --> B{"OS Keychain\nに token あり?"}
    B -->|Yes| C["keyring crate\nから取得"]
    B -->|No| D{"GITHUB_TOKEN\nenv var あり?"}
    D -->|Yes| E["env から取得\n(警告ログ: env fallback)"]
    D -->|No| F{"GitHub アクセス\n必要?"}
    F -->|Yes| G["AuthError\n(exit code 5)\n'run polydocs auth login'"]
    F -->|No| H["token なしで続行\n(public repo / FTS5 のみ)"]
    C --> I["GitHub API 呼び出し"]
    E --> I
```

### 4.2 SEC-005: OS keychain 保存 (keyring crate)

```rust
// polydocs-presentation/src/cli/auth.rs
use keyring::Entry;

const SERVICE_NAME: &str = "polydocs";
const USERNAME: &str = "github-token";

pub fn save_token(token: &str) -> Result<(), keyring::Error> {
    let entry = Entry::new(SERVICE_NAME, USERNAME)?;
    entry.set_password(token)
}

pub fn load_token() -> Result<Option<String>, keyring::Error> {
    let entry = Entry::new(SERVICE_NAME, USERNAME)?;
    match entry.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn delete_token() -> Result<(), keyring::Error> {
    let entry = Entry::new(SERVICE_NAME, USERNAME)?;
    entry.delete_credential()
}
```

| OS | バックエンド |
|---|---|
| macOS | Keychain (Security.framework) |
| Linux | libsecret (GNOME Keyring / KWallet) |
| Windows | Windows Credential Manager |

### 4.3 SEC-006: polydocs auth コマンド (API-021)

```bash
# login: token を対話入力してキーチェーンに保存
$ polydocs auth login
GitHub Personal Access Token: ****
✓ Token saved to system keychain.

# logout: キーチェーンから削除
$ polydocs auth logout
✓ Token removed from system keychain.

# status: token 存在確認 (token 値は表示しない)
$ polydocs auth status
✓ Token found in system keychain (scopes: repo, public_repo)
```

> **SEC-006 監査ログとの整合**: §10.1 の `auth (status: success)` 行では token の末尾 4 文字を `detail` に記録する。末尾 4 文字は GitHub PAT (`ghp_xxxxx`) の単独復元に使用できず、PAT 漏洩リスクは生じない。これは SEC-006 の「token 平文未保存」要件の許容範囲内とする (DB-006 `detail` 列への記録は masked 扱い)。

### 4.4 SEC-007: token rotation 方針

GitHub PAT の有効期限が切れた場合:
1. polydocs は `AuthError` を返す (exit code 5)
2. ユーザーが `polydocs auth logout && polydocs auth login` で更新
3. Fine-grained token は GitHub 側で expiry 設定可能 (推奨: 90日)

---

## 5. Sandbox / 引数エスケープ (SEC-010)

### 5.1 subprocess 呼び出し方針

asciidoctor (DD-201) / docutils (DD-202) はローカルインストール済みツールを subprocess で起動する。**シェルを介さず** `std::process::Command` の `arg()` メソッドで引数を渡す。

```rust
// polydocs-infrastructure/src/parsers/adoc.rs  (DD-201 AdocParser — ACL 設計書 acl.md §4.2 と一致)
use std::process::{Command, Stdio};
use std::io::Write;

pub fn parse(&self, content: &str) -> Result<ParsedDocument, ParserError> {
    // stdin に content を流し stdout を受ける pipe 方式 (acl.md §4.2 AdocParser::parse と同一)
    // shell=false: Command::arg は OS レベルで直接 exec し、
    // シェルメタキャラクタ (;, &&, |, $(...) 等) を展開しない
    let mut child = Command::new("asciidoctor")
        .args(["-b", "docbook5", "-o", "-", "-"])  // stdin → stdout
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // content を stdin に書き込む
    if let Some(stdin) = child.stdin.take() {
        let mut stdin = stdin;
        stdin.write_all(content.as_bytes())?;
        // stdin を drop することで EOF を通知
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(ParserError::SubprocessFailed {
            command: "asciidoctor".into(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    // docbook5 XML を ParsedDocument に変換 ...
    Ok(parse_docbook(&output.stdout)?)
}
```

### 5.2 path traversal 防止

ユーザー指定の `--docs-path` / `--base-url` は以下を検証する:

```rust
pub fn validate_docs_path(path: &str) -> Result<(), ValidationError> {
    let normalized = Path::new(path).components().collect::<Vec<_>>();
    if normalized.iter().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(ValidationError::PathTraversal(path.to_string()));
    }
    Ok(())
}
```

### 5.3 subprocess タイムアウト

| subprocess | タイムアウト | 実装 |
|---|---|---|
| asciidoctor | 10 秒 | `tokio::time::timeout` |
| docutils (rst2html) | 10 秒 | `tokio::time::timeout` |

タイムアウト超過時は `AclError::Timeout` を返し、プロセスを kill する。

---

## 6. Preset allowlist (SEC-001)

### 6.1 REQ-011 trust allowlist 設計

`polydocs trust` コマンド (API-019 / DD-110 ManageTrustUseCase) で origin URL prefix を allowlist に登録する。

allowlist ファイルの配置は XDG Base Directory Specification に準拠する (HIGH-3 対応):

```
$XDG_CONFIG_HOME/polydocs/allowlist.yaml  (fallback: ~/.config/polydocs/allowlist.yaml)
```

```yaml
# $XDG_CONFIG_HOME/polydocs/allowlist.yaml (通常 ~/.config/polydocs/allowlist.yaml)
version: 1
trusted_origins:
  - "https://github.com/lihs-ie/"
  - "https://github.com/axodotdev/"
```

> v1.0 → v1.1 で `~/.polydocs/allowlist.yaml` (旧) から XDG パスに移行した。polydocs は起動時に旧パスも読み込み、XDG パスに自動マイグレーションする (後方互換)。

### 6.2 trust チェックフロー

```mermaid
flowchart TD
    A["polydocs add --url <URL>"] --> B{"URL prefix が\nallowlist に含まれる?"}
    B -->|Yes| C["そのまま clone"]
    B -->|No| D{"--ci フラグ?"}
    D -->|Yes| J["TrustDenied (exit 2)\n非対話環境での unknown origin は拒否\n(SD-011 / REQ-011)"]
    D -->|No| F{"interactive\n(stdin が TTY)?"}
    F -->|Yes| G["'Trust this origin? [y/N]:'\nユーザー確認"]
    G -->|y| H["allowlist に追加 + clone"]
    G -->|N| I["Abort (exit 2)"]
    F -->|No| J
```

### 6.3 組み込み信頼 origin

公式 preset リポジトリは allowlist なしで信頼される:

```
https://github.com/lihs-ie/polydocs-presets/
```

---

## 7. 依存パッケージ管理 (論点 15)

### 7.1 SEC-011: cargo-audit

```bash
# PR CI・nightly cron 両方で実行
cargo audit --deny warnings
```

- RustSec advisory DB (`https://github.com/RustSec/advisory-db`) を照合
- WARNING 以上が検出された場合は CI fail
- 例外設定: `audit.toml` で特定 advisory を `[advisory] ignore` 可能 (要コメント + issue link)

### 7.2 SEC-012: Dependabot 設定

インフラ設計書 INF-014 参照。sqlite-vec は ADR-003 により厳格 pin のため Dependabot から除外。

```yaml
# .github/dependabot.yml
updates:
  - package-ecosystem: cargo
    ignore:
      - dependency-name: "sqlite-vec"
        reason: "Strictly pinned to 0.1.9 per ADR-003 v2.0.0"
```

### 7.3 SEC-013: supply chain attack 対策

| 対策 | 内容 |
|---|---|
| `Cargo.lock` commit | ライブラリ用途だが OSS binary のため lock commit 推奨 |
| `[patch]` セクション禁止 | `Cargo.toml` の `[patch]` で依存を差し替える PR は reject |
| crates.io のみ | git 依存 (`git = "..."`) は原則禁止 (sqlite-vec は crates.io 配布のため OK) |

---

## 8. SBOM 生成 (論点 15)

### 8.1 SEC-014: cargo-cyclonedx

リリース時に CycloneDX 1.5 形式の SBOM を自動生成する。

```bash
# .github/workflows/release.yml (cargo-dist 前後)
cargo cyclonedx --format json --output-file polydocs-v${VERSION}.sbom.cdx.json
```

生成物: `polydocs-v1.0.0.sbom.cdx.json`

### 8.2 SBOM 含有情報

| フィールド | 内容 |
|---|---|
| `bomFormat` | `CycloneDX` |
| `specVersion` | `1.5` |
| `metadata.component.name` | `polydocs` |
| `metadata.component.version` | semver (例: `1.0.0`) |
| `components[]` | 全 crate の name / version / purl / licenses |
| `dependencies[]` | 依存グラフ |

### 8.3 SBOM の公開

GitHub Release の成果物として添付 (INF-009 参照)。コントリビューターおよびエンタープライズユーザーが dependency audit を実施できる。

---

## 9. 機密情報の取り扱い

### 9.1 SEC-015: log masking

GitHub token をログに出力してはならない。`tracing` span / event に token 値を含めない。

```rust
// 良い例
tracing::info!(library = %library_name, "Starting clone");

// 悪い例 (禁止)
tracing::debug!(token = %github_token, "Using token");
```

`GITHUB_TOKEN` 環境変数はプロセス起動後に読み取り、メモリ上の変数に格納する。以降はその変数のみ参照し、env 経由で渡さない。

### 9.2 SEC-016: env var 漏洩防止

subprocess 起動時に環境変数を継承しない:

```rust
use std::process::Command;

// subprocess に GITHUB_TOKEN を継承させない
Command::new("asciidoctor")
    .env_clear()  // 全 env クリア
    .env("PATH", std::env::var("PATH").unwrap_or_default())
    .arg(input_path)
    .output()?;
```

### 9.3 SEC-017: SQLite DB パーミッション

```rust
// polydocs-infrastructure/src/dal/connection.rs
use std::os::unix::fs::PermissionsExt;

pub fn open_connection(path: &Path) -> Result<Connection, rusqlite::Error> {
    let connection = Connection::open(path)?;
    // DB ファイルを user-only (0600) に設定
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o600);
        let _ = std::fs::set_permissions(path, permissions);
    }
    Ok(connection)
}
```

---

## 10. 監査ログ

### 10.1 SEC-003: metrics_events テーブルの security event

DB 設計書 DB-006 (`metrics_events` テーブル) を監査ログとして活用する。

| event_type | 記録タイミング | 備考 |
|---|---|---|
| `auth` (status: success) | `polydocs auth login` 成功時 | token の最後の 4 文字を detail に記録 (SEC-006: 末尾 4 文字は単独では PAT 復元不能、許容範囲として §4 トークン管理に明記) |
| `auth` (status: success) | `polydocs auth logout` 時 | — |
| `index` (status: success) | `AddLibraryUseCase` 成功時 | library 名、origin URL を detail に記録 |
| `index` (status: success) | library 削除時 | library 名を detail に記録 |
| `trust` (status: success) | `ManageTrustUseCase` (add) 時 | origin を detail に記録 |
| `trust` (status: success) | `ManageTrustUseCase` (remove) 時 | origin を detail に記録 |
| `trust` (status: error) | untrusted origin へのアクセス拒否 | origin を detail + error_kind に記録 |
| `auth` (status: error) | token 認証失敗時 | エラー種別を error_kind に記録 (token 値は記録しない) |

> `event_type` の値域は DB 設計書 DB-006 の `search / index / sync / error / auth / trust` flat string と一致させる (dot notation は不採用)。セキュリティイベント詳細は `status` + `error_kind` + `detail` の組み合わせで表現する。

```sql
-- detail 列は DB 設計書 DB-006 に存在 (v1.1.0 で追加)
-- 列名は `timestamp` (DB 設計書 DB-006 source of truth)
-- event_type は flat string、action の区別は detail JSON 内 "action" フィールドで表現 (dot notation 不採用)
INSERT INTO metrics_events (event_type, library, detail, timestamp)
VALUES ('index', 'nextjs', '{"origin":"https://github.com/vercel/next.js","action":"add"}', datetime('now'));
```

### 10.2 監査ログの参照

```bash
# 直近の security events を表示
$ polydocs metrics --format json | jq '.security_events'
```

nightly cron で 24 時間超のレコードを削除 (インフラ設計書 INF-017)。

---

## 11. セキュリティ更新方針

### 11.1 CVE 対応 SLA

| 深刻度 | 定義 | 対応期限 | リリース種別 |
|---|---|---|---|
| CRITICAL (CVSS ≥ 9.0) | リモートコード実行 / 認証バイパス | **7 日以内** | PATCH release |
| HIGH (CVSS 7.0〜8.9) | 機密情報漏洩 / 権限昇格 | **30 日以内** | PATCH release |
| MEDIUM (CVSS 4.0〜6.9) | 部分的な情報開示 / DoS | 次回 MINOR release まで (最長 90 日) | MINOR release |
| LOW (CVSS < 4.0) | 軽微な問題 | バックログ管理 | MINOR release 時に対応 |

### 11.2 SEC-018: CVE 発覚時の対応フロー

```mermaid
flowchart TD
    A["cargo-audit / Dependabot\nCVE 検出"] --> B{"深刻度判定\n(CVSS)"}
    B -->|CRITICAL| C["GitHub Security Advisory\n作成 (private)"]
    B -->|HIGH| C
    B -->|MEDIUM/LOW| D["GitHub Issue 作成\n(public)"]

    C --> E["影響範囲の特定"]
    E --> F["patch branch 作成\n(hotfix/CVE-YYYY-XXXXX)"]
    F --> G["patch 実装 + テスト"]
    G --> H["PATCH release\n(cargo-dist)"]
    H --> I["GitHub Security Advisory\n公開 + CVE 番号取得"]
    I --> J["CHANGELOG.md 更新\nユーザー通知"]

    D --> K["通常開発フロー\n(MINOR release)"]
```

### 11.3 SEC-019: セキュリティ報告先

外部コントリビューターが脆弱性を発見した場合:

1. `SECURITY.md` に記載されたメールアドレス (`lihs.dev@gmail.com`) に報告
2. GitHub の "Report a vulnerability" 機能 (private advisory) を使用
3. **GitHub Issues への public 投稿は避けること** (ゼロデイ開示防止)

### 11.4 SEC-020: sqlite-vec セキュリティ監視

sqlite-vec は厳格 pin (ADR-003) のため Dependabot 対象外。インフラ設計書 INF-013 の watcher で新バージョンを検知し、テスト通過後に pin を更新する。sqlite-vec に CVE が発覚した場合は CRITICAL として SLA 内で対応する。

---

## 12. セキュリティ設計 ID 一覧

| SEC ID | 名前 | 関連 THR | 節 |
|---|---|---|---|
| SEC-001 | preset allowlist | THR-001 | §6 |
| SEC-002 | DB ファイル権限 (0600) | THR-002 | §9.3 |
| SEC-003 | 監査ログ (metrics_events) | THR-003 | §10 |
| SEC-004 | token log masking | THR-004 | §9.1 |
| SEC-005 | OS keychain 保存 (keyring crate) | THR-004 | §4.2 |
| SEC-006 | env fallback (GITHUB_TOKEN) | THR-004 | §4.1 |
| SEC-007 | sparse checkout (disk DoS 防止) | THR-005 | §5 |
| SEC-008 | index サイズ上限警告 | THR-005 | §2.2 |
| SEC-009 | SQLite busy_timeout=5000ms | THR-006 | §2.2 |
| SEC-010 | subprocess arg() + env_clear() | THR-007 | §5 |
| SEC-011 | cargo-audit (RustSec) | — | §7.1 |
| SEC-012 | Dependabot (sqlite-vec 除外) | — | §7.2 |
| SEC-013 | supply chain attack 対策 | — | §7.3 |
| SEC-014 | cargo-cyclonedx (SBOM) | — | §8 |
| SEC-015 | tracing log masking | THR-004 | §9.1 |
| SEC-016 | subprocess env_clear() | THR-004/THR-007 | §9.2 |
| SEC-017 | DB パーミッション設定 | THR-002 | §9.3 |
| SEC-018 | CVE 対応フロー | — | §11.2 |
| SEC-019 | セキュリティ報告先 | — | §11.3 |
| SEC-020 | sqlite-vec セキュリティ監視 | — | §11.4 |

---

## 変更履歴

| バージョン | 日付 | 変更者 | 変更内容 |
|---|---|---|---|
| 1.0.0 | 2026-05-24 | lihs | 初版作成 |
| 1.1.0 | 2026-05-24 | lihs | iter 1 review CRITICAL 8 + HIGH 13 + MEDIUM 5 反映: [CRITICAL-1] §9.3 crate path を polydocs-sqlite → polydocs-dal に修正。[CRITICAL-4] §10.1 INSERT SQL の created_at → timestamp に修正 (DB-006 整合)。[CRITICAL-5] §10.1 INSERT SQL で DB-006 schema に追加された detail 列を使用するよう修正。[HIGH-3] §6.1 allowlist.yaml path を XDG_CONFIG_HOME 準拠に変更・後方互換マイグレーション方針を追記。[HIGH-10] §5.1 asciidoctor 呼び出しを file path 渡し → stdin pipe 方式に修正 (acl.md §4.2 AdocParser と一致)。[HIGH-13] §6.2 mermaid の --force フラグを --ci フラグに変更 (SD-011 / REQ-011 整合)。[MEDIUM-4] §11.1 CVE SLA MEDIUM に最長 90 日の上限を設定。[MEDIUM-8] §10.1 event_type dot notation を DB-006 flat string と整合させ detail + error_kind で詳細表現。 |
| 1.2.0 | 2026-05-24 | lihs | iter 2 review HIGH 2 + MEDIUM 1 反映: [09 SEC HIGH-A] §10.1 SQL 例の event_type を dot notation `'library.add'` から snake_case `'index'` に修正・action 区別を detail JSON 内 `"action":"add"` フィールドで表現 (dot notation 不採用方針と整合)。[MEDIUM-NEW-LOW-2] §4.3 に SEC-006 監査ログ整合注記を追記 (token 末尾 4 文字記録は PAT 復元不能・許容範囲を明文化)。status: review (iter 3 reviewer 待ち) |
| 1.3.0 | 2026-05-25 | lihs | crate 命名統一に追従: 8 crate → 4 crate (`polydocs-presentation` / `polydocs-use-case` / `polydocs-domain` / `polydocs-infrastructure`)。§4.2 keyring crate 使用パス polydocs-cli → polydocs-presentation/src/cli に変更。§5.1 asciidoctor parser パス polydocs-parsers → polydocs-infrastructure/src/parsers に変更。§9.3 DB パーミッション設定パス polydocs-dal → polydocs-infrastructure/src/dal に変更。関連ファイル: infrastructure-design v1.3.0 / ADR-001 v2.0.0。 |

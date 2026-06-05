# TODO-015: Git2Cloner 実装 (`Cloner` trait impl — sparse checkout)

**タイトル**: `polydocs-infrastructure` (git/ mod) に git2 を用いた sparse checkout と HEAD SHA 取得・diff paths を実装する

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

# TODO-016: Git2GitClient 実装 (blame amortize cache — `GitClient` trait impl)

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

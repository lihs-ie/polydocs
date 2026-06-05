# TODO-025: SyncLibraryUseCase 実装 (UC-005)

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

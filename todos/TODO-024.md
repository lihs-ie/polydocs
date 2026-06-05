# TODO-024: AddLibraryUseCase 実装 (UC-002 / UC-003)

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

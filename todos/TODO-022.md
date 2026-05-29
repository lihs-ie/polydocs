# TODO-022: HuggingFace モデルダウンロード実装

**タイトル**: all-MiniLM-L6-v2 の初回ダウンロード・キャッシュ機構を実装する

**Why**: `--offline` フラグや制限環境での動作保証のために、モデルが既にローカルに存在する場合はダウンロードをスキップする仕組みが必要。RISK-002 (initial download ~80MB が CI / 制限環境で問題になる) の mitigation。

**関連仕様書 ref**: infrastructure.md §3 `HuggingFaceModelDownloader` / SD-010 / system-design.md §10.1 (all-MiniLM-L6-v2 ~80MB 初回ロード) / RISK-002

**DoD**:
- 初回 `polydocs add` または `polydocs serve` 時に all-MiniLM-L6-v2 が HuggingFace から自動ダウンロードされること
- キャッシュ済みの場合はダウンロードをスキップすること
- `POLYDOCS_OFFLINE=1` 時にダウンロードを試みないこと (EmbedderError::Unavailable)

**依存 TODO**: TODO-021

**見積感**: M

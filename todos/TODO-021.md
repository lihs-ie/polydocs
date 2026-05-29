# TODO-021: CandleEmbedder 実装 (all-MiniLM-L6-v2、384 dim)

**タイトル**: `polydocs-infrastructure` (embed/ mod) に candle-core 0.10.2 + tokenizers 0.23.1 を用いた all-MiniLM-L6-v2 推論を実装する

**Why**: REQ-005 の vector 検索側。all-MiniLM-L6-v2 は 384 dim / ~80MB / Apache-2.0 ライセンスで、accuracy・軽量性のバランスが最適 (基本設計書 §4.3 設計判断 #3)。`embed_batch` 利用で AddLibrary / SyncLibrary の chunking 後に一括 embed することで N 回推論を削減する。

**関連仕様書 ref**: domain.md §9.2 `Embedder` trait (DD-056) / infrastructure.md §3 `CandleEmbedder` / SD-005 / REQ-005 / system-design.md §4.3 (candle-core 0.10.2, tokenizers 0.23.1, all-MiniLM-L6-v2 ~80MB) / use-case.md §10.3 (embed_batch 利用) / DD-074 (EmbeddingDimInvariantPolicy)

**DoD**:
- `CandleEmbedder::embed(text) -> Result<Embedding, EmbedderError>` と `embed_batch` が実装されること
- 出力の `Embedding` が dim=384 の不変条件を満たすこと (DD-074)
- proptest TST-091: `Embedding::new` に dim≠384 のベクタを渡すと常に `Err` を返すことを proptest で検証すること (test-spec §8.1 TST-091)
- `--no-embed` / `POLYDOCS_OFFLINE=1` 時に `EmbedderError::Unavailable` が返り、FTS5 only で継続できること
- model file が XDG_DATA_HOME 準拠のパス (`$XDG_DATA_HOME/polydocs/models/`) に配置されること (infrastructure.md §7.3 設計判断 #10)
- embedding model ロード失敗時に `EmbedderError::ModelNotFound` が返ること

**依存 TODO**: TODO-007

**見積感**: L

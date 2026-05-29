# TODO-010: HybridSearchService 実装 (polydocs-domain ドメインサービス)

**タイトル**: FTS5 BM25 + Vector RRF の統合 search ロジックを Domain Service として実装する

**Why**: REQ-005 の中核。RRF の計算ロジック自体は純粋関数だが、DocStore / VectorStore / Embedder trait を呼び出す非同期コードのため、ドメインサービスとして Domain 内に置きつつ trait 越しに Infrastructure を呼ぶ設計。v1 scope cut の +5pt 目標を達成するための根幹。

**関連仕様書 ref**: domain.md §7.1 HybridSearchService / SD-005 (RRF 計算式: α=1.0/β=1.0/k=60 デフォルト) / REQ-005 / ADR-001

**DoD**:
- `HybridSearchService::search(query, library?, limit, mode) -> Result<Vec<ScoredDocument>, HybridSearchError>` が実装されること
- RRF 計算式: `score = α / (k + rank + 1) + β / (k + rank + 1)` で デフォルト α=1.0 / β=1.0 / k=60.0
- `SearchMode::Hybrid` / `Keyword` / `Semantic` の 3 モードが実装されること
- `Hybrid` モードで FTS5 と Vector 検索が `tokio::join!` で並行実行されること
- mock `DocStore` / `VectorStore` / `Embedder` を DI したユニットテストで RRF fuse ロジックが検証されること
- proptest TST-092: 上位 k 件の RRF score が単調非増加であることを proptest で検証すること (test-spec §8.1 TST-092)

**依存 TODO**: TODO-007 / TODO-008

**見積感**: M

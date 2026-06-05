# TODO-009: ChunkingService 実装 (Domain 内 impl — ADR-002)

**タイトル**: heading-first + token cap 512 + code block intact chunking の純粋ロジック実装

**Why**: REQ-009 の Must 要件。コードブロックを chunk 境界で分断しない (fenced code block の開始・終了タグが同一 chunk 内に収まる) ことは retrieval 品質に直結する。library-docs の弱点を解消する中核ロジック。ADR-002 の 4 条件を満たすため Domain 内 impl。

**関連仕様書 ref**: domain.md §7.3 ChunkingService / SD-009 (hybrid chunking: heading-first + token cap 512 + code block boundary preserve) / REQ-009 / ADR-002 / DD-073 (CodeBlockIntactPolicy)

**DoD**:
- `ChunkingService::chunk(content: &str, base_line: u32) -> Result<Vec<Chunk>, ChunkerError>` が実装されること
- token cap が **512** であること (SD-009 の値をそのまま使用)
- 全 chunk で ` ``` ` fenced code block の開始タグと終了タグの対が同一 chunk 内に収まること
- コードブロック途中での切断が発生しないことをプロパティベーステスト (proptest または自前の境界値テスト) で検証すること
- proptest TST-093: 入力テキストの全単語が chunk 出力に含まれること (test-spec §8.1 TST-093)
- proptest TST-094: NUL 文字を含む入力が安全に処理されること (Err を返すか NUL を除外すること) (test-spec §8.1 TST-094)
- `cargo test` で unit test が通ること

**依存 TODO**: TODO-007

**見積感**: M

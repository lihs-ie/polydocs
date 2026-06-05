# TODO-033: criterion ベンチマーク (search latency / indexing throughput)

**タイトル**: criterion 0.8 を用いた search latency p95 と indexing throughput のベンチマークを実装する

**Why**: REQ-NF-001 (FTS5 p95 100ms 以下) / REQ-NF-002 (hybrid p95 200ms 以下) / REQ-NF-003 (100 chunks/sec 以上) を客観的に検証するため。60,000 chunk 規模 (10 library × 6,000 chunks/library) の実際の負荷で計測する。

**関連仕様書 ref**: REQ-NF-001 (FTS5 p95 **100ms 以下**、60,000 chunk 規模) / REQ-NF-002 (hybrid p95 **200ms 以下**) / REQ-NF-003 (**100 chunks/sec 以上**) / system-design.md §4.3 (criterion 0.8 [dev-dependencies])

**DoD**:
- `benches/search.rs` で `polydocs search` の p95 latency が 60,000 chunk index に対して FTS5 **100ms 以下** / hybrid **200ms 以下** であること
- `benches/indexing.rs` で `.md` 1,000 ファイル ≒ 6,000 chunks の indexing が **60 秒以内** (= 100 chunks/sec 以上) であること
- nightly cron (`pkf run bench`) で benchmark が自動実行されること

**依存 TODO**: TODO-032

**見積感**: M

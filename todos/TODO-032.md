# TODO-032: eval harness (polydocs eval) と 20 質問 benchmark 実装

**タイトル**: `EvalRetrievalUseCase` を使った `polydocs eval` コマンドと内蔵 20 質問 benchmark (5 library × 4 問) を実装し、v1 目標「FTS5 only 比 +5pt 以上」を検証する

**Why**: REQ-006 (Should) + v1 scope cut の合意目標。eval harness なしにはリリース品質の客観的な根拠が得られない。RRF パラメータ grid search (`--grid-search`: α ∈ {0.5,1.0,2.0} × β ∈ {0.5,1.0,2.0} × k ∈ {30,60,120} の 27 通り) により最適パラメータを決定する。

**関連仕様書 ref**: SD-006 / REQ-006 / REQ-NF-006 (v1 目標: FTS5 only 比 +5pt 以上) / use-case.md §3.1 DD-109 EvalRetrievalUseCase / system-design.md §10.8 (20 質問 benchmark + REQ-013 staleness 5 問 = 計 25 問)

**DoD**:
- `polydocs eval --library nextjs` が top1/top3/top10 hit rate / p50/p95 latency を JSON および Markdown 表で出力すること
- 内蔵 benchmark が 5 library × 4 問 = 20 問 + REQ-013 staleness 検証 5 問 = 計 25 問を含むこと
- `--grid-search` で 27 通りの α/β/k grid search が実行され、最適値が `~/.config/polydocs/config.toml` に書き出されること
- LLM-as-judge 採点モード (`ANTHROPIC_API_KEY` env 設定時): Anthropic Claude Opus を使用し **accuracy / completeness / hallucination_risk の 3 軸 0-5 scale** で採点すること。threshold: accuracy ≥ 4 かつ hallucination_risk ≤ 1 を合格とする (test-spec §7.4 / REQ-006)
- keyword overlap モード (デフォルト・fallback): `ANTHROPIC_API_KEY` 未設定時は正解 doc パスの文字列マッチで hit rate を算出し、LLM-as-judge API なしでも完結すること (test-spec §7.4)
- v1 目標: FTS5 + vector hybrid の top1 hit rate が FTS5 only 比 **+5pt 以上**であること (eval 実行で確認)

**依存 TODO**: TODO-026 / TODO-027

**見積感**: L

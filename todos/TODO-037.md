# TODO-037: cargo-dist によるリリースパイプライン設定

**タイトル**: cargo-dist で 5 platform バイナリ cross-compile と Homebrew tap + crates.io publish を自動化する

**Why**: OSS として REQ-NF-032 (5 ステップ以内の初回 search、`brew install lihs-ie/polydocs/polydocs`) を達成するには Homebrew tap への自動公開が必要。cargo-dist (設計判断 #12) が cross-compile + formula 生成を一括で行う。

**関連仕様書 ref**: 08-infrastructure-design §5 配布パイプライン (INF-012 cargo-dist) / SD-002 / REQ-NF-032 / REQ-NF-040 (end user: Rust 不要) / REQ-NF-42 (5 platform matrix) / IF-005/006/007

**DoD**:
- GitHub Actions tag push 時に macOS x86_64/arm64 / Linux x86_64/arm64 / Windows x86_64 の 5 platform binary が自動 build・GitHub Release に添付されること
- `brew install lihs-ie/polydocs/polydocs` でインストールできること
- `cargo install polydocs` (crates.io) が動作すること

**依存 TODO**: TODO-029 / TODO-030

**見積感**: M

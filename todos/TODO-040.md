# TODO-040: preset validate weekly CI と preset registry メンテナンス手順

**タイトル**: `polydocs preset-validate --all` を weekly CI で実行し、陳腐化検出時に GitHub Issue を自動作成する仕組みを整備する

**Why**: RISK-007 (preset registry 陳腐化) の mitigation。prisma preset の path 陳腐化が評価で発見されたように、preset の自動バリデーション CI がなければメンテナコストが増大する。REQ-004 の受入基準 (100 件 60 秒以内) を週次で継続確認する。

**関連仕様書 ref**: SD-004 / REQ-004 (100 preset を 60 秒以内) / RISK-007 / 08-infrastructure-design §nightly cron

**DoD**:
- `.github/workflows/preset-validate.yml` が週次 (毎週日曜) に `polydocs preset-validate --all` を実行すること
- 陳腐化 preset (WARN 出力) を検出した場合に GitHub Issue が自動作成されること。ただし label `preset-stale` の open issue が既存の場合は重複作成を skip し、既存 issue にコメントを追記すること (RISK-007 mitigation / MEDIUM-7)
- GITHUB_TOKEN 認証付きで rate limit を考慮した実装であること
- `ValidatePresetsUseCase` は acl.md §6.1 timeout / §6.2 exponential backoff retry policy を適用すること (MEDIUM-6)

**依存 TODO**: TODO-027

**見積感**: S

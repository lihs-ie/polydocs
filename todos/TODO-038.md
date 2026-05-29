# TODO-038: SBOM 生成と cargo-audit 設定

**タイトル**: cargo-cyclonedx で SBOM を GitHub Release に添付し、cargo-audit + Dependabot で脆弱性監視を設定する

**Why**: 依存パッケージの license / CVE 追跡を可能にし、MIT ライセンス配布を維持する (REQ §9.2 ライセンス制約)。RISK-005 (GPL 汚染) の継続監視として cargo-audit を nightly に組み込む。

**関連仕様書 ref**: security-design.md §7/§8 (cargo-audit + Dependabot / cargo-cyclonedx CycloneDX 1.5 / 設計判断 #15) / 08-infrastructure-design §INF-014/015 / system-design.md §10.4 (SBOM)

**DoD**:
- `cargo-cyclonedx` で生成した CycloneDX 1.5 SBOM が GitHub Release に添付されること
- `cargo audit` が nightly CI に組み込まれ、High 以上の advisory で CI が失敗すること
- Dependabot が `.github/dependabot.yml` で設定されていること

**依存 TODO**: TODO-037 / TODO-054 (SBOM 表記統一 spec sync — system-design.md §10.4 の cargo-cyclonedx 一本化が先行完了であること)

**見積感**: S

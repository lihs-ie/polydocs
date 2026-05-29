# TODO-054 (v1.1+): [spec sync] system-design.md §10.4 の SBOM ツール表記を cargo-cyclonedx に統一

**タイトル**: system-design.md §10.4 の `cargo sbom または cargo cyclonedx` 両記を security-design.md SEC-014 の `cargo-cyclonedx` に一本化する

**Why**: [LOW-5] system-design.md §10.4 は `cargo sbom` / `cargo cyclonedx` を併記しているが、security-design.md §8.1 SEC-014 は `cargo-cyclonedx (CycloneDX 1.5)` に決定済み。spec 間不整合を解消して実装者が迷わないようにする。

**関連仕様書 ref**: system-design.md §10.4 (SBOM 生成) / security-design.md §8.1 SEC-014 (cargo-cyclonedx CycloneDX 1.5 — SoT)

**DoD (v1.1+ で定義)**:
- system-design.md §10.4 の SBOM ツール表記が `cargo-cyclonedx` に統一されていること
- `cargo sbom` への言及が削除されていること

**依存 TODO**: なし

**見積感**: XS

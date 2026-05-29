# TODO-000e: [spec sync] api-spec §5.2 の MCP error code mapping を use-case.md §9.2 SoT に整合させる

**タイトル**: api-spec §5.2 の MCP error code 1003〜1005 の意味を use-case.md §9.2 variant 名ベースに再採番・修正する

**Why**: [HIGH-E] api-spec §5.2 (L528-532) と use-case.md §9.2 の MCP error code mapping が乱立している。api-spec §5.2 では `1003=Network / 1004=Auth / 1005=Config` だが、use-case.md §9.2 では `UntrustedOrigin → PERMISSION_DENIED` / `OfflineModeActive → OFFLINE_MODE` / `EmbeddingUnavailable → DEGRADED` となっており、意味的に異なる。use-case.md §9.2 を SoT として api-spec §5.2 を修正することで実装者の混乱を防ぐ。

**関連仕様書 ref**: api-spec §5.2 (L528-532) / use-case.md §9.2 変換テーブル (SoT) / TODO-030 DoD

**DoD**:
- api-spec §5.2 の MCP error code 表が use-case.md §9.2 SoT ベースの以下の mapping に修正されていること:
  - `1001` = RESOURCE_NOT_FOUND (LibraryNotFound / DocumentNotFound)
  - `1002` = RESOURCE_NOT_FOUND (DocumentNotFound 専用に分離 — 現行維持)
  - `1003` = PERMISSION_DENIED (UntrustedOrigin) ← 旧: Network
  - `1004` = EXTERNAL_ERROR (Clone::AuthenticationFailed / Clone::NotFound) ← 旧: Auth
  - `1005` = OFFLINE_MODE (OfflineModeActive) ← 旧: Config
- api-spec §5.2 から旧 `1003=Network / 1004=Auth / 1005=Config` の意味定義が削除されていること
- DEGRADED / INTERNAL_ERROR / ALREADY_EXISTS の variant も §5.2 に補記されていること

**依存 TODO**: なし

**見積感**: XS

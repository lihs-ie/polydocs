# TODO-000a: [spec sync] exit code 体系を use-case.md §9.2 に統一する

**タイトル**: api-spec §5.1 の exit code 表を use-case.md §9.2 (SoT) と整合させる

**Why**: [HIGH-1] use-case.md §9.2 と api-spec §5.1 で exit code 体系が割れている。use-case.md §9.2 を SoT として api-spec §5.1 を修正することで spec 間の矛盾を解消し、TODO-028 の実装者が正しい mapping を参照できるようにする。

**関連仕様書 ref**: use-case.md §9.2 (SoT) / api-spec §5.1 / TODO-028 DoD

**DoD**:
- api-spec §5.1 の exit code 表が use-case.md §9.2 の正確な mapping (`1=NotFound` / `2=Clone系(network/auth)` / `3=UntrustedOrigin` / `4=Offline` / `5=Internal/Transaction` / `64=ConfigError`) と一致すること
- api-spec §5.1 の旧表記 (`2=UserError` / `4=NetworkError` / `5=AuthError` / `64=ConfigError`) が削除されていること
- api-spec §4.2 (add) / §4.6 (sync) / §4.9 (preset-validate) / §4.10 (eval) / §4.11 (trust) / §4.12 (serve) / §4.13 (auth) の各 subcommand 終了コード記述も use-case.md §9.2 に整合すること (例: §4.6 L401「5=認証エラー」 → use-case.md §9.2 SoT では 5=Internal/Transaction のため修正要)

**依存 TODO**: なし

**見積感**: XS

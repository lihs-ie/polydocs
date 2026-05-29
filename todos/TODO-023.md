# TODO-023: YamlPresetRegistry 実装 + preset YAML schema 初期セット

**タイトル**: `polydocs-use-case` に serde_yaml_ng 0.10 + validator 0.20 を用いた preset YAML ローダーと初期 preset (nextjs / react 等) を実装する

**Why**: `polydocs add <library-name>` の礎。preset が存在しないと AddLibraryUseCase がテストできない。prisma preset の path 陳腐化 (評価で発見した bug) の再発防止として validator による必須フィールド検証が必要。

**関連仕様書 ref**: domain.md §9.2 `PresetRegistry` trait (DD-059) / SD-004 / REQ-004 / system-design.md §4.3 (serde_yaml_ng 0.10, validator 0.20)

**DoD**:
- `YamlPresetRegistry::load(presets_dir)` が `presets/<lib>.yaml` ファイルを読み込み `PresetRegistry` を返すこと
- 必須フィールド (repo / branch / docs_path) 欠落時に `PresetError::ValidationFailed` が返ること
- `is_trusted_origin(url)` が preset registry に登録済みの origin に対して `true` を返すこと
- nextjs / react / servant 等の初期 preset が 3 件以上作成されること
- `cargo test` のユニットテストが通ること

**依存 TODO**: TODO-007

**見積感**: M

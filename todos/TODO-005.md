# TODO-005: 値オブジェクト (Value Object) 全件実装 + ユニットテスト

**タイトル**: `polydocs-domain` の 14 値オブジェクト (DD-020〜DD-033) を smart constructor + バリデーションルール付きで実装する

**Why**: 値オブジェクトは Domain 層の不変条件を型で表現する最初の砦。これがなければ Entity・ドメインサービス・trait のいずれも実装できない。illegal state unrepresentable (Partial DMMF) を型レベルで保証する。

**関連仕様書 ref**: domain.md §6 値オブジェクト (DD-020〜DD-033) / ADR-001 / ADR-002 / REQ-009 (ChunkContent 不変条件) / REQ-005 (Embedding dim=384 不変)

**DoD**:
- `LibraryIdentifier` (`^[a-z][a-z0-9-]*$`)、`LibraryName` (1-100 文字)、`DocsPath` (path traversal 禁止)、`BaseUrl` (`https://` 始まり)、`CommitSha` (7-64 hex)、`ChunkContent` (非空、最大 65536 バイト)、`Title` (最大 512 文字、空許容)、`Url`、`FunctionSignature`、`Embedding` (dim=384 不変)、`StalenessBand` enum、`PresetIdentifier`、`DocumentIdentifier`、`StalenessThresholds` の全 14 VO が実装されること
- 各 VO の `ValidationError` (InvalidFormat / OutOfRange / EmptyValue) が返ること
- `cargo test` ユニットテストが全 VO の正常系・異常系をカバーし、80%+ coverage を達成すること
- proptest TST-090: `LibraryIdentifier::new` に有効な kebab-case 入力を与えると常に `Ok` を返すことを proptest で検証すること (test-spec §8.1 TST-090)

**依存 TODO**: TODO-001

**見積感**: M

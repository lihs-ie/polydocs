# TODO-048 (v1.1+): offline-only モード (`POLYDOCS_OFFLINE=1` / `--offline`)

**タイトル**: `POLYDOCS_OFFLINE=1` または `--offline` で external アクセスを完全遮断するモードを実装する

**Why**: REQ-010 (Should)。企業セキュリティポリシーでのネットワーク遮断環境に対応するため。v1 では sync / preset validate 等のオンライン操作で明示エラーになるが、完全遮断モードの実装は v1.1 以降に延期。

**関連仕様書 ref**: REQ-010 / SD-010 / UC-009 / REQ-NF-021 (ローカルデータ境界)

**DoD (v1.1+ で定義)**:
- Docker ネットワーク無効環境で `polydocs search` が正常に結果を返すこと
- offline モードで sync / preset validate 等のオンライン操作が明示エラーになること

**依存 TODO**: TODO-026

**見積感**: M

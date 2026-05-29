# TODO-050 (v1.1+): GitHub 以外のドキュメントホスト対応 (GitLab / S3 等)

**タイトル**: GitLab / Bitbucket / S3 等の GitHub 以外のドキュメントソースに対応する

**Why**: REQ §2.2 対象外 (v2 以降)。`Cloner` trait の DIP 設計により backend 差し替えが容易な設計になっているため、v1.1 で実装可能。

**関連仕様書 ref**: REQ §2.2 対象外 (v2 以降) / ADR-001 (Cloner trait 隠蔽)

**DoD (v1.1+ で定義)**:
- (設計書未記載、implementation 時要決定)

**依存 TODO**: TODO-015

**見積感**: L

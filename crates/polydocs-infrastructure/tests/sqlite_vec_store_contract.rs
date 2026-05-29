use std::sync::Arc;

use polydocs_domain::{
    DocumentIdentifier, Embedding, LibraryIdentifier, VectorStore, VectorStoreError,
};
use polydocs_infrastructure::dal::{SqliteVecStore, connection::open_connection};
use rusqlite::{Connection, params};
use tokio::sync::Mutex;

fn embedding(first: f32) -> Embedding {
    let mut values = vec![0.0; Embedding::DIM];
    values[0] = first;
    Embedding::new(values).expect("embedding")
}

fn store() -> (tempfile::TempDir, Arc<Mutex<Connection>>, SqliteVecStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");
    let connection = Arc::new(Mutex::new(conn));
    let store = SqliteVecStore::new(connection.clone());
    (dir, connection, store)
}

fn insert_library(conn: &Connection, identifier: &str) {
    conn.execute(
        "INSERT OR IGNORE INTO libraries (name, display_name, repo, base_url)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            identifier,
            identifier,
            "https://github.com/vercel/next.js",
            "https://nextjs.org/docs"
        ],
    )
    .expect("library");
}

fn insert_document(conn: &Connection, identifier: i64, library: &str, path: &str) {
    insert_library(conn, library);
    conn.execute(
        "INSERT INTO documents (id, library, path, chunk_index, title, content, last_updated)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            identifier,
            library,
            path,
            0_i64,
            "Routing",
            "Routing content",
            "2026-05-28T00:00:00Z"
        ],
    )
    .expect("document");
}

async fn seed_documents(connection: &Arc<Mutex<Connection>>, rows: &[(i64, &str, &str)]) {
    let conn = connection.lock().await;
    for (identifier, library, path) in rows {
        insert_document(&conn, *identifier, library, path);
    }
}

#[tokio::test]
async fn vector_upsert_search_update_and_delete_round_trip() {
    let (_dir, connection, store) = store();
    seed_documents(
        &connection,
        &[
            (1, "nextjs", "docs/routing.md"),
            (2, "nextjs", "docs/cache.md"),
            (3, "nextjs", "docs/runtime.md"),
        ],
    )
    .await;

    store
        .upsert(DocumentIdentifier::new(1).unwrap(), &embedding(0.0))
        .await
        .unwrap();
    store
        .upsert(DocumentIdentifier::new(2).unwrap(), &embedding(2.0))
        .await
        .unwrap();
    store
        .upsert(DocumentIdentifier::new(3).unwrap(), &embedding(4.0))
        .await
        .unwrap();

    let initial = store.search(&embedding(0.1), None, 2).await.unwrap();
    assert_eq!(
        initial
            .iter()
            .map(|(identifier, _)| *identifier)
            .collect::<Vec<_>>(),
        vec![
            DocumentIdentifier::new(1).unwrap(),
            DocumentIdentifier::new(2).unwrap()
        ]
    );
    assert!(initial[0].1 <= initial[1].1);

    store
        .upsert(DocumentIdentifier::new(2).unwrap(), &embedding(0.05))
        .await
        .unwrap();
    let updated = store.search(&embedding(0.0), None, 3).await.unwrap();
    assert_eq!(updated[0].0, DocumentIdentifier::new(1).unwrap());
    assert_eq!(updated[1].0, DocumentIdentifier::new(2).unwrap());

    store
        .delete(DocumentIdentifier::new(1).unwrap())
        .await
        .unwrap();
    let after_delete = store.search(&embedding(0.0), None, 3).await.unwrap();
    assert_eq!(after_delete[0].0, DocumentIdentifier::new(2).unwrap());
    assert!(
        after_delete
            .iter()
            .all(|(identifier, _)| *identifier != DocumentIdentifier::new(1).unwrap())
    );
}

#[tokio::test]
async fn vector_search_filters_and_deletes_by_library() {
    let (_dir, connection, store) = store();
    seed_documents(
        &connection,
        &[
            (1, "nextjs", "docs/routing.md"),
            (2, "nextjs", "docs/cache.md"),
            (3, "react", "docs/router.md"),
        ],
    )
    .await;

    store
        .upsert(DocumentIdentifier::new(1).unwrap(), &embedding(0.2))
        .await
        .unwrap();
    store
        .upsert(DocumentIdentifier::new(2).unwrap(), &embedding(0.4))
        .await
        .unwrap();
    store
        .upsert(DocumentIdentifier::new(3).unwrap(), &embedding(0.0))
        .await
        .unwrap();

    let nextjs = LibraryIdentifier::new("nextjs").unwrap();
    let filtered = store
        .search(&embedding(0.0), Some(&nextjs), 10)
        .await
        .unwrap();
    assert_eq!(
        filtered
            .iter()
            .map(|(identifier, _)| *identifier)
            .collect::<Vec<_>>(),
        vec![
            DocumentIdentifier::new(1).unwrap(),
            DocumentIdentifier::new(2).unwrap()
        ]
    );

    store.delete_by_library(&nextjs).await.unwrap();
    let after_delete = store.search(&embedding(0.0), None, 10).await.unwrap();
    assert_eq!(
        after_delete,
        vec![(DocumentIdentifier::new(3).unwrap(), 0.0)]
    );
}

#[tokio::test]
async fn vector_store_error_paths_are_classified() {
    let (_dir, connection, store) = store();
    seed_documents(&connection, &[(1, "nextjs", "docs/routing.md")]).await;

    assert!(
        store
            .search(&embedding(0.0), None, 0)
            .await
            .unwrap()
            .is_empty()
    );

    {
        let conn = connection.lock().await;
        conn.execute("DROP TABLE documents_vec", []).unwrap();
        conn.execute(
            "CREATE VIRTUAL TABLE documents_vec
             USING vec0(doc_id INTEGER PRIMARY KEY, embedding FLOAT[3])",
            [],
        )
        .unwrap();
    }
    let mismatch = store
        .upsert(DocumentIdentifier::new(1).unwrap(), &embedding(0.0))
        .await
        .unwrap_err();
    assert!(matches!(
        mismatch,
        VectorStoreError::DimensionMismatch {
            expected: 3,
            actual: 384
        }
    ));

    let missing = store
        .upsert(DocumentIdentifier::new(999).unwrap(), &embedding(0.0))
        .await
        .unwrap_err();
    assert!(matches!(missing, VectorStoreError::Backend(_)));

    let unavailable = SqliteVecStore::unavailable(connection);
    assert!(matches!(
        unavailable
            .upsert(DocumentIdentifier::new(1).unwrap(), &embedding(0.0))
            .await
            .unwrap_err(),
        VectorStoreError::Unavailable
    ));
    assert!(matches!(
        unavailable
            .search(&embedding(0.0), None, 10)
            .await
            .unwrap_err(),
        VectorStoreError::Unavailable
    ));
    assert!(matches!(
        unavailable
            .delete(DocumentIdentifier::new(1).unwrap())
            .await
            .unwrap_err(),
        VectorStoreError::Unavailable
    ));
    assert!(matches!(
        unavailable
            .delete_by_library(&LibraryIdentifier::new("nextjs").unwrap())
            .await
            .unwrap_err(),
        VectorStoreError::Unavailable
    ));
}

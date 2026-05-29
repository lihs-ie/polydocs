use std::sync::Arc;

use chrono::{TimeZone, Utc};
use polydocs_domain::{
    BaseUrl, ChunkContent, DocStore, DocsPath, Document, DocumentIdentifier, Embedding,
    FunctionSignature, Library, LibraryIdentifier, LibraryName, Title, UnitOfWork, UnitOfWorkError,
    UnitOfWorkRepositories, Url, Writer,
};
use polydocs_infrastructure::dal::{
    SqliteDocStore, SqliteUnitOfWork, SqliteWriter, connection::open_connection,
};
use rusqlite::Connection;
use tokio::sync::{Mutex, oneshot};

fn embedding(first: f32) -> Embedding {
    let mut values = vec![0.0; Embedding::DIM];
    values[0] = first;
    Embedding::new(values).unwrap()
}

fn connection() -> (tempfile::TempDir, Arc<Mutex<Connection>>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = open_connection(&dir.path().join("polydocs.db")).expect("connection");
    (dir, Arc::new(Mutex::new(conn)))
}

fn library(identifier: &str) -> Library {
    Library::new(
        LibraryIdentifier::new(identifier).unwrap(),
        LibraryName::new(identifier).unwrap(),
        BaseUrl::new("https://github.com/vercel/next.js").unwrap(),
        "main".to_string(),
        DocsPath::new("docs").unwrap(),
        BaseUrl::new("https://nextjs.org/docs").unwrap(),
    )
}

fn document(path: &str, chunk_index: u32, content: &str, vector: Option<Embedding>) -> Document {
    document_for_library("nextjs", path, chunk_index, content, vector)
}

fn document_for_library(
    library: &str,
    path: &str,
    chunk_index: u32,
    content: &str,
    vector: Option<Embedding>,
) -> Document {
    Document::new(
        DocumentIdentifier::new(1).unwrap(),
        LibraryIdentifier::new(library).unwrap(),
        DocsPath::new(path).unwrap(),
        chunk_index,
        Title::new("Routing").unwrap(),
        ChunkContent::new(content).unwrap(),
        Url::new("https://nextjs.org/docs/routing").unwrap(),
        10,
        20,
        Utc.with_ymd_and_hms(2026, 5, 28, 0, 0, 0).unwrap(),
        vec![FunctionSignature::new("fn route()").unwrap()],
        vector,
    )
}

async fn upsert_library(connection: &Arc<Mutex<Connection>>, library: &Library) {
    SqliteDocStore::new(connection.clone())
        .upsert_library(library)
        .await
        .expect("library");
}

async fn count_rows(connection: &Arc<Mutex<Connection>>, table: &str) -> i64 {
    let conn = connection.lock().await;
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .expect("count")
}

#[tokio::test]
async fn writer_writes_documents_fts_and_vectors_in_one_transaction() {
    let (_dir, connection) = connection();
    upsert_library(&connection, &library("nextjs")).await;
    let writer = SqliteWriter::new(connection.clone());

    let count = writer
        .write_documents(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &[
                document(
                    "docs/routing.md",
                    0,
                    "routing routing app",
                    Some(embedding(0.0)),
                ),
                document("docs/cache.md", 0, "cache routing", None),
            ],
        )
        .await
        .unwrap();
    assert_eq!(count, 2);

    let conn = connection.lock().await;
    let fts_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'routing'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fts_hits, 2);
    let vector_count: i64 = conn
        .query_row("SELECT count(*) FROM documents_vec", [], |row| row.get(0))
        .unwrap();
    assert_eq!(vector_count, 1);
    let signatures: String = conn
        .query_row(
            "SELECT function_signatures FROM documents WHERE path = ?1",
            ["docs/routing.md"],
            |row| row.get(0),
        )
        .unwrap();
    assert!(signatures.contains("fn route()"));
}

#[tokio::test]
async fn writer_updates_existing_document_and_clears_stale_vector_when_embedding_is_none() {
    let (_dir, connection) = connection();
    upsert_library(&connection, &library("nextjs")).await;
    let writer = SqliteWriter::new(connection.clone());

    writer
        .write_documents(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &[document(
                "docs/routing.md",
                0,
                "old routing term",
                Some(embedding(5.0)),
            )],
        )
        .await
        .unwrap();
    writer
        .write_documents(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &[document("docs/routing.md", 0, "new runtime term", None)],
        )
        .await
        .unwrap();

    let conn = connection.lock().await;
    let document_count: i64 = conn
        .query_row("SELECT count(*) FROM documents", [], |row| row.get(0))
        .unwrap();
    assert_eq!(document_count, 1);
    let old_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'old'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(old_hits, 0);
    let new_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'runtime'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(new_hits, 1);
    let vector_count: i64 = conn
        .query_row("SELECT count(*) FROM documents_vec", [], |row| row.get(0))
        .unwrap();
    assert_eq!(vector_count, 0);
}

#[tokio::test]
async fn writer_rolls_back_documents_when_vector_write_fails() {
    let (_dir, connection) = connection();
    upsert_library(&connection, &library("nextjs")).await;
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
    let writer = SqliteWriter::new(connection.clone());

    let result = writer
        .write_documents(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &[document(
                "docs/routing.md",
                0,
                "routing",
                Some(embedding(0.0)),
            )],
        )
        .await;
    assert!(result.is_err());
    assert_eq!(count_rows(&connection, "documents").await, 0);
    let conn = connection.lock().await;
    let fts_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'routing'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fts_hits, 0);
}

#[tokio::test]
async fn writer_deletes_documents_by_path_and_vector_rows() {
    let (_dir, connection) = connection();
    upsert_library(&connection, &library("nextjs")).await;
    let writer = SqliteWriter::new(connection.clone());
    writer
        .write_documents(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &[
                document("docs/routing.md", 0, "routing", Some(embedding(0.0))),
                document("docs/routing.md", 1, "routing second", Some(embedding(1.0))),
                document("docs/cache.md", 0, "cache", Some(embedding(2.0))),
            ],
        )
        .await
        .unwrap();
    upsert_library(&connection, &library("react")).await;
    writer
        .write_documents(
            &LibraryIdentifier::new("react").unwrap(),
            &[document_for_library(
                "react",
                "docs/routing.md",
                0,
                "react routing",
                Some(embedding(3.0)),
            )],
        )
        .await
        .unwrap();

    let deleted = writer
        .delete_documents_by_path(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/routing.md").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted, 2);

    let conn = connection.lock().await;
    let remaining_documents: i64 = conn
        .query_row("SELECT count(*) FROM documents", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining_documents, 2);
    let remaining_vectors: i64 = conn
        .query_row("SELECT count(*) FROM documents_vec", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining_vectors, 2);
    let fts_hits: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents_fts WHERE documents_fts MATCH 'second'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(fts_hits, 0);
    let react_documents: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents WHERE library = ?1",
            ["react"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(react_documents, 1);

    drop(conn);
    let missing_deleted = writer
        .delete_documents_by_path(
            &LibraryIdentifier::new("nextjs").unwrap(),
            &DocsPath::new("docs/missing.md").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_deleted, 0);
}

#[tokio::test]
async fn unit_of_work_commits_and_rolls_back_repository_operations() {
    let (_dir, connection) = connection();
    let unit = SqliteUnitOfWork::new(connection.clone());

    let committed = unit
        .execute(Box::new(|repos| {
            Box::pin(async move {
                repos
                    .doc_store()
                    .upsert_library(&library("nextjs"))
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                repos
                    .writer()
                    .write_documents(
                        &LibraryIdentifier::new("nextjs").unwrap(),
                        &[document(
                            "docs/routing.md",
                            0,
                            "routing",
                            Some(embedding(0.0)),
                        )],
                    )
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))
            })
        }))
        .await
        .unwrap();
    assert_eq!(committed, 1);
    assert_eq!(count_rows(&connection, "documents").await, 1);

    let rolled_back = unit
        .execute(Box::new(|repos| {
            Box::pin(async move {
                repos
                    .doc_store()
                    .upsert_library(&library("react"))
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                repos
                    .writer()
                    .write_documents(
                        &LibraryIdentifier::new("react").unwrap(),
                        &[document_for_library(
                            "react",
                            "docs/router.md",
                            0,
                            "react routing",
                            Some(embedding(2.0)),
                        )],
                    )
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                Err::<(), _>(UnitOfWorkError::Operation("boom".to_string()))
            })
        }))
        .await;
    assert!(matches!(rolled_back, Err(UnitOfWorkError::Operation(_))));
    let conn = connection.lock().await;
    let react_count: i64 = conn
        .query_row(
            "SELECT count(*) FROM libraries WHERE name = ?1",
            ["react"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(react_count, 0);
    let react_documents: i64 = conn
        .query_row(
            "SELECT count(*) FROM documents WHERE library = ?1",
            ["react"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(react_documents, 0);
    let vector_count: i64 = conn
        .query_row("SELECT count(*) FROM documents_vec", [], |row| row.get(0))
        .unwrap();
    assert_eq!(vector_count, 1);
}

#[tokio::test]
async fn unit_of_work_does_not_deadlock_repository_calls() {
    let (_dir, connection) = connection();
    let unit = SqliteUnitOfWork::new(connection);

    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        unit.execute(Box::new(|repos| {
            Box::pin(async move {
                repos
                    .doc_store()
                    .list_libraries()
                    .await
                    .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                Ok::<_, UnitOfWorkError>(())
            })
        })),
    )
    .await
    .expect("unit of work should not deadlock")
    .unwrap();
}

#[tokio::test]
async fn unit_of_work_blocks_external_connection_use_until_transaction_finishes() {
    let (_dir, connection) = connection();
    let unit = Arc::new(SqliteUnitOfWork::new(connection.clone()));
    let outside_store = SqliteDocStore::new(connection);
    let (started_tx, started_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();

    let handle = {
        let unit = unit.clone();
        tokio::spawn(async move {
            unit.execute(Box::new(|repos| {
                Box::pin(async move {
                    repos
                        .doc_store()
                        .upsert_library(&library("nextjs"))
                        .await
                        .map_err(|err| UnitOfWorkError::Operation(err.to_string()))?;
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                    Err::<(), _>(UnitOfWorkError::Operation("rollback".to_string()))
                })
            }))
            .await
        })
    };

    started_rx.await.expect("transaction started");
    let outside_write = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        outside_store.upsert_library(&library("react")),
    )
    .await;
    assert!(
        outside_write.is_err(),
        "external write entered an active UoW"
    );

    release_tx.send(()).expect("release transaction");
    assert!(matches!(
        handle.await.expect("uow task"),
        Err(UnitOfWorkError::Operation(_))
    ));

    outside_store
        .upsert_library(&library("react"))
        .await
        .expect("outside write after rollback");
}

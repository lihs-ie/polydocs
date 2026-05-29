use std::sync::Arc;

use async_trait::async_trait;
use polydocs_domain::{DocsPath, Document, Embedding, LibraryIdentifier, Writer, WriterError};
use rusqlite::{Connection, params};
use tokio::sync::{Mutex, MutexGuard};

use super::transaction_gate::transaction_gate;

#[derive(Clone)]
pub struct SqliteWriter {
    connection: Arc<Mutex<Connection>>,
    transaction_gate: Arc<Mutex<()>>,
    bypass_transaction_gate: bool,
}

impl SqliteWriter {
    pub fn new(connection: Arc<Mutex<Connection>>) -> Self {
        let transaction_gate = transaction_gate(&connection);
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: false,
        }
    }

    pub(super) fn for_unit_of_work(
        connection: Arc<Mutex<Connection>>,
        transaction_gate: Arc<Mutex<()>>,
    ) -> Self {
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: true,
        }
    }

    async fn transaction_guard(&self) -> Option<MutexGuard<'_, ()>> {
        if self.bypass_transaction_gate {
            None
        } else {
            Some(self.transaction_gate.lock().await)
        }
    }
}

#[async_trait]
impl Writer for SqliteWriter {
    async fn write_documents(
        &self,
        library: &LibraryIdentifier,
        documents: &[Document],
    ) -> Result<u64, WriterError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        with_optional_transaction(&conn, |conn| write_documents(conn, library, documents))
    }

    async fn delete_documents_by_path(
        &self,
        library: &LibraryIdentifier,
        path: &DocsPath,
    ) -> Result<u64, WriterError> {
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        with_optional_transaction(&conn, |conn| delete_documents_by_path(conn, library, path))
    }
}

fn with_optional_transaction<T>(
    conn: &Connection,
    operation: impl FnOnce(&Connection) -> Result<T, WriterError>,
) -> Result<T, WriterError> {
    let owns_transaction = conn.is_autocommit();
    if owns_transaction {
        conn.execute_batch("BEGIN DEFERRED;")
            .map_err(|err| WriterError::Transaction(err.to_string()))?;
    }

    match operation(conn) {
        Ok(value) => {
            if owns_transaction {
                if let Err(commit) = conn.execute_batch("COMMIT;") {
                    rollback_after_failed_commit(conn, commit.to_string())?;
                }
            }
            Ok(value)
        }
        Err(err) => {
            if owns_transaction {
                let _ = conn.execute_batch("ROLLBACK;");
            }
            Err(err)
        }
    }
}

fn rollback_after_failed_commit(
    conn: &Connection,
    commit_error: String,
) -> Result<(), WriterError> {
    match conn.execute_batch("ROLLBACK;") {
        Ok(()) => Err(WriterError::Transaction(commit_error)),
        Err(rollback) => Err(WriterError::Transaction(format!(
            "{commit_error}; rollback after failed commit also failed: {rollback}"
        ))),
    }
}

fn write_documents(
    conn: &Connection,
    library: &LibraryIdentifier,
    documents: &[Document],
) -> Result<u64, WriterError> {
    for document in documents {
        let signatures =
            serde_json::to_string(&document.function_signatures).map_err(map_write_error)?;
        let signatures = if document.function_signatures.is_empty() {
            None
        } else {
            Some(signatures)
        };
        let identifier = conn
            .query_row(
                "INSERT INTO documents (
                    library, path, chunk_index, title, content, url, line_start, line_end,
                    last_updated, function_signatures
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(library, path, chunk_index) DO UPDATE SET
                    title = excluded.title,
                    content = excluded.content,
                    url = excluded.url,
                    line_start = excluded.line_start,
                    line_end = excluded.line_end,
                    last_updated = excluded.last_updated,
                    function_signatures = excluded.function_signatures
                 RETURNING id",
                params![
                    library.as_str(),
                    document.path.as_str(),
                    i64::from(document.chunk_index),
                    document.title.as_str(),
                    document.content.as_str(),
                    document.url.as_str(),
                    i64::from(document.line_start),
                    i64::from(document.line_end),
                    document.last_updated.to_rfc3339(),
                    signatures,
                ],
                |row| row.get::<_, i64>(0),
            )
            .map_err(map_write_error)?;

        match &document.embedding {
            Some(embedding) => upsert_vector(conn, identifier, embedding)?,
            None => {
                conn.execute("DELETE FROM documents_vec WHERE doc_id = ?1", [identifier])
                    .map_err(map_write_error)?;
            }
        }
    }
    Ok(documents.len() as u64)
}

fn delete_documents_by_path(
    conn: &Connection,
    library: &LibraryIdentifier,
    path: &DocsPath,
) -> Result<u64, WriterError> {
    let mut statement = conn
        .prepare("SELECT id FROM documents WHERE library = ?1 AND path = ?2")
        .map_err(map_write_error)?;
    let identifiers = statement
        .query_map(params![library.as_str(), path.as_str()], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(map_write_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_write_error)?;
    for identifier in &identifiers {
        conn.execute("DELETE FROM documents_vec WHERE doc_id = ?1", [identifier])
            .map_err(map_write_error)?;
    }
    let deleted = conn
        .execute(
            "DELETE FROM documents WHERE library = ?1 AND path = ?2",
            params![library.as_str(), path.as_str()],
        )
        .map_err(map_write_error)?;
    Ok(deleted as u64)
}

fn upsert_vector(
    conn: &Connection,
    identifier: i64,
    embedding: &Embedding,
) -> Result<(), WriterError> {
    let bytes = bytemuck::cast_slice(embedding.as_slice());
    let rows = conn
        .execute(
            "UPDATE documents_vec SET embedding = ?2 WHERE doc_id = ?1",
            params![identifier, bytes],
        )
        .map_err(map_write_error)?;
    if rows == 0 {
        conn.execute(
            "INSERT INTO documents_vec (doc_id, embedding) VALUES (?1, ?2)",
            params![identifier, bytes],
        )
        .map_err(map_write_error)?;
    }
    Ok(())
}

fn map_write_error(error: impl std::fmt::Display) -> WriterError {
    WriterError::Write(error.to_string())
}

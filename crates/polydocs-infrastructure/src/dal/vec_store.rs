use std::sync::Arc;

use async_trait::async_trait;
use polydocs_domain::{
    DocumentIdentifier, Embedding, LibraryIdentifier, VectorStore, VectorStoreError,
};
use rusqlite::{Connection, params};
use tokio::sync::{Mutex, MutexGuard};

use super::transaction_gate::transaction_gate;

#[derive(Clone)]
pub struct SqliteVecStore {
    connection: Arc<Mutex<Connection>>,
    transaction_gate: Arc<Mutex<()>>,
    bypass_transaction_gate: bool,
    available: bool,
}

impl SqliteVecStore {
    pub fn new(connection: Arc<Mutex<Connection>>) -> Self {
        let transaction_gate = transaction_gate(&connection);
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: false,
            available: true,
        }
    }

    pub fn unavailable(connection: Arc<Mutex<Connection>>) -> Self {
        let transaction_gate = transaction_gate(&connection);
        Self {
            connection,
            transaction_gate,
            bypass_transaction_gate: false,
            available: false,
        }
    }

    fn ensure_available(&self) -> Result<(), VectorStoreError> {
        if self.available {
            Ok(())
        } else {
            Err(VectorStoreError::Unavailable)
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
impl VectorStore for SqliteVecStore {
    async fn upsert(
        &self,
        document: DocumentIdentifier,
        embedding: &Embedding,
    ) -> Result<(), VectorStoreError> {
        self.ensure_available()?;
        ensure_embedding_dim(embedding, Embedding::DIM)?;

        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        ensure_document_exists(&conn, document)?;
        let rows = conn
            .execute(
                "UPDATE documents_vec SET embedding = ?2 WHERE doc_id = ?1",
                params![document.as_i64(), embedding_bytes(embedding)],
            )
            .map_err(map_sqlite_error)?;
        if rows == 0 {
            conn.execute(
                "INSERT INTO documents_vec (doc_id, embedding) VALUES (?1, ?2)",
                params![document.as_i64(), embedding_bytes(embedding)],
            )
            .map_err(map_sqlite_error)?;
        }
        Ok(())
    }

    async fn search<'a>(
        &self,
        query: &Embedding,
        library: Option<&'a LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<(DocumentIdentifier, f64)>, VectorStoreError> {
        self.ensure_available()?;
        ensure_embedding_dim(query, Embedding::DIM)?;
        if limit == 0 {
            return Ok(vec![]);
        }

        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        let mut results = Vec::new();
        match library {
            Some(library) => {
                let mut statement = conn
                    .prepare(
                        "SELECT doc_id, distance
                         FROM documents_vec
                         WHERE embedding MATCH ?1
                           AND k = ?2
                           AND doc_id IN (
                               SELECT id FROM documents WHERE library = ?3
                           )
                         ORDER BY distance",
                    )
                    .map_err(map_sqlite_error)?;
                let rows = statement
                    .query_map(
                        params![embedding_bytes(query), limit as i64, library.as_str()],
                        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)),
                    )
                    .map_err(map_sqlite_error)?;
                for row in rows {
                    let (identifier, score) = row.map_err(map_sqlite_error)?;
                    results.push((
                        DocumentIdentifier::new(identifier).map_err(map_identifier_error)?,
                        score,
                    ));
                }
            }
            None => {
                let mut statement = conn
                    .prepare(
                        "SELECT doc_id, distance
                         FROM documents_vec
                         WHERE embedding MATCH ?1 AND k = ?2
                         ORDER BY distance",
                    )
                    .map_err(map_sqlite_error)?;
                let rows = statement
                    .query_map(params![embedding_bytes(query), limit as i64], |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                    })
                    .map_err(map_sqlite_error)?;
                for row in rows {
                    let (identifier, score) = row.map_err(map_sqlite_error)?;
                    results.push((
                        DocumentIdentifier::new(identifier).map_err(map_identifier_error)?,
                        score,
                    ));
                }
            }
        }
        Ok(results)
    }

    async fn delete(&self, document: DocumentIdentifier) -> Result<(), VectorStoreError> {
        self.ensure_available()?;
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM documents_vec WHERE doc_id = ?1",
            [document.as_i64()],
        )
        .map_err(map_sqlite_error)?;
        Ok(())
    }

    async fn delete_by_library(&self, library: &LibraryIdentifier) -> Result<(), VectorStoreError> {
        self.ensure_available()?;
        let _transaction_guard = self.transaction_guard().await;
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM documents_vec
             WHERE doc_id IN (SELECT id FROM documents WHERE library = ?1)",
            [library.as_str()],
        )
        .map_err(map_sqlite_error)?;
        Ok(())
    }
}

fn ensure_document_exists(
    conn: &Connection,
    document: DocumentIdentifier,
) -> Result<(), VectorStoreError> {
    let exists = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id = ?1)",
            [document.as_i64()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(map_sqlite_error)?;
    if exists {
        Ok(())
    } else {
        Err(VectorStoreError::Backend(format!(
            "document {} does not exist",
            document.as_i64()
        )))
    }
}

fn ensure_embedding_dim(embedding: &Embedding, expected: usize) -> Result<(), VectorStoreError> {
    let actual = embedding.as_slice().len();
    if actual == expected {
        Ok(())
    } else {
        Err(VectorStoreError::DimensionMismatch { expected, actual })
    }
}

fn embedding_bytes(embedding: &Embedding) -> &[u8] {
    bytemuck::cast_slice(embedding.as_slice())
}

fn map_identifier_error(error: polydocs_domain::ValidationError) -> VectorStoreError {
    VectorStoreError::Backend(format!(
        "invalid document identifier in vector store: {error}"
    ))
}

fn map_sqlite_error(error: rusqlite::Error) -> VectorStoreError {
    let message = error.to_string();
    if is_unavailable(&message) {
        return VectorStoreError::Unavailable;
    }
    if let Some((expected, actual)) = parse_dimension_mismatch(&message) {
        return VectorStoreError::DimensionMismatch { expected, actual };
    }
    VectorStoreError::Backend(message)
}

fn is_unavailable(message: &str) -> bool {
    message.contains("no such module: vec0") || message.contains("vec0 unavailable")
}

fn parse_dimension_mismatch(message: &str) -> Option<(usize, usize)> {
    let marker = "Expected ";
    let expected_start = message.find(marker)? + marker.len();
    let expected_rest = &message[expected_start..];
    let expected_end = expected_rest.find(" dimensions")?;
    let expected = expected_rest[..expected_end].parse().ok()?;

    let marker = "received ";
    let actual_start = message.find(marker)? + marker.len();
    let actual_rest = &message[actual_start..];
    let actual_end = actual_rest.find('.')?;
    let actual = actual_rest[..actual_end].parse().ok()?;
    Some((expected, actual))
}

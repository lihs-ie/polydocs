use std::sync::Arc;

use polydocs_domain::{
    BoxFuture, DocStore, UnitOfWork, UnitOfWorkError, UnitOfWorkRepositories, Writer,
};
use rusqlite::Connection;
use tokio::sync::Mutex;

use super::{SqliteDocStore, SqliteWriter, transaction_gate::transaction_gate};

pub struct SqliteRepositories<'a> {
    doc_store: &'a SqliteDocStore,
    writer: &'a SqliteWriter,
}

impl UnitOfWorkRepositories for SqliteRepositories<'_> {
    fn doc_store(&self) -> &dyn DocStore {
        self.doc_store
    }

    fn writer(&self) -> &dyn Writer {
        self.writer
    }
}

pub struct SqliteUnitOfWork {
    connection: Arc<Mutex<Connection>>,
    transaction_lock: Arc<Mutex<()>>,
    doc_store: SqliteDocStore,
    writer: SqliteWriter,
}

impl SqliteUnitOfWork {
    pub fn new(connection: Arc<Mutex<Connection>>) -> Self {
        let transaction_lock = transaction_gate(&connection);
        Self {
            doc_store: SqliteDocStore::for_unit_of_work(
                connection.clone(),
                transaction_lock.clone(),
            ),
            writer: SqliteWriter::for_unit_of_work(connection.clone(), transaction_lock.clone()),
            connection,
            transaction_lock,
        }
    }
}

impl UnitOfWork for SqliteUnitOfWork {
    type Repositories<'a>
        = SqliteRepositories<'a>
    where
        Self: 'a;

    fn execute<'s, T>(
        &'s self,
        operation: Box<
            dyn for<'a> FnOnce(
                    &'a Self::Repositories<'a>,
                ) -> BoxFuture<'a, Result<T, UnitOfWorkError>>
                + Send
                + 's,
        >,
    ) -> BoxFuture<'s, Result<T, UnitOfWorkError>>
    where
        T: Send + 's,
    {
        Box::pin(async move {
            let _transaction_guard = self.transaction_lock.lock().await;
            {
                let conn = self.connection.lock().await;
                conn.execute_batch("BEGIN DEFERRED;")
                    .map_err(|err| UnitOfWorkError::Begin(err.to_string()))?;
            }

            let repositories = SqliteRepositories {
                doc_store: &self.doc_store,
                writer: &self.writer,
            };

            match operation(&repositories).await {
                Ok(value) => {
                    let conn = self.connection.lock().await;
                    if let Err(commit) = conn.execute_batch("COMMIT;") {
                        rollback_after_failed_commit(&conn, commit.to_string())?;
                    }
                    Ok(value)
                }
                Err(err) => {
                    let rollback_result = {
                        let conn = self.connection.lock().await;
                        conn.execute_batch("ROLLBACK;")
                    };
                    if let Err(rollback) = rollback_result {
                        return Err(UnitOfWorkError::Rollback(rollback.to_string()));
                    }
                    Err(err)
                }
            }
        })
    }
}

fn rollback_after_failed_commit(
    conn: &Connection,
    commit_error: String,
) -> Result<(), UnitOfWorkError> {
    match conn.execute_batch("ROLLBACK;") {
        Ok(()) => Err(UnitOfWorkError::Commit(commit_error)),
        Err(rollback) => Err(UnitOfWorkError::Rollback(format!(
            "{commit_error}; rollback after failed commit also failed: {rollback}"
        ))),
    }
}

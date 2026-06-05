use std::future::Future;
use std::pin::Pin;

use super::{DocStore, Writer};
#[cfg(feature = "mock")]
use super::{MockDocStore, MockWriter};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait UnitOfWorkRepositories: Send {
    fn doc_store(&self) -> &dyn DocStore;

    fn writer(&self) -> &dyn Writer;
}

#[allow(clippy::type_complexity)]
pub trait UnitOfWork: Send + Sync {
    type Repositories<'a>: UnitOfWorkRepositories + Send + Sync + 'a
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
        T: Send + 's;
}

#[cfg(feature = "mock")]
#[derive(Debug)]
pub struct MockUnitOfWork<R = MockUnitOfWorkRepositories> {
    repositories: R,
}

#[cfg(feature = "mock")]
impl MockUnitOfWork {
    pub fn new() -> Self {
        Self::with_repositories(MockUnitOfWorkRepositories::default())
    }
}

#[cfg(feature = "mock")]
impl Default for MockUnitOfWork {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "mock")]
impl<R> MockUnitOfWork<R>
where
    R: UnitOfWorkRepositories + Send + Sync + 'static,
{
    pub fn with_repositories(repositories: R) -> Self {
        Self { repositories }
    }
}

#[cfg(feature = "mock")]
impl<R> UnitOfWork for MockUnitOfWork<R>
where
    R: UnitOfWorkRepositories + Send + Sync + 'static,
{
    type Repositories<'a>
        = R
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
        Box::pin(async move { operation(&self.repositories).await })
    }
}

#[cfg(feature = "mock")]
#[derive(Debug)]
pub struct MockUnitOfWorkRepositories {
    doc_store: MockDocStore,
    writer: MockWriter,
}

#[cfg(feature = "mock")]
impl MockUnitOfWorkRepositories {
    pub fn new(doc_store: MockDocStore, writer: MockWriter) -> Self {
        Self { doc_store, writer }
    }
}

#[cfg(feature = "mock")]
impl Default for MockUnitOfWorkRepositories {
    fn default() -> Self {
        Self::new(MockDocStore::new(), MockWriter::new())
    }
}

#[cfg(feature = "mock")]
impl UnitOfWorkRepositories for MockUnitOfWorkRepositories {
    fn doc_store(&self) -> &dyn DocStore {
        &self.doc_store
    }

    fn writer(&self) -> &dyn Writer {
        &self.writer
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UnitOfWorkError {
    #[error("transaction begin failed: {0}")]
    Begin(String),
    #[error("transaction commit failed: {0}")]
    Commit(String),
    #[error("transaction rollback: {0}")]
    Rollback(String),
    #[error("operation error: {0}")]
    Operation(String),
}

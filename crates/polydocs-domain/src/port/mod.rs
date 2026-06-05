mod arc;
mod git;
mod indexing;
mod preset;
mod search;
mod unit_of_work;

pub use git::{GitClient, GitClientError};
pub use indexing::{
    Chunker, ChunkerError, Cloner, ClonerError, CodeBlock, Embedder, EmbedderError, ParsedDocument,
    Parser, ParserError, ParserRegistry, Writer, WriterError,
};
pub use preset::{PresetError, PresetRegistry};
pub use search::{DocStore, DocStoreError, MetricsSummary, VectorStore, VectorStoreError};
pub use unit_of_work::{BoxFuture, UnitOfWork, UnitOfWorkError, UnitOfWorkRepositories};

#[cfg(feature = "mock")]
pub use git::MockGitClient;
#[cfg(feature = "mock")]
pub use indexing::{
    MockChunker, MockCloner, MockEmbedder, MockParser, MockParserRegistry, MockWriter,
};
#[cfg(feature = "mock")]
pub use preset::MockPresetRegistry;
#[cfg(feature = "mock")]
pub use search::{MockDocStore, MockVectorStore};
#[cfg(feature = "mock")]
pub use unit_of_work::{MockUnitOfWork, MockUnitOfWorkRepositories};

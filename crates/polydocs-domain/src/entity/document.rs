use chrono::{DateTime, Utc};

use crate::{
    ChunkContent, DocsPath, DocumentIdentifier, Embedding, FunctionSignature, LibraryIdentifier,
    Title, Url,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub identifier: DocumentIdentifier,
    pub library: LibraryIdentifier,
    pub path: DocsPath,
    pub chunk_index: u32,
    pub title: Title,
    pub content: ChunkContent,
    pub url: Url,
    pub line_start: u32,
    pub line_end: u32,
    pub last_updated: DateTime<Utc>,
    pub function_signatures: Vec<FunctionSignature>,
    pub embedding: Option<Embedding>,
    /// Source language carried from the originating [`crate::Chunk`] when the
    /// document is a code snippet. `None` for prose and for code without a
    /// fence language tag. Defaulted in [`Document::new`]; set via field
    /// assignment at the chunk -> document conversion site.
    pub language: Option<String>,
    /// `true` when this document is a standalone code snippet. Defaulted to
    /// `false` in [`Document::new`]; set via field assignment at the chunk ->
    /// document conversion site.
    pub is_code: bool,
}

impl Document {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        identifier: DocumentIdentifier,
        library: LibraryIdentifier,
        path: DocsPath,
        chunk_index: u32,
        title: Title,
        content: ChunkContent,
        url: Url,
        line_start: u32,
        line_end: u32,
        last_updated: DateTime<Utc>,
        function_signatures: Vec<FunctionSignature>,
        embedding: Option<Embedding>,
    ) -> Self {
        Self {
            identifier,
            library,
            path,
            chunk_index,
            title,
            content,
            url,
            line_start,
            line_end,
            last_updated,
            function_signatures,
            embedding,
            language: None,
            is_code: false,
        }
    }
}

use std::collections::HashMap;

use crate::{
    DocStore, DocStoreError, DocumentIdentifier, Embedder, EmbedderError, LibraryIdentifier,
    QueryExpansionService, VectorStore, VectorStoreError,
};

mod warnings;

use warnings::{hybrid_degraded_warning, zero_results_warning};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RrfParameters {
    pub alpha: f64,
    pub beta: f64,
    pub k: f64,
}

impl Default for RrfParameters {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            beta: 1.0,
            k: 60.0,
        }
    }
}

impl RrfParameters {
    pub fn fuse(
        &self,
        fts_results: Vec<(DocumentIdentifier, f64)>,
        vector_results: Vec<(DocumentIdentifier, f64)>,
        limit: usize,
    ) -> Vec<ScoredDocument> {
        let mut scores: HashMap<DocumentIdentifier, f64> = HashMap::new();
        for (rank, (document, _)) in fts_results.into_iter().enumerate() {
            *scores.entry(document).or_default() += self.alpha / (self.k + rank as f64 + 1.0);
        }
        for (rank, (document, _)) in vector_results.into_iter().enumerate() {
            *scores.entry(document).or_default() += self.beta / (self.k + rank as f64 + 1.0);
        }

        let mut ranked = scores
            .into_iter()
            .map(|(document, score)| ScoredDocument { document, score })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.document.as_i64().cmp(&right.document.as_i64()))
        });
        ranked.truncate(limit);
        ranked
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoredDocument {
    pub document: DocumentIdentifier,
    pub score: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Hybrid,
    Keyword,
    Semantic,
}

pub struct HybridSearchService<D, V, E> {
    doc_store: D,
    vector_store: V,
    embedder: E,
    rrf: RrfParameters,
}

impl<D, V, E> HybridSearchService<D, V, E>
where
    D: DocStore,
    V: VectorStore,
    E: Embedder,
{
    pub fn new(doc_store: D, vector_store: V, embedder: E, rrf: RrfParameters) -> Self {
        Self {
            doc_store,
            vector_store,
            embedder,
            rrf,
        }
    }

    pub async fn search(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
        mode: SearchMode,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        let results = match mode {
            SearchMode::Hybrid => self.hybrid(query, library, limit).await,
            SearchMode::Keyword => self.keyword(query, library, limit).await,
            SearchMode::Semantic => self.semantic(query, library, limit).await,
        }?;

        // A zero-result query is not an error, but it is worth a stderr note so
        // the operator/agent does not mistake an empty index (or a too-narrow
        // library filter / over-restrictive query) for a silent failure. Goes
        // to stderr only — stdout carries the MCP protocol JSON.
        if results.is_empty() {
            eprintln!("{}", zero_results_warning(query, library));
        }

        Ok(results)
    }

    async fn hybrid(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        let search_limit = limit.saturating_mul(2);
        // Expand synonyms/acronyms only on the FTS5 keyword branch; embeddings
        // already capture the semantic equivalence, so the vector path uses the
        // raw query.
        let expanded = QueryExpansionService::expand_query(query);
        let keyword = self.doc_store.fts5_search(&expanded, library, search_limit);
        let semantic = async {
            let embedding = self.embedder.embed(query).await?;
            self.vector_store
                .search(&embedding, library, search_limit)
                .await
                .map_err(HybridSearchError::from)
        };
        let (fts_results, vector_results) = tokio::join!(keyword, semantic);

        let fts_results = fts_results.map_err(HybridSearchError::from)?;
        let resolved_vector_results = match vector_results {
            Ok(results) => results,
            Err(ref error) => {
                // The semantic branch fails for either of two reasons: the
                // embedder could not produce a query vector, or the vector
                // store could not be searched. Report which one actually broke
                // so the operator knows where to look (model download vs
                // sqlite-vec); both degrade hybrid search to FTS5-only here.
                eprintln!("{}", hybrid_degraded_warning(error));
                vec![]
            }
        };
        Ok(self.rrf.fuse(fts_results, resolved_vector_results, limit))
    }

    async fn keyword(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        let expanded = QueryExpansionService::expand_query(query);
        Ok(self.rrf.fuse(
            self.doc_store
                .fts5_search(&expanded, library, limit)
                .await?,
            vec![],
            limit,
        ))
    }

    async fn semantic(
        &self,
        query: &str,
        library: Option<&LibraryIdentifier>,
        limit: usize,
    ) -> Result<Vec<ScoredDocument>, HybridSearchError> {
        let embedding = self.embedder.embed(query).await?;
        let results = self.vector_store.search(&embedding, library, limit).await?;
        Ok(self.rrf.fuse(vec![], results, limit))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HybridSearchError {
    #[error("doc store error: {0}")]
    DocStore(#[from] DocStoreError),
    #[error("vector store error: {0}")]
    VectorStore(#[from] VectorStoreError),
    #[error("embedder error: {0}")]
    Embedder(#[from] EmbedderError),
}

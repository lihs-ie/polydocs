use crate::LibraryIdentifier;

use super::HybridSearchError;

/// Builds the actionable stderr warning emitted when hybrid search loses its
/// semantic half and degrades to FTS5-only.
///
/// The message names the actual failure (embedder vs vector store) so the
/// wording matches reality: an `Embedder` error is wrongly labelled a "vector
/// store error" otherwise, sending the operator to the wrong subsystem.
pub(super) fn hybrid_degraded_warning(error: &HybridSearchError) -> String {
    match error {
        HybridSearchError::Embedder(inner) => format!(
            "warn: embedding model unavailable; hybrid search degrading to keyword-only (FTS5): {inner}"
        ),
        other => {
            format!("warn: vector store error in hybrid search; degrading to FTS5-only: {other}")
        }
    }
}

/// Builds the stderr note emitted when a search returns zero results, so an
/// empty result set is visible rather than silently mistaken for a failure.
pub(super) fn zero_results_warning(query: &str, library: Option<&LibraryIdentifier>) -> String {
    match library {
        Some(identifier) => format!(
            "warn: search for '{query}' in library '{}' returned 0 results; \
             try a broader query or drop the library filter",
            identifier.as_str()
        ),
        None => format!(
            "warn: search for '{query}' returned 0 results; \
             the index may be empty or the query too narrow"
        ),
    }
}

#[cfg(test)]
mod tests {
    use crate::{EmbedderError, LibraryIdentifier, VectorStoreError};

    use super::super::HybridSearchError;
    use super::{hybrid_degraded_warning, zero_results_warning};

    #[test]
    fn hybrid_degraded_warning_names_embedder_failure() {
        let warning =
            hybrid_degraded_warning(&HybridSearchError::Embedder(EmbedderError::Unavailable));
        assert!(
            warning.contains("embedding model"),
            "embedder failures must be reported as an embedding-model problem, got: {warning}"
        );
        assert!(
            warning.contains("FTS5"),
            "the warning must state the keyword-only (FTS5) fallback, got: {warning}"
        );
    }

    #[test]
    fn hybrid_degraded_warning_names_vector_store_failure() {
        let warning = hybrid_degraded_warning(&HybridSearchError::VectorStore(
            VectorStoreError::Backend("sqlite-vec unavailable".to_string()),
        ));
        assert!(
            warning.contains("vector store"),
            "vector-store failures must be reported as a vector-store problem, got: {warning}"
        );
        assert!(
            !warning.contains("embedding model"),
            "a vector-store failure must NOT be mislabelled an embedding-model problem, got: {warning}"
        );
    }

    #[test]
    fn zero_results_warning_mentions_query_and_library_filter() {
        let library = LibraryIdentifier::new("tokio").unwrap();
        let warning = zero_results_warning("async runtime", Some(&library));
        assert!(warning.contains("0 results"), "got: {warning}");
        assert!(warning.contains("async runtime"), "got: {warning}");
        assert!(
            warning.contains("tokio"),
            "the library filter must be named so the user can drop it, got: {warning}"
        );
    }

    #[test]
    fn zero_results_warning_without_library_hints_at_empty_index() {
        let warning = zero_results_warning("async runtime", None);
        assert!(warning.contains("0 results"), "got: {warning}");
        assert!(
            warning.contains("index may be empty") || warning.contains("too narrow"),
            "got: {warning}"
        );
    }
}

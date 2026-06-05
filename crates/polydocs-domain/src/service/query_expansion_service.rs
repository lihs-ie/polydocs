//! Curated synonym/acronym expansion for the FTS5 keyword path.
//!
//! Keyword search misses when a query uses a short form (`ssr`, `auth`) that the
//! documentation spells out in full (`server-side rendering`, `authentication`).
//! Pure semantic search papers over this, but the FTS5 branch needs the literal
//! phrase. This service rewrites the raw query into an FTS5 MATCH string where
//! each known token becomes an OR-group of double-quoted phrases (original token
//! included), while unknown tokens pass through unchanged.
//!
//! The map is a compiled-in `const` array — no external crate (ADR-002 forbids
//! adding dependencies such as `phf` to the domain crate).

/// Curated, high-confidence web/dev/tooling synonym expansions.
///
/// Each entry maps a lowercase token to the alternative phrase(s) the docs may
/// use instead. The original token is always re-emitted by `expand_query`, so it
/// must not be repeated here.
const SYNONYMS: &[(&str, &[&str])] = &[
    ("ssr", &["server-side rendering"]),
    ("ssg", &["static site generation"]),
    ("isr", &["incremental static regeneration"]),
    ("csr", &["client-side rendering"]),
    ("auth", &["authentication"]),
    ("authn", &["authentication"]),
    ("authz", &["authorization"]),
    ("api", &["application programming interface"]),
    ("rpc", &["remote procedure call"]),
    ("orm", &["object relational mapping"]),
    ("jwt", &["json web token"]),
    ("oauth", &["open authorization"]),
    ("cli", &["command line interface"]),
    ("gui", &["graphical user interface"]),
    ("env", &["environment variable"]),
    ("config", &["configuration"]),
    ("db", &["database"]),
    ("async", &["asynchronous"]),
    ("ws", &["websocket"]),
    ("ssl", &["tls"]),
    ("k8s", &["kubernetes"]),
    ("ci", &["continuous integration"]),
    ("cd", &["continuous deployment", "continuous delivery"]),
    ("dto", &["data transfer object"]),
    ("sdk", &["software development kit"]),
    ("cors", &["cross-origin resource sharing"]),
];

/// Zero-sized, stateless expander for the FTS5 keyword path.
#[derive(Debug, Default, Clone, Copy)]
pub struct QueryExpansionService;

impl QueryExpansionService {
    /// Rewrite `query` into an FTS5 MATCH string.
    ///
    /// The query is split on whitespace. Each token is lowercased and looked up
    /// in [`SYNONYMS`]; a match becomes an OR-group `("token" OR "phrase" ...)`
    /// (the original token quoted first, followed by each curated phrase). Tokens
    /// with no match pass through unchanged. Parts are rejoined with single
    /// spaces, which FTS5 reads as an implicit AND between groups.
    pub fn expand_query(query: &str) -> String {
        query
            .split_whitespace()
            .map(Self::expand_token)
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn expand_token(token: &str) -> String {
        let lowered = token.to_lowercase();
        match Self::lookup(&lowered) {
            Some(phrases) => {
                let mut quoted = Vec::with_capacity(phrases.len() + 1);
                quoted.push(format!("\"{lowered}\""));
                for phrase in phrases {
                    quoted.push(format!("\"{phrase}\""));
                }
                format!("({})", quoted.join(" OR "))
            }
            None => token.to_string(),
        }
    }

    fn lookup(lowered: &str) -> Option<&'static [&'static str]> {
        SYNONYMS
            .iter()
            .find(|(key, _)| *key == lowered)
            .map(|(_, phrases)| *phrases)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_acronym_with_or_group() {
        let expanded = QueryExpansionService::expand_query("ssr");
        assert!(expanded.contains("\"ssr\""));
        assert!(expanded.contains("\"server-side rendering\""));
        assert!(expanded.contains(" OR "));
    }

    #[test]
    fn passes_unknown_token_through_unchanged() {
        assert_eq!(QueryExpansionService::expand_query("tokio"), "tokio");
    }

    #[test]
    fn is_deterministic() {
        let first = QueryExpansionService::expand_query("auth db config");
        let second = QueryExpansionService::expand_query("auth db config");
        assert_eq!(first, second);
    }

    #[test]
    fn expands_only_known_tokens_in_multi_token_query() {
        let expanded = QueryExpansionService::expand_query("ssr tokio guide");
        // Known token is rewritten into an OR-group.
        assert!(expanded.contains("(\"ssr\" OR \"server-side rendering\")"));
        // Unknown tokens survive verbatim, separated by single spaces.
        assert!(expanded.contains(" tokio "));
        assert!(expanded.ends_with(" guide"));
    }

    #[test]
    fn lookup_is_case_insensitive() {
        let expanded = QueryExpansionService::expand_query("AUTH");
        assert!(expanded.contains("\"authentication\""));
        // The original token is lowercased inside the group.
        assert!(expanded.contains("\"auth\""));
    }
}

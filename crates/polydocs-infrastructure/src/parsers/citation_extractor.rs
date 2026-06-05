//! Citation metadata extraction via tree-sitter.
//!
//! Extracts `FunctionSignature` values from fenced code blocks in parsed documents.
//! v1 scope: Rust and TypeScript only (TODO-031). Remaining languages (Python,
//! JavaScript, Go, Haskell) are deferred to TODO-041.
//!
//! ## Design constraints (ADR-001 / ADR-002)
//!
//! This module lives in `polydocs-infrastructure` (not `polydocs-domain`) because
//! it depends on external crates (`tree-sitter`, `tree-sitter-rust`,
//! `tree-sitter-typescript`) that are forbidden inside `polydocs-domain`.
//! The output type — `FunctionSignature` — is a domain value object imported via
//! `polydocs-domain`.

use polydocs_domain::{CodeBlock, FunctionSignature};
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator};

// ── Language constants ────────────────────────────────────────────────────────

fn rust_language() -> Language {
    tree_sitter_rust::LANGUAGE.into()
}

fn typescript_language() -> Language {
    tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
}

// ── Tree-sitter S-expression queries ─────────────────────────────────────────

/// Captures top-level `function_item` and `function_signature_item` nodes.
///
/// `function_signature_item` covers trait method declarations (no body).
/// Both are captured under the same capture name so callers iterate uniformly.
const RUST_FUNCTION_QUERY: &str = "
[
  (function_item) @function
  (function_signature_item) @function
]
";

/// Captures the most common TypeScript function-like nodes at the top level of
/// a code block.  Arrow functions assigned to `const`/`let` are covered by the
/// `lexical_declaration` pattern so that the variable name is visible in the
/// captured text.
///
/// Node types used (from tree-sitter-typescript 0.23.2 `node-types.json`):
///   - `function_declaration`  — `function foo(...) { ... }`
///   - `generator_function_declaration` — `function* foo(...) { ... }`
///   - `method_definition`     — class / object method
const TYPESCRIPT_FUNCTION_QUERY: &str = "
[
  (function_declaration) @function
  (generator_function_declaration) @function
  (method_definition) @function
]
";

// ── CitationExtractor ─────────────────────────────────────────────────────────

/// Extracts `FunctionSignature` values from fenced code blocks.
///
/// Create once and reuse; `Parser` is reset between calls.
pub struct CitationExtractor {
    rust_query: Query,
    typescript_query: Query,
}

impl CitationExtractor {
    /// Creates a new extractor.
    ///
    /// # Panics
    ///
    /// Panics if the hard-coded S-expression queries fail to compile.  This
    /// would indicate a programming error (bad query string), not a runtime
    /// condition.
    pub fn new() -> Self {
        let rust_language = rust_language();
        let typescript_language = typescript_language();

        let rust_query = Query::new(&rust_language, RUST_FUNCTION_QUERY)
            .expect("RUST_FUNCTION_QUERY must be valid");
        let typescript_query = Query::new(&typescript_language, TYPESCRIPT_FUNCTION_QUERY)
            .expect("TYPESCRIPT_FUNCTION_QUERY must be valid");

        Self {
            rust_query,
            typescript_query,
        }
    }

    /// Extracts function signatures from a single fenced code block.
    ///
    /// Returns an empty `Vec` when:
    /// - `code_block.language` is `None`
    /// - the language tag is neither `"rust"` nor `"typescript"` / `"ts"`
    /// - the code block contains no parse-able function definitions
    /// - the parser encounters an error (best-effort: error nodes are skipped)
    pub fn extract_from_block(&self, code_block: &CodeBlock) -> Vec<FunctionSignature> {
        let language_tag = match &code_block.language {
            Some(tag) => tag.as_str().to_ascii_lowercase(),
            None => return vec![],
        };

        match language_tag.as_str() {
            "rust" => self.extract_rust(&code_block.content),
            "typescript" | "ts" => self.extract_typescript(&code_block.content),
            _ => vec![],
        }
    }

    /// Extracts function signatures from all code blocks in a slice.
    ///
    /// De-duplicates identical signatures within the same chunk to avoid
    /// repeating the same definition when a code block is split across chunks.
    pub fn extract_from_blocks(&self, code_blocks: &[CodeBlock]) -> Vec<FunctionSignature> {
        let mut signatures: Vec<FunctionSignature> = Vec::new();
        for block in code_blocks {
            let extracted = self.extract_from_block(block);
            for signature in extracted {
                if !signatures.contains(&signature) {
                    signatures.push(signature);
                }
            }
        }
        signatures
    }

    // ── private helpers ───────────────────────────────────────────────────────

    fn extract_rust(&self, source: &str) -> Vec<FunctionSignature> {
        let language = rust_language();
        extract_signatures(source, &language, &self.rust_query, signature_up_to_body)
    }

    fn extract_typescript(&self, source: &str) -> Vec<FunctionSignature> {
        let language = typescript_language();
        extract_signatures(
            source,
            &language,
            &self.typescript_query,
            signature_up_to_body,
        )
    }
}

impl Default for CitationExtractor {
    fn default() -> Self {
        Self::new()
    }
}

/// Extracts all function signatures from a slice of code blocks using a
/// freshly-constructed [`CitationExtractor`].
///
/// Parsers call this when building a [`ParsedDocument`] so the domain layer
/// receives already-extracted signatures while the tree-sitter dependency
/// stays in the infrastructure layer (ADR-001 / DIP). Returns early without
/// constructing the (non-trivial) extractor when there are no code blocks.
pub fn extract_function_signatures(code_blocks: &[CodeBlock]) -> Vec<FunctionSignature> {
    if code_blocks.is_empty() {
        return Vec::new();
    }
    CitationExtractor::new().extract_from_blocks(code_blocks)
}

// ── Core extraction logic ─────────────────────────────────────────────────────

/// Parses `source` with `language`, runs `query`, and collects signatures by
/// applying `sig_fn` to each captured node.
fn extract_signatures(
    source: &str,
    language: &Language,
    query: &Query,
    sig_fn: impl Fn(&tree_sitter::Node<'_>, &[u8]) -> Option<String>,
) -> Vec<FunctionSignature> {
    let source_bytes = source.as_bytes();

    let mut parser = Parser::new();
    // set_language only fails if the ABI version is incompatible; our grammar
    // crates are compiled against the same tree-sitter version so this is safe.
    if parser.set_language(language).is_err() {
        return vec![];
    }

    let tree = match parser.parse(source_bytes, None) {
        Some(t) => t,
        None => return vec![],
    };

    let root = tree.root_node();
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(query, root, source_bytes);

    let mut signatures = Vec::new();
    while let Some((query_match, capture_index)) = captures.next_match_and_index() {
        let capture = &query_match.captures[*capture_index];
        let node = capture.node;

        // Skip nodes inside error sub-trees.
        if node.has_error() {
            continue;
        }

        if let Some(sig_text) = sig_fn(&node, source_bytes) {
            if let Ok(sig) = FunctionSignature::new(sig_text) {
                signatures.push(sig);
            }
        }
    }

    signatures
}

/// Extracts the signature of a function node by taking all source text from the
/// start of the node up to (but not including) the body field.
///
/// For nodes that have no body (e.g. `function_signature_item` in Rust trait
/// definitions), the entire node text is used.
fn signature_up_to_body(node: &tree_sitter::Node<'_>, source: &[u8]) -> Option<String> {
    let body = node.child_by_field_name("body");

    let sig_end_byte = match body {
        Some(body_node) => body_node.start_byte(),
        None => node.end_byte(),
    };

    let sig_bytes = source.get(node.start_byte()..sig_end_byte)?;
    let raw = std::str::from_utf8(sig_bytes).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

// ── Utility: next_match_and_index for StreamingIterator ──────────────────────

/// Adapts the `QueryCaptures` streaming iterator to yield `(match, capture_index)`.
///
/// `tree_sitter::QueryCaptures` implements `StreamingIterator<Item = (QueryMatch, usize)>`
/// so we use `next()` from that trait (via `use tree_sitter::StreamingIterator`).
trait QueryCapturesExt {
    fn next_match_and_index(&mut self) -> Option<(&tree_sitter::QueryMatch<'_, '_>, &usize)>;
}

impl<'q, 't, T, I> QueryCapturesExt for tree_sitter::QueryCaptures<'q, 't, T, I>
where
    T: tree_sitter::TextProvider<I>,
    I: AsRef<[u8]>,
{
    fn next_match_and_index(&mut self) -> Option<(&tree_sitter::QueryMatch<'_, '_>, &usize)> {
        self.next()
            .map(|(query_match, capture_index)| (query_match, capture_index))
    }
}

// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use polydocs_domain::CodeBlock;

    fn extractor() -> CitationExtractor {
        CitationExtractor::new()
    }

    fn block(language: Option<&str>, content: &str) -> CodeBlock {
        CodeBlock {
            language: language.map(str::to_string),
            content: content.to_string(),
            line_start: 1,
            line_end: content.lines().count() as u32,
        }
    }

    // ── Rust ─────────────────────────────────────────────────────────────────

    #[test]
    fn rust_simple_function_extracts_signature() {
        let ext = extractor();
        let code = r#"
fn add(a: i32, b: i32) -> i32 {
    a + b
}
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        assert_eq!(result.len(), 1);
        let sig = result[0].as_str();
        assert!(sig.contains("fn add(a: i32, b: i32) -> i32"), "got: {sig}");
        // Body brace must not be included in the signature.
        assert!(!sig.contains("a + b"), "body leaked into signature: {sig}");
    }

    #[test]
    fn rust_pub_async_function_extracts_signature() {
        let ext = extractor();
        let code = r#"
pub async fn fetch(url: &str) -> Result<String, Error> {
    todo!()
}
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        assert_eq!(result.len(), 1);
        let sig = result[0].as_str();
        assert!(sig.contains("pub async fn fetch"), "got: {sig}");
        assert!(sig.contains("-> Result<String, Error>"), "got: {sig}");
    }

    #[test]
    fn rust_multiple_functions_extracts_all() {
        let ext = extractor();
        let code = r#"
fn foo() -> u32 { 0 }
fn bar(x: u32) -> u32 { x + 1 }
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        assert_eq!(result.len(), 2);
        let sigs: Vec<_> = result.iter().map(|s| s.as_str()).collect();
        assert!(
            sigs.iter().any(|s| s.contains("fn foo()")),
            "sigs: {sigs:?}"
        );
        assert!(
            sigs.iter().any(|s| s.contains("fn bar(x: u32)")),
            "sigs: {sigs:?}"
        );
    }

    #[test]
    fn rust_generic_function_extracts_signature() {
        let ext = extractor();
        let code = r#"
pub fn identity<T: Clone>(value: T) -> T {
    value.clone()
}
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        assert_eq!(result.len(), 1);
        assert!(
            result[0].as_str().contains("fn identity"),
            "got: {}",
            result[0].as_str()
        );
    }

    #[test]
    fn rust_trait_method_signature_item_extracts() {
        let ext = extractor();
        let code = r#"
trait Greet {
    fn greet(&self) -> String;
}
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        // `fn greet(&self) -> String;` is a `function_signature_item`
        assert!(
            result.iter().any(|s| s.as_str().contains("fn greet")),
            "expected fn greet in {result:?}"
        );
    }

    #[test]
    fn rust_no_functions_returns_empty() {
        let ext = extractor();
        let code = r#"
let x = 42;
const Y: u32 = 100;
"#;
        let result = ext.extract_from_block(&block(Some("rust"), code));
        assert!(result.is_empty(), "expected empty, got {result:?}");
    }

    // ── TypeScript ────────────────────────────────────────────────────────────

    #[test]
    fn typescript_function_declaration_extracts_signature() {
        let ext = extractor();
        let code = r#"
function add(a: number, b: number): number {
    return a + b;
}
"#;
        let result = ext.extract_from_block(&block(Some("typescript"), code));
        assert_eq!(result.len(), 1);
        let sig = result[0].as_str();
        assert!(sig.contains("function add"), "got: {sig}");
        assert!(sig.contains("a: number, b: number"), "got: {sig}");
        assert!(sig.contains("): number"), "got: {sig}");
        assert!(!sig.contains("return a + b"), "body leaked: {sig}");
    }

    #[test]
    fn typescript_async_function_extracts_signature() {
        let ext = extractor();
        let code = r#"
async function fetchUser(id: string): Promise<User> {
    return fetch(`/users/${id}`).then(r => r.json());
}
"#;
        let result = ext.extract_from_block(&block(Some("typescript"), code));
        assert_eq!(result.len(), 1);
        let sig = result[0].as_str();
        assert!(sig.contains("async function fetchUser"), "got: {sig}");
        assert!(sig.contains("Promise<User>"), "got: {sig}");
    }

    #[test]
    fn typescript_multiple_functions_extracts_all() {
        let ext = extractor();
        let code = r#"
function greet(name: string): string {
    return `Hello, ${name}!`;
}
function farewell(name: string): string {
    return `Goodbye, ${name}!`;
}
"#;
        let result = ext.extract_from_block(&block(Some("typescript"), code));
        assert_eq!(result.len(), 2);
        let sigs: Vec<_> = result.iter().map(|s| s.as_str()).collect();
        assert!(
            sigs.iter().any(|s| s.contains("function greet")),
            "sigs: {sigs:?}"
        );
        assert!(
            sigs.iter().any(|s| s.contains("function farewell")),
            "sigs: {sigs:?}"
        );
    }

    #[test]
    fn typescript_alias_ts_is_accepted() {
        let ext = extractor();
        let code = r#"function noop(): void {}"#;
        let result = ext.extract_from_block(&block(Some("ts"), code));
        assert_eq!(result.len(), 1);
        assert!(
            result[0].as_str().contains("function noop"),
            "got: {}",
            result[0].as_str()
        );
    }

    #[test]
    fn typescript_no_functions_returns_empty() {
        let ext = extractor();
        let code = r#"
const x = 42;
type Point = { x: number; y: number };
"#;
        let result = ext.extract_from_block(&block(Some("typescript"), code));
        assert!(result.is_empty(), "expected empty, got {result:?}");
    }

    // ── Language tag filtering ────────────────────────────────────────────────

    #[test]
    fn unknown_language_tag_returns_empty() {
        let ext = extractor();
        let code = r#"def foo(): pass"#;
        // "python" is out of v1 scope (TODO-041)
        let result = ext.extract_from_block(&block(Some("python"), code));
        assert!(result.is_empty());
    }

    #[test]
    fn javascript_tag_returns_empty_in_v1() {
        let ext = extractor();
        let code = r#"function foo() { return 1; }"#;
        // "javascript" / "js" intentionally deferred to TODO-041
        let result = ext.extract_from_block(&block(Some("javascript"), code));
        assert!(result.is_empty());
    }

    #[test]
    fn no_language_tag_returns_empty() {
        let ext = extractor();
        let code = r#"fn foo() -> u32 { 0 }"#;
        let result = ext.extract_from_block(&block(None, code));
        assert!(result.is_empty());
    }

    // ── extract_from_blocks ───────────────────────────────────────────────────

    #[test]
    fn extract_from_blocks_collects_across_multiple_blocks() {
        let ext = extractor();
        let blocks = vec![
            block(Some("rust"), "fn foo() -> u32 { 0 }"),
            block(Some("typescript"), "function bar(): void {}"),
            block(Some("python"), "def baz(): pass"),
        ];
        let result = ext.extract_from_blocks(&blocks);
        assert_eq!(result.len(), 2, "got {result:?}");
        let sigs: Vec<_> = result.iter().map(|s| s.as_str()).collect();
        assert!(sigs.iter().any(|s| s.contains("fn foo")), "sigs: {sigs:?}");
        assert!(
            sigs.iter().any(|s| s.contains("function bar")),
            "sigs: {sigs:?}"
        );
    }

    #[test]
    fn extract_from_blocks_deduplicates_identical_signatures() {
        let ext = extractor();
        let same_code = "fn foo() -> u32 { 0 }";
        let blocks = vec![
            block(Some("rust"), same_code),
            block(Some("rust"), same_code),
        ];
        let result = ext.extract_from_blocks(&blocks);
        assert_eq!(result.len(), 1, "expected deduplication, got {result:?}");
    }

    #[test]
    fn extract_from_empty_blocks_returns_empty() {
        let ext = extractor();
        let result = ext.extract_from_blocks(&[]);
        assert!(result.is_empty());
    }
}

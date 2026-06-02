use std::collections::HashMap;

use polydocs_domain::{Parser, ParserRegistry};

use super::{LhsParser, MdParser, MdxParser};

/// Dispatches to the appropriate [`Parser`] based on file extension.
///
/// Supported extensions in v1 scope:
/// - `md`  → [`MdParser`]
/// - `mdx` → [`MdxParser`]
/// - `lhs` → [`LhsParser`]
///
/// Unsupported extensions return `None` from [`get_parser`](ParserRegistry::get_parser),
/// allowing callers to skip and log without stopping the pipeline (REQ-001).
pub struct DefaultParserRegistry {
    parsers: HashMap<String, Box<dyn Parser>>,
}

impl DefaultParserRegistry {
    pub fn new() -> Self {
        let mut parsers: HashMap<String, Box<dyn Parser>> = HashMap::new();
        parsers.insert("md".to_string(), Box::new(MdParser));
        parsers.insert("mdx".to_string(), Box::new(MdxParser));
        parsers.insert("lhs".to_string(), Box::new(LhsParser));
        Self { parsers }
    }
}

impl Default for DefaultParserRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ParserRegistry for DefaultParserRegistry {
    fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser> {
        self.parsers.get(extension).map(|parser| parser.as_ref())
    }

    fn supported_extensions(&self) -> Vec<&'static str> {
        // Return the statically known extensions in a deterministic order.
        vec!["md", "mdx", "lhs"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> DefaultParserRegistry {
        DefaultParserRegistry::new()
    }

    #[test]
    fn md_extension_returns_a_parser() {
        let registry = registry();
        let parser = registry.get_parser("md");
        assert!(parser.is_some());
        assert_eq!(parser.unwrap().supported_extension(), "md");
    }

    #[test]
    fn mdx_extension_returns_a_parser() {
        let registry = registry();
        let parser = registry.get_parser("mdx");
        assert!(parser.is_some());
        assert_eq!(parser.unwrap().supported_extension(), "mdx");
    }

    #[test]
    fn lhs_extension_returns_a_parser() {
        let registry = registry();
        let parser = registry.get_parser("lhs");
        assert!(parser.is_some());
        assert_eq!(parser.unwrap().supported_extension(), "lhs");
    }

    #[test]
    fn unsupported_extension_returns_none() {
        let registry = registry();
        assert!(registry.get_parser("rst").is_none());
        assert!(registry.get_parser("adoc").is_none());
        assert!(registry.get_parser("txt").is_none());
        assert!(registry.get_parser("py").is_none());
        assert!(registry.get_parser("").is_none());
    }

    #[test]
    fn supported_extensions_contains_all_three_formats() {
        let registry = registry();
        let extensions = registry.supported_extensions();
        assert!(extensions.contains(&"md"), "md should be supported");
        assert!(extensions.contains(&"mdx"), "mdx should be supported");
        assert!(extensions.contains(&"lhs"), "lhs should be supported");
        assert_eq!(extensions.len(), 3);
    }

    #[test]
    fn default_constructs_same_as_new() {
        let registry = DefaultParserRegistry::default();
        assert!(registry.get_parser("md").is_some());
        assert!(registry.get_parser("mdx").is_some());
        assert!(registry.get_parser("lhs").is_some());
    }
}

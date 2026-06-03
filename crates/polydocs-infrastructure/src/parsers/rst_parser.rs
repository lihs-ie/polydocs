//! reStructuredText parser backed by the `rst_parser` + `document_tree` crates.
//!
//! # Line numbers (v1 limitation)
//! The `document_tree` AST does not carry byte-offset or line-number information.
//! `line_start` and `line_end` are therefore fixed at **0** in v1.  Contract tests
//! assert this explicitly; future versions may add offset tracking when the upstream
//! crate exposes it.

use async_trait::async_trait;
use document_tree::{
    Element, HasChildren,
    element_categories::{BodyElement, StructuralSubElement, SubStructure, TextOrInlineElement},
    elements as e,
};
use polydocs_domain::{CodeBlock, DocsPath, ParsedDocument, Parser, ParserError};

#[derive(Debug, Default, Clone, Copy)]
pub struct RstParser;

#[async_trait]
impl Parser for RstParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        parse_rst(content)
    }

    fn supported_extension(&self) -> &str {
        "rst"
    }
}

fn parse_rst(content: &str) -> Result<ParsedDocument, ParserError> {
    // Empty or whitespace-only content: return empty document immediately.
    // rst_parser::parse returns an error for empty input.
    if content.trim().is_empty() {
        return Ok(ParsedDocument {
            title: None,
            headings: Vec::new(),
            plain_text: String::new(),
            code_blocks: Vec::new(),
            function_signatures: Vec::new(),
        });
    }

    let document = rst_parser::parse(content).map_err(|err| ParserError::ParseFailed {
        reason: err.to_string(),
    })?;

    let mut state = TraverseState::default();
    traverse_document(&document, &mut state);

    let code_blocks = state.code_blocks;
    let function_signatures = super::citation_extractor::extract_function_signatures(&code_blocks);
    Ok(ParsedDocument {
        title: state.title,
        headings: state.headings,
        plain_text: normalize_plain_text(&state.plain_text),
        code_blocks,
        function_signatures,
    })
}

// ---------------------------------------------------------------------------
// AST traversal
// ---------------------------------------------------------------------------

#[derive(Default)]
struct TraverseState {
    title: Option<String>,
    headings: Vec<String>,
    plain_text: String,
    code_blocks: Vec<CodeBlock>,
}

fn traverse_document(document: &e::Document, state: &mut TraverseState) {
    for child in document.children() {
        traverse_structural(child, state);
    }
}

fn traverse_structural(elem: &StructuralSubElement, state: &mut TraverseState) {
    match elem {
        StructuralSubElement::Title(title) => {
            let text = collect_text_or_inline(title.children());
            if !text.is_empty() {
                if state.title.is_none() {
                    state.title = Some(text.clone());
                }
                state.headings.push(text.clone());
                state.push_plain_text(&text);
            }
        }
        StructuralSubElement::SubStructure(sub) => {
            traverse_substructure(sub, state);
        }
        _ => {}
    }
}

fn traverse_substructure(sub: &SubStructure, state: &mut TraverseState) {
    match sub {
        SubStructure::Section(section) => {
            for child in section.children() {
                traverse_structural(child, state);
            }
        }
        SubStructure::BodyElement(body) => {
            traverse_body_element(body, state);
        }
        _ => {}
    }
}

fn traverse_body_element(elem: &BodyElement, state: &mut TraverseState) {
    match elem {
        BodyElement::Paragraph(paragraph) => {
            let text = collect_text_or_inline(paragraph.children());
            if !text.is_empty() {
                state.push_plain_text(&text);
            }
        }
        BodyElement::LiteralBlock(literal_block) => {
            let content = collect_text_or_inline(literal_block.children());
            // Detect language from classes:
            // - code directive sets classes = ["code", "<language>"]
            // - plain :: literal block has empty classes
            let classes = literal_block.classes();
            let language = if classes.first().map(String::as_str) == Some("code") {
                classes.get(1).cloned()
            } else {
                None
            };
            state.code_blocks.push(CodeBlock {
                language,
                content,
                // v1: no offset info in document_tree AST
                line_start: 0,
                line_end: 0,
            });
        }
        // Admonition variants (Note, Warning, etc.) — extract body text
        BodyElement::Note(note) => {
            for child in note.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Warning(warning) => {
            for child in warning.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Hint(hint) => {
            for child in hint.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Tip(tip) => {
            for child in tip.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Caution(caution) => {
            for child in caution.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Danger(danger) => {
            for child in danger.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Error(error) => {
            for child in error.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Important(important) => {
            for child in important.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::Attention(attention) => {
            for child in attention.children() {
                traverse_body_element(child, state);
            }
        }
        BodyElement::BlockQuote(bq) => {
            use document_tree::element_categories::SubBlockQuote;
            for child in bq.children() {
                if let SubBlockQuote::BodyElement(body) = child {
                    traverse_body_element(body, state);
                }
            }
        }
        BodyElement::BulletList(list) => {
            for item in list.children() {
                for child in item.children() {
                    traverse_body_element(child, state);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Text extraction helpers
// ---------------------------------------------------------------------------

fn collect_text_or_inline(children: &[TextOrInlineElement]) -> String {
    let mut buf = String::new();
    for child in children {
        collect_text_recursive(child, &mut buf);
    }
    buf
}

fn collect_text_recursive(elem: &TextOrInlineElement, buf: &mut String) {
    match elem {
        TextOrInlineElement::String(s) => buf.push_str(s),
        TextOrInlineElement::Emphasis(em) => {
            for child in em.children() {
                collect_text_recursive(child, buf);
            }
        }
        TextOrInlineElement::Strong(strong) => {
            for child in strong.children() {
                collect_text_recursive(child, buf);
            }
        }
        TextOrInlineElement::Literal(lit) => {
            for s in lit.children() {
                buf.push_str(s);
            }
        }
        TextOrInlineElement::Reference(r) => {
            for child in r.children() {
                collect_text_recursive(child, buf);
            }
        }
        TextOrInlineElement::Subscript(s) => {
            for child in s.children() {
                collect_text_recursive(child, buf);
            }
        }
        TextOrInlineElement::Superscript(s) => {
            for child in s.children() {
                collect_text_recursive(child, buf);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

impl TraverseState {
    fn push_plain_text(&mut self, text: &str) {
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
        self.plain_text.push_str(text);
    }
}

fn normalize_plain_text(text: &str) -> String {
    text.replace("\n\n\n", "\n\n")
        .trim_matches('\n')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_directive_produces_code_block_with_language() {
        let content = "Title\n=====\n\n.. code:: rust\n\n    fn main() {}\n\nEnd.\n";
        let result = parse_rst(content).expect("parse_rst failed");
        assert_eq!(
            result.code_blocks.len(),
            1,
            "expected 1 code block, got: {result:?}"
        );
        assert_eq!(result.code_blocks[0].language.as_deref(), Some("rust"));
        assert!(result.code_blocks[0].content.contains("fn main()"));
    }

    #[test]
    fn literal_block_produces_code_block_without_language() {
        // rst_parser crate requires standalone :: on its own line to trigger literal_block
        let content = "Title\n=====\n\nExample:\n\n::\n\n    hello world\n\nEnd.\n";
        let result = parse_rst(content).expect("parse_rst failed");
        assert_eq!(
            result.code_blocks.len(),
            1,
            "expected 1 literal block, got: {result:?}"
        );
        assert!(result.code_blocks[0].language.is_none());
    }

    #[test]
    fn title_is_extracted_from_section() {
        let content = "My Title\n========\n\nSome text.\n";
        let result = parse_rst(content).expect("parse_rst failed");
        assert_eq!(result.title.as_deref(), Some("My Title"));
    }
}

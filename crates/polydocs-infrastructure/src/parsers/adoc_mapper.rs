//! AdocMapper — pure function that converts DocBook5 XML bytes to [`ParsedDocument`].
//!
//! This is the second stage of the AsciiDoc parse pipeline.  `AdocParser` calls
//! `asciidoctor -b docbook5` and feeds the resulting XML to this mapper.
//!
//! # Line numbers (v1 limitation)
//! DocBook5 XML does not embed source line information (unless `--sourcemap` is
//! requested, which adds complexity).  `line_start` and `line_end` are therefore
//! fixed at **0** in v1.

use polydocs_domain::{CodeBlock, ParsedDocument, ParserError};
use quick_xml::{Reader, events::Event};

/// Pure XML mapper from DocBook5 to [`ParsedDocument`].
pub struct AdocMapper;

impl AdocMapper {
    /// Convert DocBook5 XML bytes to [`ParsedDocument`].
    ///
    /// # Errors
    /// Returns [`ParserError::ParseFailed`] when:
    /// - `xml_bytes` is empty
    /// - XML is malformed
    pub fn docbook_to_parsed_document(xml_bytes: &[u8]) -> Result<ParsedDocument, ParserError> {
        if xml_bytes.is_empty() {
            return Err(ParserError::ParseFailed {
                reason: "empty DocBook XML input".into(),
            });
        }

        let mut reader = Reader::from_reader(xml_bytes);

        let mut state = MapperState::default();

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref element)) => {
                    let local_name = local_name_str(element.name().as_ref()).to_string();
                    if matches!(
                        local_name.as_str(),
                        "programlisting" | "screen" | "literallayout"
                    ) {
                        let language = element
                            .attributes()
                            .filter_map(|attr| attr.ok())
                            .find(|attr| local_name_str(attr.key.as_ref()) == "language")
                            .and_then(|attr| {
                                #[allow(deprecated)]
                                attr.unescape_value()
                                    .ok()
                                    .map(|v| v.trim().to_string())
                                    .filter(|s| !s.is_empty())
                            });
                        state.start_code_block(language);
                    } else {
                        state.handle_start(&local_name);
                    }
                }
                Ok(Event::End(ref element)) => {
                    let local_name = local_name_str(element.name().as_ref()).to_string();
                    state.handle_end(&local_name);
                }
                Ok(Event::Text(ref text)) => {
                    let content = text
                        .decode()
                        .map_err(|e| ParserError::ParseFailed {
                            reason: format!("XML text decode error: {e}"),
                        })?
                        .into_owned();
                    state.handle_text(content);
                }
                Ok(Event::CData(ref cdata)) => {
                    // CDATA sections in programlisting — treat as raw text
                    let content = String::from_utf8_lossy(cdata.as_ref()).into_owned();
                    state.handle_text(content);
                }
                Ok(Event::Eof) => break,
                Err(e) => {
                    return Err(ParserError::ParseFailed {
                        reason: format!("XML parse error: {e}"),
                    });
                }
                _ => {}
            }
        }

        let code_blocks = state.code_blocks;
        let function_signatures =
            super::citation_extractor::extract_function_signatures(&code_blocks);
        Ok(ParsedDocument {
            title: state.title,
            headings: state.headings,
            plain_text: normalize_plain_text(&state.plain_text),
            code_blocks,
            function_signatures,
        })
    }
}

// ---------------------------------------------------------------------------
// State machine
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MapperState {
    title: Option<String>,
    headings: Vec<String>,
    plain_text: String,
    code_blocks: Vec<CodeBlock>,

    /// Stack tracking which element we are inside.
    element_stack: Vec<ElementKind>,

    /// Buffer for the current code block content.
    code_buffer: String,
    /// Language of the current code block (from `language` attribute).
    code_language: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum ElementKind {
    Title,
    Section,
    Para,
    Programlisting,
    Other,
}

impl MapperState {
    fn start_code_block(&mut self, language: Option<String>) {
        self.element_stack.push(ElementKind::Programlisting);
        self.code_language = language;
        self.code_buffer.clear();
    }

    fn handle_start(&mut self, local_name: &str) {
        let kind = match local_name {
            "title" => ElementKind::Title,
            "section" => ElementKind::Section,
            "para" | "simpara" => ElementKind::Para,
            _ => ElementKind::Other,
        };
        self.element_stack.push(kind);
    }

    fn handle_end(&mut self, local_name: &str) {
        let popped = self.element_stack.pop();
        match local_name {
            "programlisting" | "screen" | "literallayout" => {
                let mut content = std::mem::take(&mut self.code_buffer);
                if !content.is_empty() && !content.ends_with('\n') {
                    content.push('\n');
                }
                let language = self.code_language.take();
                self.code_blocks.push(CodeBlock {
                    language,
                    content,
                    line_start: 0,
                    line_end: 0,
                });
            }
            "para" | "simpara" => {
                if matches!(popped, Some(ElementKind::Para)) {
                    self.ensure_newline();
                }
            }
            _ => {}
        }
    }

    fn handle_text(&mut self, content: String) {
        match self.element_stack.last() {
            Some(ElementKind::Programlisting) => {
                self.code_buffer.push_str(&content);
            }
            Some(ElementKind::Title) => {
                let trimmed = content.trim().to_string();
                if trimmed.is_empty() {
                    return;
                }
                // Determine if we are inside a section element
                let in_section = self.element_stack.contains(&ElementKind::Section);
                if self.title.is_none() && !in_section {
                    // Top-level document title
                    self.title = Some(trimmed.clone());
                } else {
                    // Section heading
                    if !self.headings.contains(&trimmed) {
                        self.headings.push(trimmed.clone());
                    }
                }
                self.push_plain_text(&trimmed);
            }
            _ => {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    self.push_plain_text(trimmed);
                }
            }
        }
    }

    fn push_plain_text(&mut self, text: &str) {
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
        self.plain_text.push_str(text);
    }

    fn ensure_newline(&mut self) {
        if !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Extract the local name (without namespace prefix) from a qualified XML name.
fn local_name_str(qname: &[u8]) -> &str {
    let s = std::str::from_utf8(qname).unwrap_or("");
    if let Some(pos) = s.rfind(':') {
        &s[pos + 1..]
    } else {
        s
    }
}

fn normalize_plain_text(text: &str) -> String {
    text.replace("\n\n\n", "\n\n")
        .trim_matches('\n')
        .to_string()
}

use std::ops::Range;

use async_trait::async_trait;
use polydocs_domain::{CodeBlock, DocsPath, ParsedDocument, Parser, ParserError};
use pulldown_cmark::{
    CodeBlockKind, Event, HeadingLevel, Options, Parser as CmarkParser, Tag, TagEnd,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct MdParser;

#[async_trait]
impl Parser for MdParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        parse_markdown(content)
    }

    fn supported_extension(&self) -> &str {
        "md"
    }
}

fn parse_markdown(content: &str) -> Result<ParsedDocument, ParserError> {
    let mut state = ParseState::default();
    let parser = CmarkParser::new_ext(content, Options::all()).into_offset_iter();
    for (event, range) in parser {
        state.handle_event(content, event, range)?;
    }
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

#[derive(Default)]
struct ParseState {
    title: Option<String>,
    headings: Vec<String>,
    plain_text: String,
    code_blocks: Vec<CodeBlock>,
    heading: Option<HeadingState>,
    code_block: Option<CodeBlockState>,
    in_metadata_block: bool,
}

impl ParseState {
    fn handle_event(
        &mut self,
        source: &str,
        event: Event<'_>,
        range: Range<usize>,
    ) -> Result<(), ParserError> {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => {
                self.in_metadata_block = true;
            }
            Event::End(TagEnd::MetadataBlock(_)) => {
                self.in_metadata_block = false;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                self.heading = Some(HeadingState {
                    level,
                    text: String::new(),
                });
                self.ensure_plain_text_boundary();
            }
            Event::End(TagEnd::Heading(_)) => {
                let heading = self
                    .heading
                    .take()
                    .ok_or_else(|| ParserError::ParseFailed {
                        reason: "heading end without matching start".into(),
                    })?;
                let text = heading.text.trim().to_string();
                if heading.level == HeadingLevel::H1 && self.title.is_none() {
                    self.title = Some(text.clone());
                }
                if !text.is_empty() {
                    self.headings.push(text);
                }
                self.ensure_plain_text_newline();
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                self.ensure_plain_text_boundary();
                let language = code_block_language(&kind);
                self.code_block = Some(CodeBlockState {
                    language,
                    text: String::new(),
                    body_start: None,
                    body_end: None,
                });
            }
            Event::End(TagEnd::CodeBlock) => {
                let state = self
                    .code_block
                    .take()
                    .ok_or_else(|| ParserError::ParseFailed {
                        reason: "code block end without matching start".into(),
                    })?;
                let body_start = state.body_start.unwrap_or(range.start);
                let body_end = state.body_end.unwrap_or(body_start);
                let (line_start, line_end) = code_block_line_range(source, body_start..body_end);
                self.code_blocks.push(CodeBlock {
                    language: state.language,
                    content: state.text,
                    line_start,
                    line_end,
                });
            }
            Event::Text(text) => self.push_text(&text, Some(range)),
            Event::Code(text) => self.push_text(&text, None),
            Event::Html(text) | Event::InlineHtml(text) => self.push_text(&text, None),
            Event::SoftBreak | Event::HardBreak => self.push_line_break(),
            Event::Rule => {
                self.ensure_plain_text_newline();
            }
            Event::TaskListMarker(checked) => {
                self.push_text(if checked { "[x] " } else { "[ ] " }, None);
            }
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => {
                self.push_text(&text, None);
            }
            Event::Start(_) => {}
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Item
                | TagEnd::TableRow
                | TagEnd::TableCell
                | TagEnd::BlockQuote(_),
            ) => self.ensure_plain_text_newline(),
            Event::End(_) => {}
        }
        Ok(())
    }

    fn push_text(&mut self, text: &str, range: Option<Range<usize>>) {
        if self.in_metadata_block {
            return;
        }
        if let Some(code_block) = &mut self.code_block {
            code_block.text.push_str(text);
            if let Some(range) = range {
                code_block.body_start.get_or_insert(range.start);
                code_block.body_end = Some(range.end);
            }
            self.plain_text.push_str(text);
            return;
        }
        if let Some(heading) = &mut self.heading {
            heading.text.push_str(text);
        }
        self.plain_text.push_str(text);
    }

    fn push_line_break(&mut self) {
        if let Some(code_block) = &mut self.code_block {
            code_block.text.push('\n');
        }
        if let Some(heading) = &mut self.heading {
            heading.text.push(' ');
        }
        self.ensure_plain_text_newline();
    }

    fn ensure_plain_text_boundary(&mut self) {
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
    }

    fn ensure_plain_text_newline(&mut self) {
        if !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
    }
}

struct HeadingState {
    level: HeadingLevel,
    text: String,
}

struct CodeBlockState {
    language: Option<String>,
    text: String,
    body_start: Option<usize>,
    body_end: Option<usize>,
}

fn code_block_language(kind: &CodeBlockKind<'_>) -> Option<String> {
    match kind {
        CodeBlockKind::Indented => None,
        CodeBlockKind::Fenced(info) => info
            .split_whitespace()
            .next()
            .filter(|language| !language.is_empty())
            .map(str::to_string),
    }
}

fn code_block_line_range(source: &str, body_range: Range<usize>) -> (u32, u32) {
    let body = &source[body_range.clone()];
    let line_start = line_number_at_offset(source, body_range.start);
    let line_count = body.lines().count().max(1) as u32;
    (line_start, line_start + line_count - 1)
}

fn line_number_at_offset(source: &str, offset: usize) -> u32 {
    source[..offset]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count() as u32
        + 1
}

fn normalize_plain_text(text: &str) -> String {
    text.replace("\n\n\n", "\n\n")
        .trim_matches('\n')
        .to_string()
}

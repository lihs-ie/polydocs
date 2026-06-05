use async_trait::async_trait;
use markdown::mdast::Node;
use polydocs_domain::{CodeBlock, DocsPath, ParsedDocument, Parser, ParserError};

#[derive(Debug, Default, Clone, Copy)]
pub struct MdxParser;

#[async_trait]
impl Parser for MdxParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        parse_mdx(content)
    }

    fn supported_extension(&self) -> &str {
        "mdx"
    }
}

fn parse_mdx(content: &str) -> Result<ParsedDocument, ParserError> {
    let tree = mdxjs::mdast_util_from_mdx(content, &mdxjs::Options::gfm()).map_err(|err| {
        ParserError::ParseFailed {
            reason: err.to_string(),
        }
    })?;
    let mut state = MdxState::default();
    state.walk_block(&tree);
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
struct MdxState {
    title: Option<String>,
    headings: Vec<String>,
    plain_text: String,
    code_blocks: Vec<CodeBlock>,
}

impl MdxState {
    fn walk_block(&mut self, node: &Node) {
        match node {
            Node::Root(root) => self.walk_children(&root.children),
            Node::Heading(heading) => {
                let text = text_content(&heading.children);
                if heading.depth == 1 && self.title.is_none() {
                    self.title = Some(text.clone());
                }
                if !text.is_empty() {
                    self.headings.push(text.clone());
                    self.push_text_block(&text);
                }
            }
            Node::Code(code) => {
                let content = code_block_content(&code.value);
                let line_start = code
                    .position
                    .as_ref()
                    .map(|position| position.start.line as u32 + 1)
                    .unwrap_or(1);
                let line_count = code.value.lines().count().max(1) as u32;
                self.code_blocks.push(CodeBlock {
                    language: code.lang.as_ref().and_then(|lang| {
                        lang.split_whitespace()
                            .next()
                            .filter(|lang| !lang.is_empty())
                            .map(str::to_string)
                    }),
                    content: content.clone(),
                    line_start,
                    line_end: line_start + line_count - 1,
                });
                self.push_text_block(&code.value);
            }
            Node::MdxjsEsm(_) | Node::MdxFlowExpression(_) => {}
            Node::Paragraph(paragraph) => self.push_text_block(&text_content(&paragraph.children)),
            Node::Blockquote(blockquote) => self.walk_children(&blockquote.children),
            Node::List(list) => self.walk_children(&list.children),
            Node::ListItem(item) => self.walk_children(&item.children),
            Node::MdxJsxFlowElement(element) => self.walk_children(&element.children),
            Node::Table(table) => self.walk_children(&table.children),
            Node::TableRow(row) => self.walk_children(&row.children),
            Node::TableCell(cell) => self.walk_children(&cell.children),
            Node::FootnoteDefinition(definition) => self.walk_children(&definition.children),
            Node::Delete(delete) => self.push_text_block(&text_content(&delete.children)),
            Node::Emphasis(emphasis) => self.push_text_block(&text_content(&emphasis.children)),
            Node::Strong(strong) => self.push_text_block(&text_content(&strong.children)),
            Node::Link(link) => self.push_text_block(&text_content(&link.children)),
            Node::LinkReference(link) => self.push_text_block(&text_content(&link.children)),
            Node::MdxJsxTextElement(element) => {
                self.push_text_block(&text_content(&element.children))
            }
            Node::Text(text) => self.push_text_block(&text.value),
            Node::InlineCode(code) => self.push_text_block(&code.value),
            Node::InlineMath(math) => self.push_text_block(&math.value),
            Node::Math(math) => self.push_text_block(&math.value),
            Node::Html(html) => self.push_text_block(&html.value),
            Node::Yaml(_)
            | Node::Toml(_)
            | Node::MdxTextExpression(_)
            | Node::Break(_)
            | Node::FootnoteReference(_)
            | Node::Image(_)
            | Node::ImageReference(_)
            | Node::ThematicBreak(_)
            | Node::Definition(_) => {}
        }
    }

    fn walk_children(&mut self, children: &[Node]) {
        for child in children {
            self.walk_block(child);
        }
    }

    fn push_text_block(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
        self.plain_text.push_str(text);
        self.plain_text.push('\n');
    }
}

fn text_content(children: &[Node]) -> String {
    let mut text = String::new();
    for child in children {
        push_inline_text(child, &mut text);
    }
    normalize_inline_text(&text)
}

fn push_inline_text(node: &Node, text: &mut String) {
    match node {
        Node::Text(value) => text.push_str(&value.value),
        Node::InlineCode(value) => text.push_str(&value.value),
        Node::InlineMath(value) => text.push_str(&value.value),
        Node::Break(_) => text.push(' '),
        Node::Emphasis(value) => push_inline_children(&value.children, text),
        Node::Strong(value) => push_inline_children(&value.children, text),
        Node::Delete(value) => push_inline_children(&value.children, text),
        Node::Link(value) => push_inline_children(&value.children, text),
        Node::LinkReference(value) => push_inline_children(&value.children, text),
        Node::MdxJsxTextElement(value) => push_inline_children(&value.children, text),
        Node::MdxJsxFlowElement(value) => push_inline_children(&value.children, text),
        Node::MdxTextExpression(_) | Node::MdxFlowExpression(_) | Node::MdxjsEsm(_) => {}
        other => {
            if let Some(children) = other.children() {
                push_inline_children(children, text);
            }
        }
    }
}

fn push_inline_children(children: &[Node], text: &mut String) {
    for child in children {
        push_inline_text(child, text);
    }
}

fn code_block_content(value: &str) -> String {
    let mut content = value.to_string();
    if !content.ends_with('\n') {
        content.push('\n');
    }
    content
}

fn normalize_inline_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_plain_text(text: &str) -> String {
    text.replace("\n\n\n", "\n\n")
        .trim_matches('\n')
        .to_string()
}

use async_trait::async_trait;
use polydocs_domain::{CodeBlock, DocsPath, ParsedDocument, Parser, ParserError};

/// Literate Haskell (`.lhs`) parser.
///
/// Supports two styles:
/// - **Bird-track** (`> ` prefix): lines starting with `> ` are Haskell code; all other
///   non-empty lines are prose.
/// - **LaTeX** (`\begin{code}` … `\end{code}`): everything between the delimiters is
///   Haskell code; everything outside is prose or LaTeX mark-up.
///
/// When both styles coexist in the same file the parser handles them correctly because the
/// state machine is line-oriented and the two delimiters are non-overlapping.
#[derive(Debug, Default, Clone, Copy)]
pub struct LhsParser;

#[async_trait]
impl Parser for LhsParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        parse_lhs(content)
    }

    fn supported_extension(&self) -> &str {
        "lhs"
    }
}

fn parse_lhs(content: &str) -> Result<ParsedDocument, ParserError> {
    let mut state = ParseState::new(content);
    state.run();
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
// State machine
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Prose,
    BirdTrackCode,
    LatexCode,
}

struct ParseState<'source> {
    source: &'source str,
    mode: Mode,
    title: Option<String>,
    headings: Vec<String>,
    plain_text: String,
    code_blocks: Vec<CodeBlock>,
    /// Accumulated lines for the current code block.
    code_buffer: String,
    /// 1-based line number of the first code line in the current block.
    code_block_start_line: u32,
    /// 1-based line number of the last code line seen so far in the current block.
    code_block_end_line: u32,
}

impl<'source> ParseState<'source> {
    fn new(source: &'source str) -> Self {
        Self {
            source,
            mode: Mode::Prose,
            title: None,
            headings: Vec::new(),
            plain_text: String::new(),
            code_blocks: Vec::new(),
            code_buffer: String::new(),
            code_block_start_line: 0,
            code_block_end_line: 0,
        }
    }

    fn run(&mut self) {
        let mut line_number: u32 = 0;
        let mut previous_mode = Mode::Prose;

        for line in self.source.lines() {
            line_number += 1;

            match self.mode {
                Mode::Prose => {
                    if line == "\\begin{code}" {
                        self.flush_code_block_if_pending();
                        previous_mode = Mode::Prose;
                        self.mode = Mode::LatexCode;
                        continue;
                    }

                    if is_bird_track_line(line) {
                        let code_line = &line[2..]; // strip leading "> "
                        if previous_mode != Mode::BirdTrackCode {
                            self.flush_code_block_if_pending();
                            self.code_block_start_line = line_number;
                        }
                        self.code_block_end_line = line_number;
                        self.code_buffer.push_str(code_line);
                        self.code_buffer.push('\n');
                        self.mode = Mode::BirdTrackCode;
                        previous_mode = Mode::BirdTrackCode;
                        continue;
                    }

                    // Plain prose line
                    if self.mode == Mode::Prose {
                        self.handle_prose_line(line);
                    }
                    previous_mode = Mode::Prose;
                }

                Mode::BirdTrackCode => {
                    if is_bird_track_line(line) {
                        let code_line = &line[2..]; // strip leading "> "
                        self.code_block_end_line = line_number;
                        self.code_buffer.push_str(code_line);
                        self.code_buffer.push('\n');
                        previous_mode = Mode::BirdTrackCode;
                        continue;
                    }

                    // A blank line between Bird-track blocks still belongs to prose.
                    // Flush the current Bird-track code block and re-process this line as prose.
                    self.flush_code_block_if_pending();
                    self.mode = Mode::Prose;
                    previous_mode = Mode::Prose;

                    // Re-process the current line as prose (it cannot be \begin{code} here
                    // because `> ` takes priority over LaTeX in ambiguous files, but guard
                    // for correctness).
                    if line == "\\begin{code}" {
                        self.mode = Mode::LatexCode;
                    } else {
                        self.handle_prose_line(line);
                    }
                }

                Mode::LatexCode => {
                    if line == "\\end{code}" {
                        self.flush_code_block_if_pending();
                        self.mode = Mode::Prose;
                        previous_mode = Mode::Prose;
                        continue;
                    }

                    if self.code_buffer.is_empty() {
                        self.code_block_start_line = line_number;
                    }
                    self.code_block_end_line = line_number;
                    self.code_buffer.push_str(line);
                    self.code_buffer.push('\n');
                }
            }
        }

        // File ended while still inside a code block — flush whatever is buffered.
        self.flush_code_block_if_pending();
    }

    // -----------------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------------

    fn handle_prose_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            self.ensure_plain_text_newline();
            return;
        }

        // Detect headings: LaTeX `\section{…}` / `\subsection{…}` / plain `= Title =`
        // style (Org-mode-like) are not Haskell conventions, so we only look for
        // the simplest heuristic: a line that is all non-code and looks like a title.
        // We keep it minimal: no heading detection for LHS prose beyond extracting
        // the first non-empty line as the title.
        if self.title.is_none() {
            // Strip common LaTeX title markers if present.
            let candidate = strip_latex_title(trimmed).unwrap_or(trimmed);
            if !candidate.is_empty() {
                self.title = Some(candidate.to_string());
            }
        }

        self.push_prose(trimmed);
    }

    fn push_prose(&mut self, text: &str) {
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
        self.plain_text.push_str(text);
    }

    fn ensure_plain_text_newline(&mut self) {
        if !self.plain_text.is_empty() && !self.plain_text.ends_with('\n') {
            self.plain_text.push('\n');
        }
    }

    fn flush_code_block_if_pending(&mut self) {
        if self.code_buffer.is_empty() {
            return;
        }
        self.code_blocks.push(CodeBlock {
            language: Some("haskell".to_string()),
            content: self.code_buffer.clone(),
            line_start: self.code_block_start_line,
            line_end: self.code_block_end_line,
        });
        self.code_buffer.clear();
        self.code_block_start_line = 0;
        self.code_block_end_line = 0;
    }
}

// ---------------------------------------------------------------------------
// Free functions
// ---------------------------------------------------------------------------

/// Returns `true` if `line` is a Bird-track code line (starts with `"> "`).
///
/// Note: a line consisting only of `>` (without a trailing space) is *not*
/// a Bird-track code line per the Literate Haskell specification.
fn is_bird_track_line(line: &str) -> bool {
    line.starts_with("> ")
}

/// If `text` looks like a LaTeX title command (`\title{…}`) strip the wrapper
/// and return the inner text.  Returns `None` for ordinary prose lines.
fn strip_latex_title(text: &str) -> Option<&str> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix("\\title{") {
        return inner.strip_suffix('}');
    }
    None
}

fn normalize_plain_text(text: &str) -> String {
    text.replace("\n\n\n", "\n\n")
        .trim_matches('\n')
        .to_string()
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str) -> ParsedDocument {
        parse_lhs(content).expect("parse_lhs should not fail")
    }

    // -----------------------------------------------------------------------
    // Bird-track tests
    // -----------------------------------------------------------------------

    #[test]
    fn bird_track_single_block_is_extracted_as_code_block() {
        let content =
            "This is prose.\n\n> add :: Int -> Int -> Int\n> add x y = x + y\n\nMore prose.\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 1);
        let block = &parsed.code_blocks[0];
        assert_eq!(block.language.as_deref(), Some("haskell"));
        assert_eq!(block.content, "add :: Int -> Int -> Int\nadd x y = x + y\n");
        assert_eq!(block.line_start, 3);
        assert_eq!(block.line_end, 4);
    }

    #[test]
    fn bird_track_prose_is_collected_as_plain_text() {
        let content = "Hello world.\n\n> main = putStrLn \"hi\"\n";
        let parsed = parse(content);

        assert!(parsed.plain_text.contains("Hello world."));
        assert!(!parsed.plain_text.contains("> main"));
    }

    #[test]
    fn bird_track_two_separate_blocks_produce_two_code_blocks() {
        let content = "Intro.\n\n> f x = x + 1\n\nBetween.\n\n> g x = x * 2\n\nEnd.\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 2);
        assert_eq!(parsed.code_blocks[0].content, "f x = x + 1\n");
        assert_eq!(parsed.code_blocks[1].content, "g x = x * 2\n");
    }

    #[test]
    fn bird_track_line_numbers_are_correct() {
        let content = "line1\nline2\n> code_a\n> code_b\nline5\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 1);
        assert_eq!(parsed.code_blocks[0].line_start, 3);
        assert_eq!(parsed.code_blocks[0].line_end, 4);
    }

    // -----------------------------------------------------------------------
    // LaTeX tests
    // -----------------------------------------------------------------------

    #[test]
    fn latex_begin_end_code_is_extracted_as_code_block() {
        let content = "Some prose.\n\n\\begin{code}\nmain :: IO ()\nmain = return ()\n\\end{code}\n\nAfter.\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 1);
        let block = &parsed.code_blocks[0];
        assert_eq!(block.language.as_deref(), Some("haskell"));
        assert_eq!(block.content, "main :: IO ()\nmain = return ()\n");
        assert_eq!(block.line_start, 4);
        assert_eq!(block.line_end, 5);
    }

    #[test]
    fn latex_prose_outside_code_is_plain_text() {
        let content = "Prose before.\n\\begin{code}\nfoo = 1\n\\end{code}\nProse after.\n";
        let parsed = parse(content);

        assert!(parsed.plain_text.contains("Prose before."));
        assert!(parsed.plain_text.contains("Prose after."));
        assert!(!parsed.plain_text.contains("\\begin{code}"));
        assert!(!parsed.plain_text.contains("foo = 1"));
    }

    #[test]
    fn latex_multiple_code_blocks_are_extracted() {
        let content =
            "A.\n\\begin{code}\nx = 1\n\\end{code}\nB.\n\\begin{code}\ny = 2\n\\end{code}\nC.\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 2);
        assert_eq!(parsed.code_blocks[0].content, "x = 1\n");
        assert_eq!(parsed.code_blocks[1].content, "y = 2\n");
    }

    // -----------------------------------------------------------------------
    // Title / heading extraction
    // -----------------------------------------------------------------------

    #[test]
    fn first_prose_line_becomes_title() {
        let content = "My Module\n\n> f = 1\n";
        let parsed = parse(content);

        assert_eq!(parsed.title.as_deref(), Some("My Module"));
    }

    #[test]
    fn latex_title_command_is_stripped_for_title() {
        let content = "\\title{A Literate Module}\n\nSome prose.\n\n> f = 1\n";
        let parsed = parse(content);

        assert_eq!(parsed.title.as_deref(), Some("A Literate Module"));
    }

    // -----------------------------------------------------------------------
    // Edge cases
    // -----------------------------------------------------------------------

    #[test]
    fn empty_content_produces_empty_document() {
        let parsed = parse("");

        assert!(parsed.title.is_none());
        assert!(parsed.headings.is_empty());
        assert!(parsed.plain_text.is_empty());
        assert!(parsed.code_blocks.is_empty());
    }

    #[test]
    fn code_only_bird_track_document_has_no_prose() {
        let content = "> module Main where\n> main = return ()\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 1);
        assert!(parsed.plain_text.is_empty());
    }

    #[test]
    fn prose_only_document_has_no_code_blocks() {
        let content = "This is just prose.\nNo code here.\n";
        let parsed = parse(content);

        assert!(parsed.code_blocks.is_empty());
        assert!(parsed.plain_text.contains("This is just prose."));
    }

    #[test]
    fn bird_track_gt_without_space_is_not_code() {
        // A lone `>` (without a trailing space) should be treated as prose.
        let content = ">not a bird-track line\n> this is code\n";
        let parsed = parse(content);

        assert_eq!(parsed.code_blocks.len(), 1);
        assert_eq!(parsed.code_blocks[0].content, "this is code\n");
        assert!(parsed.plain_text.contains(">not a bird-track line"));
    }

    #[test]
    fn supported_extension_is_lhs() {
        assert_eq!(LhsParser.supported_extension(), "lhs");
    }
}

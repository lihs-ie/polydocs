use crate::{Chunk, ChunkContent, Chunker, ChunkerError, DocsPath, ParsedDocument, Title};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkingService {
    pub token_cap: usize,
}

impl Default for ChunkingService {
    fn default() -> Self {
        Self { token_cap: 512 }
    }
}

impl ChunkingService {
    pub fn chunk(&self, content: &str, base_line: u32) -> Result<Vec<Chunk>, ChunkerError> {
        self.chunk_with_title(content, base_line, None)
    }

    fn chunk_with_title(
        &self,
        content: &str,
        base_line: u32,
        fallback_title: Option<&str>,
    ) -> Result<Vec<Chunk>, ChunkerError> {
        if content.contains('\0') {
            return Err(ChunkerError::SplitFailed {
                reason: "NUL byte is not allowed".into(),
            });
        }
        if content.trim().is_empty() {
            return Ok(vec![]);
        }

        let mut chunks = Vec::new();
        let mut next_index = 0;
        for section in split_heading_sections(content, base_line) {
            let title = section
                .title
                .as_deref()
                .or(fallback_title)
                .unwrap_or_default();
            split_section_by_cap(
                &section,
                self.token_cap.max(1),
                title,
                &mut |lines, title| {
                    let chunk = build_chunk(next_index, lines, title)?;
                    next_index += 1;
                    chunks.push(chunk);
                    Ok(())
                },
            )?;
        }
        Ok(chunks)
    }
}

impl Chunker for ChunkingService {
    // Per-chunk `line_start`/`line_end` index the normalized `plain_text`
    // (`base_line = 1`), not original source lines (RST emits 0), so
    // `Document.last_updated` is file-granular — see `add_library::file_last_updated`
    // (per-chunk line-range blame, REQ-008/REQ-013, is a v1 follow-up).
    fn chunk(
        &self,
        document: &ParsedDocument,
        _path: &DocsPath,
    ) -> Result<Vec<Chunk>, ChunkerError> {
        self.chunk_with_title(&document.plain_text, 1, document.title.as_deref())
    }
}
#[derive(Default)]
struct Section {
    lines: Vec<Line>,
    title: Option<String>,
}
#[derive(Clone)]
struct Line {
    number: u32,
    text: String,
}

fn split_heading_sections(content: &str, base_line: u32) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut current = Section::default();
    let mut in_code = false;

    for (offset, text) in content.lines().enumerate() {
        let line = Line {
            number: base_line + offset as u32,
            text: text.to_string(),
        };
        let fence = is_fence(text);
        if !in_code && heading_title(text).is_some() && has_content(&current.lines) {
            sections.push(current);
            current = Section::default();
        }
        if !in_code && current.title.is_none() {
            current.title = heading_title(text).map(str::to_string);
        }
        current.lines.push(line);
        if fence {
            in_code = !in_code;
        }
    }

    if has_content(&current.lines) {
        sections.push(current);
    }
    sections
}

fn split_section_by_cap(
    section: &Section,
    token_cap: usize,
    title: &str,
    emit: &mut impl FnMut(&[Line], &str) -> Result<(), ChunkerError>,
) -> Result<(), ChunkerError> {
    let mut current = Vec::new();
    let mut current_tokens = 0;
    let mut in_code = false;

    for (index, line) in section.lines.iter().enumerate() {
        let line_tokens = line.text.split_whitespace().count();
        let next_is_fence =
            matches!(section.lines.get(index + 1), Some(next) if is_fence(&next.text));
        if !in_code && !next_is_fence && line_tokens > token_cap {
            if has_content(&current) {
                emit(&current, title)?;
                current.clear();
                current_tokens = 0;
            }
            emit_word_chunks(line, token_cap, title, emit)?;
            continue;
        }
        if !in_code
            && !is_fence(&line.text)
            && !current.is_empty()
            && current_tokens + line_tokens > token_cap
        {
            emit(&current, title)?;
            current.clear();
            current_tokens = 0;
        }

        current.push(line.clone());
        current_tokens += line_tokens;
        if is_fence(&line.text) {
            in_code = !in_code;
        }
    }

    if has_content(&current) {
        emit(&current, title)?;
    }
    Ok(())
}

fn emit_word_chunks(
    line: &Line,
    token_cap: usize,
    title: &str,
    emit: &mut impl FnMut(&[Line], &str) -> Result<(), ChunkerError>,
) -> Result<(), ChunkerError> {
    let words = line.text.split_whitespace().collect::<Vec<_>>();
    for part in words.chunks(token_cap) {
        let line = Line {
            number: line.number,
            text: part.join(" "),
        };
        emit(std::slice::from_ref(&line), title)?;
    }
    Ok(())
}

fn build_chunk(index: u32, lines: &[Line], title: &str) -> Result<Chunk, ChunkerError> {
    let content = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Chunk::new(
        index,
        ChunkContent::new(content)?,
        lines.first().map(|line| line.number).unwrap_or(1),
        lines.last().map(|line| line.number).unwrap_or(1),
        Title::new(title)?,
        vec![],
    ))
}

fn heading_title(line: &str) -> Option<&str> {
    ["# ", "## ", "### "]
        .into_iter()
        .find_map(|prefix| line.trim_start().strip_prefix(prefix))
        .map(str::trim)
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

fn has_content(lines: &[Line]) -> bool {
    lines.iter().any(|line| !line.text.trim().is_empty())
}

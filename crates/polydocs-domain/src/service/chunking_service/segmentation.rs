use crate::{Chunk, ChunkContent, ChunkerError, FunctionSignature, Title};

#[derive(Default)]
pub(super) struct Section {
    lines: Vec<Line>,
    pub(super) title: Option<String>,
}

#[derive(Clone)]
pub(super) struct Line {
    number: u32,
    text: String,
}

pub(super) fn split_heading_sections(content: &str, base_line: u32) -> Vec<Section> {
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

pub(super) fn split_section_by_cap(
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

pub(super) fn build_chunk(
    index: u32,
    lines: &[Line],
    title: &str,
    signatures: &[FunctionSignature],
) -> Result<Chunk, ChunkerError> {
    let content = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    // Attach the document's extracted signatures only to chunks that actually
    // contain a fenced code block, so prose-only chunks are not polluted with
    // signatures from code elsewhere in the file. Document-granular attribution
    // is a deliberate v1 simplification (see `ParsedDocument::function_signatures`).
    let chunk_signatures = if lines.iter().any(|line| is_fence(&line.text)) {
        signatures.to_vec()
    } else {
        Vec::new()
    };
    Ok(Chunk::new(
        index,
        ChunkContent::new(content)?,
        lines.first().map(|line| line.number).unwrap_or(1),
        lines.last().map(|line| line.number).unwrap_or(1),
        Title::new(title)?,
        chunk_signatures,
        // Prose chunks carry no language and are never marked as code; code is
        // emitted as standalone chunks by `ChunkingService` (Phase 2).
        None,
        false,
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

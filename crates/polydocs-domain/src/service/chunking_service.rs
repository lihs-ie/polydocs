mod segmentation;

use crate::{Chunk, Chunker, ChunkerError, DocsPath, FunctionSignature, ParsedDocument};

use segmentation::{build_chunk, split_heading_sections, split_section_by_cap};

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
        self.chunk_with_title(content, base_line, None, &[])
    }

    fn chunk_with_title(
        &self,
        content: &str,
        base_line: u32,
        fallback_title: Option<&str>,
        signatures: &[FunctionSignature],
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
                    let chunk = build_chunk(next_index, lines, title, signatures)?;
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
        self.chunk_with_title(
            &document.plain_text,
            1,
            document.title.as_deref(),
            &document.function_signatures,
        )
    }
}

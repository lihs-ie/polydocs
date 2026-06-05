mod segmentation;

use crate::{
    Chunk, ChunkContent, Chunker, ChunkerError, CodeBlock, DocsPath, FunctionSignature,
    ParsedDocument, Title,
};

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

impl ChunkingService {
    /// Builds one intact code chunk per [`CodeBlock`], preserving its `language`
    /// and never splitting it by the prose token cap (Phase 2, snippet-centric
    /// retrieval). The document's extracted `function_signatures` are attached to
    /// every code chunk so a signature-only identifier stays searchable from the
    /// snippet that defines it (document-granular attribution, matching the prose
    /// path — see [`ParsedDocument::function_signatures`]).
    ///
    /// `next_index` is advanced so the returned chunks continue the running
    /// `chunk_index` sequence. Empty code blocks are skipped.
    fn code_block_chunks(
        &self,
        code_blocks: &[CodeBlock],
        signatures: &[FunctionSignature],
        next_index: &mut u32,
    ) -> Result<Vec<Chunk>, ChunkerError> {
        let mut chunks = Vec::with_capacity(code_blocks.len());
        for block in code_blocks {
            if block.content.trim().is_empty() {
                continue;
            }
            if block.content.contains('\0') {
                return Err(ChunkerError::SplitFailed {
                    reason: "NUL byte is not allowed".into(),
                });
            }
            let title = block
                .language
                .as_deref()
                .filter(|language| !language.is_empty())
                .unwrap_or("code");
            let line_start = block.line_start.max(1);
            let line_end = block.line_end.max(line_start);
            let chunk = Chunk::new(
                *next_index,
                ChunkContent::new(&block.content)?,
                line_start,
                line_end,
                Title::new(title)?,
                signatures.to_vec(),
                block.language.clone(),
                true,
            );
            *next_index += 1;
            chunks.push(chunk);
        }
        Ok(chunks)
    }
}

impl Chunker for ChunkingService {
    // Phase 2 (snippet-centric retrieval): code and prose are separated at chunk
    // granularity. Each `ParsedDocument::code_blocks` entry becomes its own intact
    // chunk (`is_code = true`, `language` = the block's language, never split by
    // the token cap); the prose `plain_text` is chunked heading-first under the
    // token cap (`is_code = false`, `language = None`).
    //
    // Ordering: prose chunks come first in `plain_text` order, then code chunks
    // sorted (stably) by source `line_start`, with `chunk_index` assigned in that
    // final order. A single, document-order axis is not available here because the
    // two streams use different line coordinate systems — prose `line_start`
    // indexes the normalized `plain_text` (`base_line = 1`) while a `CodeBlock`'s
    // `line_start` indexes the original source (and some parsers, e.g. RST, emit
    // `0`). So `last_updated` stays file-granular (see
    // `add_library::file_last_updated`); true source-line interleaving of prose and
    // code is a follow-up that needs a shared coordinate from the parsers.
    fn chunk(
        &self,
        document: &ParsedDocument,
        _path: &DocsPath,
    ) -> Result<Vec<Chunk>, ChunkerError> {
        let mut chunks = self.chunk_with_title(
            &document.plain_text,
            1,
            document.title.as_deref(),
            &document.function_signatures,
        )?;
        let mut next_index = chunks.len() as u32;

        let mut sorted_code_blocks = document.code_blocks.clone();
        sorted_code_blocks.sort_by_key(|block| (block.line_start, block.line_end));
        let code_chunks = self.code_block_chunks(
            &sorted_code_blocks,
            &document.function_signatures,
            &mut next_index,
        )?;
        chunks.extend(code_chunks);
        Ok(chunks)
    }
}

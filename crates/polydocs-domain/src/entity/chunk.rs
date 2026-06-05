use crate::{ChunkContent, FunctionSignature, Title};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub chunk_index: u32,
    pub content: ChunkContent,
    pub line_start: u32,
    pub line_end: u32,
    pub title: Title,
    pub function_signatures: Vec<FunctionSignature>,
    /// Source language of this chunk when it is a code block (e.g. `"rust"`),
    /// taken verbatim from the parser's `CodeBlock::language`. `None` for prose
    /// chunks and for code blocks whose fence carried no language tag.
    pub language: Option<String>,
    /// `true` when this chunk is a standalone code block emitted intact (not
    /// split by the prose token cap); `false` for heading-first prose chunks.
    pub is_code: bool,
}

impl Chunk {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        chunk_index: u32,
        content: ChunkContent,
        line_start: u32,
        line_end: u32,
        title: Title,
        function_signatures: Vec<FunctionSignature>,
        language: Option<String>,
        is_code: bool,
    ) -> Self {
        Self {
            chunk_index,
            content,
            line_start,
            line_end,
            title,
            function_signatures,
            language,
            is_code,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_carries_language_and_is_code_for_a_code_chunk() {
        let chunk = Chunk::new(
            3,
            ChunkContent::new("fn main() {}").unwrap(),
            10,
            12,
            Title::new("rust").unwrap(),
            vec![],
            Some("rust".to_string()),
            true,
        );

        assert_eq!(chunk.language.as_deref(), Some("rust"));
        assert!(chunk.is_code);
        assert_eq!(chunk.content.as_str(), "fn main() {}");
        assert_eq!(chunk.chunk_index, 3);
    }

    #[test]
    fn new_defaults_to_prose_without_language() {
        let chunk = Chunk::new(
            0,
            ChunkContent::new("hello world").unwrap(),
            1,
            1,
            Title::new("Intro").unwrap(),
            vec![],
            None,
            false,
        );

        assert_eq!(chunk.language, None);
        assert!(!chunk.is_code);
    }
}

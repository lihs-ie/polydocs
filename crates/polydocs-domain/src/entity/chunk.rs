use crate::{ChunkContent, FunctionSignature, Title};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub chunk_index: u32,
    pub content: ChunkContent,
    pub line_start: u32,
    pub line_end: u32,
    pub title: Title,
    pub function_signatures: Vec<FunctionSignature>,
}

impl Chunk {
    pub fn new(
        chunk_index: u32,
        content: ChunkContent,
        line_start: u32,
        line_end: u32,
        title: Title,
        function_signatures: Vec<FunctionSignature>,
    ) -> Self {
        Self {
            chunk_index,
            content,
            line_start,
            line_end,
            title,
            function_signatures,
        }
    }
}

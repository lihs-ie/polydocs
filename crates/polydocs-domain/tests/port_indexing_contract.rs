use std::path::Path;

use async_trait::async_trait;
use polydocs_domain::{
    BaseUrl, Chunk, ChunkContent, Chunker, ChunkerError, Cloner, ClonerError, CodeBlock, CommitSha,
    DocsPath, Embedder, EmbedderError, Embedding, ParsedDocument, Parser, ParserError,
    ParserRegistry, Title, WriterError,
};

struct FakeCloner;

#[async_trait]
impl Cloner for FakeCloner {
    async fn clone_sparse(
        &self,
        _repo_url: &BaseUrl,
        _branch: &str,
        _docs_path: &DocsPath,
        _dest: &Path,
    ) -> Result<CommitSha, ClonerError> {
        CommitSha::new("abcdef1").map_err(|err| ClonerError::Git(err.to_string()))
    }

    async fn fetch_head_sha(
        &self,
        _repo_url: &BaseUrl,
        _branch: &str,
    ) -> Result<CommitSha, ClonerError> {
        CommitSha::new("abcdef1").map_err(|err| ClonerError::Git(err.to_string()))
    }

    async fn diff_paths(
        &self,
        _repo_path: &Path,
        _from_sha: &CommitSha,
        _to_sha: &CommitSha,
        _docs_path: &DocsPath,
    ) -> Result<Vec<DocsPath>, ClonerError> {
        Ok(Vec::new())
    }

    async fn fetch_and_checkout(
        &self,
        _repo_path: &Path,
        _branch: &str,
        _docs_path: &DocsPath,
        _target_sha: &CommitSha,
    ) -> Result<(), ClonerError> {
        Ok(())
    }
}

struct FakeParser;

#[async_trait]
impl Parser for FakeParser {
    async fn parse(&self, content: &str, _path: &DocsPath) -> Result<ParsedDocument, ParserError> {
        Ok(ParsedDocument {
            title: Some("Title".to_string()),
            headings: Vec::new(),
            plain_text: content.to_string(),
            code_blocks: vec![CodeBlock {
                language: Some("rust".to_string()),
                content: "fn main() {}".to_string(),
                line_start: 1,
                line_end: 1,
            }],
            function_signatures: vec![],
        })
    }

    fn supported_extension(&self) -> &str {
        "md"
    }
}

struct FakeParserRegistry {
    parser: FakeParser,
}

impl ParserRegistry for FakeParserRegistry {
    fn get_parser<'a>(&'a self, extension: &str) -> Option<&'a dyn Parser> {
        (extension == "md").then_some(&self.parser)
    }

    fn supported_extensions(&self) -> Vec<&'static str> {
        vec!["md"]
    }
}

struct FakeChunker;

impl Chunker for FakeChunker {
    fn chunk(
        &self,
        document: &ParsedDocument,
        _path: &DocsPath,
    ) -> Result<Vec<Chunk>, ChunkerError> {
        Ok(vec![Chunk::new(
            0,
            ChunkContent::new(&document.plain_text).unwrap(),
            1,
            1,
            Title::new(document.title.clone().unwrap_or_default()).unwrap(),
            Vec::new(),
            None,
            false,
        )])
    }
}

struct FakeEmbedder;

#[async_trait]
impl Embedder for FakeEmbedder {
    async fn embed(&self, _text: &str) -> Result<Embedding, EmbedderError> {
        Embedding::new(vec![0.0; Embedding::DIM])
            .map_err(|err| EmbedderError::InferenceFailed(err.to_string()))
    }

    async fn embed_batch<'a>(&self, texts: &[&'a str]) -> Result<Vec<Embedding>, EmbedderError> {
        let mut embeddings = Vec::with_capacity(texts.len());
        for text in texts {
            embeddings.push(self.embed(text).await?);
        }
        Ok(embeddings)
    }
}

#[tokio::test]
async fn indexing_ports_are_implementable() {
    let repo = BaseUrl::new("https://example.com").unwrap();
    let path = DocsPath::new("src/doc.md").unwrap();
    let sha = CommitSha::new("abcdef1").unwrap();

    FakeCloner
        .clone_sparse(&repo, "main", &path, Path::new("/tmp/repo"))
        .await
        .unwrap();
    FakeCloner.fetch_head_sha(&repo, "main").await.unwrap();
    FakeCloner
        .diff_paths(Path::new("/tmp/repo"), &sha, &sha, &path)
        .await
        .unwrap();

    let registry = FakeParserRegistry { parser: FakeParser };
    assert_eq!(registry.supported_extensions(), vec!["md"]);
    let parsed = registry
        .get_parser("md")
        .unwrap()
        .parse("content", &path)
        .await
        .unwrap();
    assert_eq!(FakeChunker.chunk(&parsed, &path).unwrap().len(), 1);
    assert_eq!(
        FakeEmbedder.embed_batch(&["a", "b"]).await.unwrap().len(),
        2
    );
}

#[test]
fn indexing_error_display_messages_are_stable() {
    assert_eq!(
        ClonerError::AuthenticationFailed.to_string(),
        "authentication failed"
    );
    assert_eq!(
        ParserError::UnsupportedExtension { ext: "txt".into() }.to_string(),
        "unsupported extension: txt"
    );
    assert_eq!(
        WriterError::Transaction("rollback".into()).to_string(),
        "transaction failed: rollback"
    );
}

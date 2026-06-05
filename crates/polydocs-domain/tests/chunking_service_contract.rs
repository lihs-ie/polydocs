use polydocs_domain::{Chunker, ChunkingService};
use proptest::prelude::*;

fn chunk_texts(chunks: &[polydocs_domain::Chunk]) -> Vec<&str> {
    chunks.iter().map(|chunk| chunk.content.as_str()).collect()
}

fn token_count(text: &str) -> usize {
    text.split_whitespace().count()
}

fn has_balanced_fences(text: &str) -> bool {
    text.lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count()
        % 2
        == 0
}

#[test]
fn default_token_cap_is_512() {
    assert_eq!(ChunkingService::default().token_cap, 512);
}

#[test]
fn chunk_splits_on_h1_to_h3_headings() {
    let content = "# Intro\nhello\n## Install\nsetup\n### API\ncall\n#### Deep\nsame section";

    let chunks = ChunkingService::default().chunk(content, 10).unwrap();
    let texts = chunk_texts(&chunks);

    assert_eq!(chunks.len(), 3);
    assert_eq!(texts[0], "# Intro\nhello");
    assert_eq!(chunks[0].line_start, 10);
    assert_eq!(chunks[0].line_end, 11);
    assert_eq!(chunks[0].title.as_str(), "Intro");
    assert_eq!(texts[1], "## Install\nsetup");
    assert_eq!(chunks[1].title.as_str(), "Install");
    assert_eq!(texts[2], "### API\ncall\n#### Deep\nsame section");
    assert_eq!(chunks[2].title.as_str(), "API");
}

#[test]
fn chunk_respects_token_cap_for_plain_text() {
    let service = ChunkingService { token_cap: 4 };
    let chunks = service
        .chunk("one two three four\nfive six seven eight\nnine ten", 1)
        .unwrap();

    assert_eq!(chunks.len(), 3);
    assert!(
        chunks
            .iter()
            .all(|chunk| token_count(chunk.content.as_str()) <= 4)
    );
}

#[test]
fn chunk_keeps_fenced_code_block_intact_even_when_cap_is_small() {
    let service = ChunkingService { token_cap: 5 };
    let content =
        "Before code\n```rust\nfn main() {\n    println!(\"hello world\");\n}\n```\nAfter code";

    let chunks = service.chunk(content, 1).unwrap();

    assert!(
        chunks
            .iter()
            .all(|chunk| has_balanced_fences(chunk.content.as_str()))
    );
    assert!(
        chunks
            .iter()
            .any(|chunk| chunk.content.as_str().contains("```rust")
                && chunk.content.as_str().contains("Before code")
                && chunk.content.as_str().contains("```"))
    );
}

#[test]
fn chunk_keeps_long_preceding_prose_with_fenced_code_block() {
    let service = ChunkingService { token_cap: 3 };
    let content = "one two three four\n```rust\nfn main() {}\n```";

    let chunks = service.chunk(content, 1).unwrap();

    assert!(chunks.iter().any(|chunk| {
        let content = chunk.content.as_str();
        content.contains("one two three four") && content.contains("```rust")
    }));
}

#[test]
fn chunk_rejects_nul_input() {
    let err = ChunkingService::default()
        .chunk("safe\0unsafe", 1)
        .expect_err("NUL must be rejected");

    assert_eq!(
        err.to_string(),
        "chunk splitting failed: NUL byte is not allowed"
    );
}

proptest! {
    #[test]
    fn chunking_preserves_all_words(words in prop::collection::vec("[a-z]{1,12}", 1..80)) {
        let content = words.join(" ");
        let chunks = ChunkingService { token_cap: 7 }.chunk(&content, 1).unwrap();
        let output = chunk_texts(&chunks).join(" ");

        for word in words {
            prop_assert!(output.split_whitespace().any(|actual| actual == word));
        }
    }

    #[test]
    fn chunking_never_splits_generated_code_fences(
        before in "([a-z]{1,8} ){0,20}",
        code in "([a-z]{1,8}\\n){1,20}",
        after in "([a-z]{1,8} ){0,20}",
    ) {
        let content = format!("{before}\n```text\n{code}```\n{after}");
        let chunks = ChunkingService { token_cap: 5 }.chunk(&content, 1).unwrap();

        for chunk in chunks {
            prop_assert!(has_balanced_fences(chunk.content.as_str()));
        }
    }

    #[test]
    fn chunking_rejects_nul_or_excludes_it(prefix in "[a-z]{0,20}", suffix in "[a-z]{0,20}") {
        let content = format!("{prefix}\0{suffix}");
        let result = ChunkingService::default().chunk(&content, 1);

        if let Ok(chunks) = result {
            prop_assert!(chunks.iter().all(|chunk| !chunk.content.as_str().contains('\0')));
        }
    }
}

#[test]
fn chunking_service_implements_chunker_trait_for_parsed_documents() {
    let parsed = polydocs_domain::ParsedDocument {
        title: Some("Manual Title".to_string()),
        headings: vec![],
        plain_text: "alpha beta".to_string(),
        code_blocks: vec![],
        function_signatures: vec![],
    };
    let path = polydocs_domain::DocsPath::new("guide.md").unwrap();

    let chunks = Chunker::chunk(&ChunkingService::default(), &parsed, &path).unwrap();

    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].content.as_str(), "alpha beta");
    assert_eq!(chunks[0].title.as_str(), "Manual Title");
}

//! Contract tests for AdocMapper (pure function) and AdocParser (subprocess).
//!
//! AdocMapper tests are non-ignored and run in CI always.
//! AdocParser subprocess tests are #[ignore] — they require the asciidoctor binary.
//! AdocParser unit tests (supported_extension) are non-ignored.
//! AdaptorMissing behaviour is verified in adoc_parser.rs #[cfg(test)] unit tests.

use polydocs_domain::{DocsPath, Parser, ParserError};
use polydocs_infrastructure::parsers::{AdocMapper, AdocParser};

// ---------------------------------------------------------------------------
// AdocMapper — pure function tests (non-ignored, CI always)
// ---------------------------------------------------------------------------

/// Minimal DocBook5 fragment with a top-level title.
const DOCBOOK_TITLE_ONLY: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<article xmlns="http://docbook.org/ns/docbook" version="5.0">
  <info>
    <title>My Article</title>
  </info>
  <para>Some content here.</para>
</article>"#;

/// DocBook5 with a programlisting and language attribute.
const DOCBOOK_WITH_SOURCE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<article xmlns="http://docbook.org/ns/docbook" version="5.0">
  <info>
    <title>Code Doc</title>
  </info>
  <section>
    <title>Section One</title>
    <para>Intro text.</para>
    <programlisting language="rust">fn main() {
    println!("hi");
}</programlisting>
  </section>
</article>"#;

/// DocBook5 programlisting without language attribute.
const DOCBOOK_NO_LANG: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<article xmlns="http://docbook.org/ns/docbook" version="5.0">
  <info>
    <title>Plain Block</title>
  </info>
  <programlisting>some plain text block</programlisting>
</article>"#;

#[test]
fn adoc_mapper_parses_docbook_title() {
    let doc = AdocMapper::docbook_to_parsed_document(DOCBOOK_TITLE_ONLY)
        .expect("AdocMapper should parse title-only DocBook5");
    assert_eq!(doc.title.as_deref(), Some("My Article"));
    assert!(
        doc.plain_text.contains("Some content"),
        "plain_text should contain paragraph text, got: {:?}",
        doc.plain_text
    );
}

#[test]
fn adoc_mapper_parses_docbook_source_block() {
    let doc = AdocMapper::docbook_to_parsed_document(DOCBOOK_WITH_SOURCE)
        .expect("AdocMapper should parse DocBook5 with source block");
    assert_eq!(doc.title.as_deref(), Some("Code Doc"));
    assert!(
        doc.headings.iter().any(|h| h.contains("Section One")),
        "headings should contain 'Section One', got: {:?}",
        doc.headings
    );
    assert_eq!(doc.code_blocks.len(), 1, "should extract 1 code block");
    assert_eq!(
        doc.code_blocks[0].language.as_deref(),
        Some("rust"),
        "code block language should be rust"
    );
    assert_eq!(
        doc.code_blocks[0].content, "fn main() {\n    println!(\"hi\");\n}\n",
        "code block content should match exactly (trailing newline required)"
    );
    // line_start/line_end are 0-fixed in v1
    assert_eq!(doc.code_blocks[0].line_start, 0);
    assert_eq!(doc.code_blocks[0].line_end, 0);
}

#[test]
fn adoc_mapper_returns_parse_failed_on_empty_input() {
    let result = AdocMapper::docbook_to_parsed_document(b"");
    assert!(
        matches!(result, Err(ParserError::ParseFailed { .. })),
        "empty input should return ParseFailed, got: {result:?}"
    );
}

#[test]
fn adoc_mapper_returns_parse_failed_on_invalid_xml() {
    let result = AdocMapper::docbook_to_parsed_document(b"<not valid xml");
    assert!(
        matches!(result, Err(ParserError::ParseFailed { .. })),
        "invalid XML should return ParseFailed, got: {result:?}"
    );
}

#[test]
fn adoc_mapper_handles_missing_language_attribute() {
    let doc = AdocMapper::docbook_to_parsed_document(DOCBOOK_NO_LANG)
        .expect("AdocMapper should parse DocBook5 without language attribute");
    assert_eq!(doc.code_blocks.len(), 1, "should extract 1 code block");
    assert!(
        doc.code_blocks[0].language.is_none(),
        "code block language should be None when attribute is missing, got: {:?}",
        doc.code_blocks[0].language
    );
}

// ---------------------------------------------------------------------------
// AdocParser — supported extension (non-ignored, binary not needed)
// ---------------------------------------------------------------------------

#[test]
fn adoc_parser_reports_supported_extension() {
    assert_eq!(AdocParser.supported_extension(), "adoc");
}

// ---------------------------------------------------------------------------
// AdocParser subprocess tests — require asciidoctor binary (#[ignore])
// ---------------------------------------------------------------------------

#[ignore = "requires asciidoctor binary"]
#[tokio::test]
async fn adoc_parser_parses_basic_document() {
    if which::which("asciidoctor").is_err() {
        return;
    }
    let parser = AdocParser;
    let path = DocsPath::new("docs/test.adoc").unwrap();
    let content = "= Test Document\n\nSome content.\n\n[source,rust]\n----\nfn main() {}\n----\n";

    let parsed = parser
        .parse(content, &path)
        .await
        .expect("adoc_parser should parse with asciidoctor binary");

    assert_eq!(parsed.title.as_deref(), Some("Test Document"));
    assert_eq!(parsed.code_blocks.len(), 1);
    assert_eq!(parsed.code_blocks[0].language.as_deref(), Some("rust"));
}

#[ignore = "requires asciidoctor binary"]
#[tokio::test]
async fn adoc_parser_handles_ten_adoc_samples() {
    if which::which("asciidoctor").is_err() {
        return;
    }
    let parser = AdocParser;

    let cases: &[(&str, &str)] = &[
        (
            "01_title_only",
            include_str!("fixtures/adoc/01_title_only.adoc"),
        ),
        (
            "02_sections",
            include_str!("fixtures/adoc/02_sections.adoc"),
        ),
        (
            "03_source_block",
            include_str!("fixtures/adoc/03_source_block.adoc"),
        ),
        (
            "04_multiple_sections",
            include_str!("fixtures/adoc/04_multiple_sections.adoc"),
        ),
        ("05_no_code", include_str!("fixtures/adoc/05_no_code.adoc")),
        (
            "06_paragraph_only",
            include_str!("fixtures/adoc/06_paragraph_only.adoc"),
        ),
        (
            "07_nested_sections",
            include_str!("fixtures/adoc/07_nested_sections.adoc"),
        ),
        ("08_unicode", include_str!("fixtures/adoc/08_unicode.adoc")),
        (
            "09_empty_doc",
            include_str!("fixtures/adoc/09_empty_doc.adoc"),
        ),
        (
            "10_complex_source",
            include_str!("fixtures/adoc/10_complex_source.adoc"),
        ),
    ];

    for (name, content) in cases {
        let path = DocsPath::new(format!("docs/{name}.adoc")).unwrap();
        let result = parser.parse(content, &path).await;
        match result {
            Ok(doc) => {
                // Basic sanity: non-empty docs should produce some output
                if !content.trim().is_empty() && *name != "09_empty_doc" {
                    assert!(
                        doc.title.is_some() || !doc.plain_text.is_empty(),
                        "{name}: expected some output, got empty ParsedDocument"
                    );
                }
            }
            Err(e) => {
                panic!("{name}: unexpected parse error: {e}");
            }
        }
    }
}

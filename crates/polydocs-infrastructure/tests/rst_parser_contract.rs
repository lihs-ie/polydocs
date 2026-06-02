//! Contract tests for RstParser.
//!
//! Note: line_start / line_end are 0-fixed in v1 because the document_tree AST
//! does not carry byte-offset information. This is documented in RstParser's
//! implementation and noted per test.

use polydocs_domain::{DocsPath, Parser};
use polydocs_infrastructure::parsers::RstParser;

#[test]
fn rst_parser_reports_supported_extension() {
    assert_eq!(RstParser.supported_extension(), "rst");
}

#[tokio::test]
async fn rst_parser_extracts_title_headings_plain_text_and_code_blocks() {
    let parser = RstParser;
    let path = DocsPath::new("docs/guide.rst").unwrap();
    let content = concat!(
        "Rust Example\n",
        "============\n",
        "\n",
        "A code example using the code directive.\n",
        "\n",
        ".. code:: rust\n",
        "\n",
        "    fn main() {\n",
        "        println!(\"Hello, world!\");\n",
        "    }\n",
        "\n",
        "End of document.\n",
    );

    let parsed = parser.parse(content, &path).await.expect("parsed rst");

    assert_eq!(parsed.title.as_deref(), Some("Rust Example"));
    assert!(
        parsed.headings.contains(&"Rust Example".to_string()),
        "headings should contain the title"
    );
    assert!(
        parsed.plain_text.contains("A code example"),
        "plain_text should contain paragraph text"
    );
    assert!(
        parsed.plain_text.contains("End of document"),
        "plain_text should contain text after code block"
    );
    assert_eq!(parsed.code_blocks.len(), 1, "should extract one code block");
    assert_eq!(
        parsed.code_blocks[0].language.as_deref(),
        Some("rust"),
        "language should be rust"
    );
    assert!(
        parsed.code_blocks[0].content.contains("fn main()"),
        "code block content should contain fn main()"
    );
    // line_start/line_end are 0-fixed in v1 (no AST offset info)
    assert_eq!(parsed.code_blocks[0].line_start, 0);
    assert_eq!(parsed.code_blocks[0].line_end, 0);
}

#[tokio::test]
async fn rst_parser_handles_ten_rst_samples() {
    let parser = RstParser;

    let cases = [
        Sample {
            name: "title_only",
            content: include_str!("fixtures/rst/01_title_only.rst"),
            title: Some("My Title"),
            min_headings: 1,
            code_count: 0,
            first_code_language: None,
        },
        Sample {
            name: "sections",
            content: include_str!("fixtures/rst/02_sections.rst"),
            title: Some("Introduction"),
            min_headings: 2,
            code_count: 0,
            first_code_language: None,
        },
        Sample {
            name: "literal_block",
            content: include_str!("fixtures/rst/03_literal_block.rst"),
            title: Some("Example"),
            min_headings: 1,
            code_count: 1,
            // literal blocks (:: syntax) have no language
            first_code_language: None,
        },
        Sample {
            name: "code_directive",
            content: include_str!("fixtures/rst/04_code_directive.rst"),
            title: Some("Rust Example"),
            min_headings: 1,
            code_count: 1,
            first_code_language: Some("rust"),
        },
        Sample {
            name: "multiple_sections",
            content: include_str!("fixtures/rst/05_multiple_sections.rst"),
            title: Some("Overview"),
            min_headings: 3,
            code_count: 2,
            first_code_language: Some("python"),
        },
        Sample {
            name: "paragraph_only",
            content: include_str!("fixtures/rst/06_paragraph_only.rst"),
            title: None,
            min_headings: 0,
            code_count: 0,
            first_code_language: None,
        },
        Sample {
            name: "nested_sections",
            content: include_str!("fixtures/rst/07_nested_sections.rst"),
            title: Some("Top Level"),
            min_headings: 3,
            code_count: 0,
            first_code_language: None,
        },
        Sample {
            name: "unicode",
            content: include_str!("fixtures/rst/08_unicode.rst"),
            title: Some("日本語タイトル"),
            min_headings: 1,
            code_count: 1,
            first_code_language: Some("rust"),
        },
        Sample {
            name: "no_code",
            content: include_str!("fixtures/rst/09_no_code.rst"),
            title: Some("Guide"),
            min_headings: 2,
            code_count: 0,
            first_code_language: None,
        },
        Sample {
            name: "empty_doc",
            content: include_str!("fixtures/rst/10_empty_doc.rst"),
            title: None,
            min_headings: 0,
            code_count: 0,
            first_code_language: None,
        },
    ];

    for case in &cases {
        let path = DocsPath::new(format!("docs/{}.rst", case.name)).unwrap();
        let parsed = parser
            .parse(case.content, &path)
            .await
            .unwrap_or_else(|e| panic!("{}: parse failed: {e}", case.name));

        assert_eq!(
            parsed.title.as_deref(),
            case.title,
            "{}: title mismatch",
            case.name
        );
        assert!(
            parsed.headings.len() >= case.min_headings,
            "{}: expected at least {} headings, got {}",
            case.name,
            case.min_headings,
            parsed.headings.len()
        );
        assert_eq!(
            parsed.code_blocks.len(),
            case.code_count,
            "{}: code block count mismatch",
            case.name
        );
        if let Some(expected_lang) = case.first_code_language {
            let actual_lang = parsed
                .code_blocks
                .first()
                .and_then(|b| b.language.as_deref());
            assert_eq!(
                actual_lang,
                Some(expected_lang),
                "{}: first code block language mismatch",
                case.name
            );
        }
        // Empty documents may have empty plain_text, others should not
        if case.name != "empty_doc" && case.code_count == 0 {
            assert!(
                !parsed.plain_text.trim().is_empty(),
                "{}: plain_text should not be empty for non-empty docs without code",
                case.name
            );
        }
    }
}

struct Sample {
    name: &'static str,
    content: &'static str,
    title: Option<&'static str>,
    min_headings: usize,
    code_count: usize,
    first_code_language: Option<&'static str>,
}

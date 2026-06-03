use polydocs_domain::{DocsPath, Parser};
use polydocs_infrastructure::parsers::MdParser;

#[tokio::test]
async fn md_parser_extracts_title_headings_plain_text_and_code_blocks() {
    let parser = MdParser;
    let path = DocsPath::new("docs/guide.md").unwrap();
    let content = "# Guide\n\nIntro paragraph with `inline` code.\n\n## Install\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nAfter code.\n";

    let parsed = parser.parse(content, &path).await.expect("parsed markdown");

    assert_eq!(parsed.title.as_deref(), Some("Guide"));
    assert_eq!(parsed.headings, vec!["Guide", "Install"]);
    assert!(parsed.plain_text.contains("Guide"));
    assert!(
        parsed
            .plain_text
            .contains("Intro paragraph with inline code.")
    );
    assert!(parsed.plain_text.contains("fn main()"));
    assert!(!parsed.plain_text.contains("```"));
    assert!(parsed.plain_text.contains("After code."));
    assert_eq!(parsed.code_blocks.len(), 1);
    assert_eq!(parsed.code_blocks[0].language.as_deref(), Some("rust"));
    assert_eq!(
        parsed.code_blocks[0].content,
        "fn main() {\n    println!(\"hi\");\n}\n"
    );
    assert_eq!(parsed.code_blocks[0].line_start, 8);
    assert_eq!(parsed.code_blocks[0].line_end, 10);
}

#[tokio::test]
async fn md_parser_handles_ten_markdown_samples() {
    let parser = MdParser;
    let cases = [
        Sample {
            name: "atx_heading",
            content: include_str!("fixtures/md/01_atx_heading.md"),
            title: Some("Title"),
            headings: &["Title"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "setext_heading",
            content: include_str!("fixtures/md/02_setext_heading.md"),
            title: Some("Title"),
            headings: &["Title"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "nested_headings",
            content: include_str!("fixtures/md/03_nested_headings.md"),
            title: Some("A"),
            headings: &["A", "B", "C"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "fenced_code",
            content: include_str!("fixtures/md/04_fenced_code.md"),
            title: None,
            headings: &[],
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("ts"),
                content: "const x = 1;\n",
                line_start: 4,
                line_end: 4,
            }),
        },
        Sample {
            name: "fenced_code_info_string",
            content: include_str!("fixtures/md/05_fenced_code_info_string.md"),
            title: None,
            headings: &[],
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("rust"),
                content: "fn ignored() {}\n",
                line_start: 2,
                line_end: 2,
            }),
        },
        Sample {
            name: "indented_code",
            content: include_str!("fixtures/md/06_indented_code.md"),
            title: None,
            headings: &[],
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: None,
                content: "cargo test\ncargo fmt\n",
                line_start: 3,
                line_end: 4,
            }),
        },
        Sample {
            name: "list",
            content: include_str!("fixtures/md/07_list.md"),
            title: Some("Tasks"),
            headings: &["Tasks"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "blockquote",
            content: include_str!("fixtures/md/08_blockquote.md"),
            title: Some("Quote"),
            headings: &["Quote"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "table",
            content: include_str!("fixtures/md/09_table.md"),
            title: Some("Table"),
            headings: &["Table"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "html",
            content: include_str!("fixtures/md/10_html.md"),
            title: Some("HTML"),
            headings: &["HTML"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "unicode_crlf",
            content: include_str!("fixtures/md/11_unicode_crlf.md"),
            title: Some("日本語"),
            headings: &["日本語"],
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("rust"),
                content: "fn main() {}\n",
                line_start: 4,
                line_end: 4,
            }),
        },
    ];

    for case in cases {
        let path = DocsPath::new(format!("docs/{}.md", case.name)).unwrap();
        let parsed = parser.parse(case.content, &path).await.expect(case.name);
        assert_eq!(parsed.title.as_deref(), case.title, "{}", case.name);
        assert_eq!(parsed.headings, case.headings, "{}", case.name);
        assert_eq!(parsed.code_blocks.len(), case.code_count, "{}", case.name);
        if let Some(expected) = case.first_code {
            let actual = parsed.code_blocks.first().expect("first code block");
            assert_eq!(
                actual.language.as_deref(),
                expected.language,
                "{}",
                case.name
            );
            assert_eq!(actual.content, expected.content, "{}", case.name);
            assert_eq!(actual.line_start, expected.line_start, "{}", case.name);
            assert_eq!(actual.line_end, expected.line_end, "{}", case.name);
        }
        assert!(
            !parsed.plain_text.trim().is_empty(),
            "{} should produce plain text",
            case.name
        );
    }
}

#[tokio::test]
async fn md_parser_empty_input_produces_empty_document() {
    let parser = MdParser;
    let path = DocsPath::new("docs/empty.md").unwrap();

    let parsed = parser.parse("", &path).await.expect("empty markdown");

    assert!(parsed.title.is_none());
    assert!(parsed.headings.is_empty());
    assert!(parsed.plain_text.is_empty());
    assert!(parsed.code_blocks.is_empty());
}

#[tokio::test]
async fn md_parser_whitespace_only_produces_empty_document() {
    let parser = MdParser;
    let path = DocsPath::new("docs/whitespace.md").unwrap();

    let parsed = parser
        .parse("   \n  \n", &path)
        .await
        .expect("whitespace markdown");

    assert!(parsed.title.is_none());
    assert!(parsed.headings.is_empty());
    assert!(parsed.plain_text.is_empty());
    assert!(parsed.code_blocks.is_empty());
}

#[tokio::test]
async fn md_parser_yaml_frontmatter_does_not_appear_in_plain_text() {
    let parser = MdParser;
    let path = DocsPath::new("docs/12_frontmatter.md").unwrap();
    let content = include_str!("fixtures/md/12_frontmatter.md");

    let parsed = parser
        .parse(content, &path)
        .await
        .expect("frontmatter markdown");

    assert!(
        !parsed.plain_text.contains("title: My Page"),
        "YAML frontmatter key should not appear in plain_text"
    );
    assert!(
        !parsed.plain_text.contains("description: A test page"),
        "YAML frontmatter value should not appear in plain_text"
    );
    assert!(
        parsed.plain_text.contains("Body text here."),
        "body text should appear in plain_text"
    );
    assert_eq!(
        parsed.title.as_deref(),
        Some("Actual Heading"),
        "title should come from H1 heading, not frontmatter"
    );
}

#[test]
fn md_parser_reports_supported_extension() {
    assert_eq!(MdParser.supported_extension(), "md");
}

struct Sample {
    name: &'static str,
    content: &'static str,
    title: Option<&'static str>,
    headings: &'static [&'static str],
    code_count: usize,
    first_code: Option<ExpectedCode>,
}

#[derive(Clone, Copy)]
struct ExpectedCode {
    language: Option<&'static str>,
    content: &'static str,
    line_start: u32,
    line_end: u32,
}

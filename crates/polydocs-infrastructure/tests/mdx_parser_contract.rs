use polydocs_domain::{DocsPath, Parser, ParserError};
use polydocs_infrastructure::parsers::MdxParser;

#[tokio::test]
async fn mdx_parser_extracts_title_plain_text_and_code_blocks_with_jsx() {
    let parser = MdxParser;
    let path = DocsPath::new("docs/components.mdx").unwrap();
    let content = include_str!("fixtures/mdx/01_basic_jsx.mdx");

    let parsed = parser.parse(content, &path).await.expect("parsed mdx");

    assert_eq!(parsed.title.as_deref(), Some("Components"));
    assert_eq!(parsed.headings, vec!["Components"]);
    assert!(parsed.plain_text.contains("Welcome stable docs."));
    assert!(!parsed.plain_text.contains("<Badge"));
    assert!(parsed.code_blocks.is_empty());
}

#[tokio::test]
async fn mdx_parser_handles_ten_mdx_samples() {
    let parser = MdxParser;
    let cases = [
        Sample {
            name: "basic_jsx",
            content: include_str!("fixtures/mdx/01_basic_jsx.mdx"),
            title: Some("Components"),
            headings: &["Components"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "esm_import",
            content: include_str!("fixtures/mdx/02_esm_import.mdx"),
            title: Some("Button"),
            headings: &["Button"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "export_const",
            content: include_str!("fixtures/mdx/03_export_const.mdx"),
            title: Some("API"),
            headings: &["API"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "jsx_flow",
            content: include_str!("fixtures/mdx/04_jsx_flow.mdx"),
            title: Some("Callout"),
            headings: &["Callout"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "expression",
            content: include_str!("fixtures/mdx/05_expression.mdx"),
            title: Some("Version"),
            headings: &["Version"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "fenced_tsx",
            content: include_str!("fixtures/mdx/06_fenced_tsx.mdx"),
            title: Some("Example"),
            headings: &["Example"],
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("tsx"),
                content: "export function Demo() {\n  return <Button />\n}\n",
                line_start: 4,
                line_end: 6,
            }),
        },
        Sample {
            name: "gfm_table",
            content: include_str!("fixtures/mdx/07_gfm_table.mdx"),
            title: Some("Table"),
            headings: &["Table"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "list_with_jsx",
            content: include_str!("fixtures/mdx/08_list_with_jsx.mdx"),
            title: Some("Steps"),
            headings: &["Steps"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "multiple_headings",
            content: include_str!("fixtures/mdx/09_multiple_headings.mdx"),
            title: Some("Guide"),
            headings: &["Guide", "Install", "Usage"],
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "fragment",
            content: include_str!("fixtures/mdx/10_fragment.mdx"),
            title: Some("Fragment"),
            headings: &["Fragment"],
            code_count: 0,
            first_code: None,
        },
    ];

    for case in cases {
        let path = DocsPath::new(format!("docs/{}.mdx", case.name)).unwrap();
        let parsed = parser.parse(case.content, &path).await.expect(case.name);
        assert_eq!(parsed.title.as_deref(), case.title, "{}", case.name);
        assert_eq!(parsed.headings, case.headings, "{}", case.name);
        assert_eq!(parsed.code_blocks.len(), case.code_count, "{}", case.name);
        assert!(
            !parsed.plain_text.trim().is_empty(),
            "{} should produce plain text",
            case.name
        );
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
    }
}

#[tokio::test]
async fn mdx_parser_maps_mdx_syntax_error_to_parse_failed() {
    let parser = MdxParser;
    let path = DocsPath::new("docs/broken.mdx").unwrap();
    let error = parser
        .parse("# Broken\n\n<Component>\n", &path)
        .await
        .expect_err("invalid mdx");

    assert!(matches!(error, ParserError::ParseFailed { .. }));
}

#[test]
fn mdx_parser_reports_supported_extension() {
    assert_eq!(MdxParser.supported_extension(), "mdx");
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

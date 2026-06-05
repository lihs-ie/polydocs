use polydocs_domain::{DocsPath, Parser};
use polydocs_infrastructure::parsers::LhsParser;

#[tokio::test]
async fn lhs_parser_extracts_bird_track_code_and_prose() {
    let parser = LhsParser;
    let path = DocsPath::new("src/Simple.lhs").unwrap();
    let content =
        "My Module\n\nProse text here.\n\n> add :: Int -> Int -> Int\n> add x y = x + y\n\nEnd.\n";

    let parsed = parser.parse(content, &path).await.expect("parsed lhs");

    assert_eq!(parsed.title.as_deref(), Some("My Module"));
    assert!(parsed.plain_text.contains("My Module"));
    assert!(parsed.plain_text.contains("Prose text here."));
    assert!(parsed.plain_text.contains("End."));
    assert!(!parsed.plain_text.contains("> add"));
    assert_eq!(parsed.code_blocks.len(), 1);
    assert_eq!(parsed.code_blocks[0].language.as_deref(), Some("haskell"));
    assert_eq!(
        parsed.code_blocks[0].content,
        "add :: Int -> Int -> Int\nadd x y = x + y\n"
    );
    assert_eq!(parsed.code_blocks[0].line_start, 5);
    assert_eq!(parsed.code_blocks[0].line_end, 6);
}

#[tokio::test]
async fn lhs_parser_extracts_latex_code_environment() {
    let parser = LhsParser;
    let path = DocsPath::new("src/Main.lhs").unwrap();
    let content =
        "Intro.\n\n\\begin{code}\nmain :: IO ()\nmain = return ()\n\\end{code}\n\nDone.\n";

    let parsed = parser.parse(content, &path).await.expect("parsed lhs");

    assert!(parsed.plain_text.contains("Intro."));
    assert!(parsed.plain_text.contains("Done."));
    assert!(!parsed.plain_text.contains("\\begin{code}"));
    assert!(!parsed.plain_text.contains("main = return"));
    assert_eq!(parsed.code_blocks.len(), 1);
    assert_eq!(parsed.code_blocks[0].language.as_deref(), Some("haskell"));
    assert_eq!(
        parsed.code_blocks[0].content,
        "main :: IO ()\nmain = return ()\n"
    );
    assert_eq!(parsed.code_blocks[0].line_start, 4);
    assert_eq!(parsed.code_blocks[0].line_end, 5);
}

#[tokio::test]
async fn lhs_parser_handles_ten_lhs_samples() {
    let parser = LhsParser;

    let cases = [
        Sample {
            name: "bird_track_simple",
            content: include_str!("fixtures/lhs/01_bird_track_simple.lhs"),
            title: Some("Simple Module"),
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "module Simple where\nadd :: Int -> Int -> Int\nadd x y = x + y\n",
                line_start: 5,
                line_end: 7,
            }),
        },
        Sample {
            name: "latex_style",
            content: include_str!("fixtures/lhs/02_latex_style.lhs"),
            title: Some("Latex Style Module"),
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "module LatexStyle where\n\ngreet :: String -> String\ngreet name = \"Hello, \" ++ name\n",
                line_start: 6,
                line_end: 9,
            }),
        },
        Sample {
            name: "multiple_bird_blocks",
            content: include_str!("fixtures/lhs/03_multiple_bird_blocks.lhs"),
            title: Some("Multiple Blocks"),
            code_count: 2,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "f :: Int -> Int\nf x = x + 1\n",
                line_start: 5,
                line_end: 6,
            }),
        },
        Sample {
            name: "prose_only",
            content: include_str!("fixtures/lhs/04_prose_only.lhs"),
            title: Some("Prose Only"),
            code_count: 0,
            first_code: None,
        },
        Sample {
            name: "code_only_bird_track",
            content: include_str!("fixtures/lhs/05_code_only_bird_track.lhs"),
            title: None,
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "module CodeOnly where\nmain :: IO ()\nmain = putStrLn \"hello\"\n",
                line_start: 1,
                line_end: 3,
            }),
        },
        Sample {
            name: "multiple_latex_blocks",
            content: include_str!("fixtures/lhs/06_multiple_latex_blocks.lhs"),
            title: Some("Multiple LaTeX Blocks"),
            code_count: 2,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "x :: Int\nx = 1\n",
                line_start: 6,
                line_end: 7,
            }),
        },
        Sample {
            name: "unicode_prose",
            content: include_str!("fixtures/lhs/07_unicode_prose.lhs"),
            title: Some("ユニコード prose"),
            code_count: 1,
            first_code: None,
        },
        Sample {
            name: "bird_track_line_numbers",
            content: include_str!("fixtures/lhs/08_bird_track_line_numbers.lhs"),
            title: Some("Line Numbers"),
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "firstCode = 1\nsecondCode = 2\n",
                line_start: 5,
                line_end: 6,
            }),
        },
        Sample {
            name: "latex_line_numbers",
            content: include_str!("fixtures/lhs/09_latex_line_numbers.lhs"),
            title: Some("Latex Line Numbers"),
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "codeOnLine6 = True\ncodeOnLine7 = False\n",
                line_start: 6,
                line_end: 7,
            }),
        },
        Sample {
            name: "gt_without_space_is_prose",
            content: include_str!("fixtures/lhs/10_gt_without_space_is_prose.lhs"),
            title: Some("GT Without Space"),
            code_count: 1,
            first_code: Some(ExpectedCode {
                language: Some("haskell"),
                content: "realCode = 42\n",
                line_start: 7,
                line_end: 7,
            }),
        },
    ];

    for case in cases {
        let path = DocsPath::new(format!("src/{}.lhs", case.name)).unwrap();
        let parsed = parser.parse(case.content, &path).await.expect(case.name);
        assert_eq!(parsed.title.as_deref(), case.title, "{}", case.name);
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
        if case.code_count == 0 {
            assert!(
                !parsed.plain_text.trim().is_empty(),
                "{} should produce plain text",
                case.name
            );
        }
    }
}

#[test]
fn lhs_parser_reports_supported_extension() {
    assert_eq!(LhsParser.supported_extension(), "lhs");
}

struct Sample {
    name: &'static str,
    content: &'static str,
    title: Option<&'static str>,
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

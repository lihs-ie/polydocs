use polydocs_domain::value_object::{
    BaseUrl, ChunkContent, CommitSha, DocsPath, DocumentIdentifier, Embedding, FunctionSignature,
    LibraryIdentifier, LibraryName, PresetIdentifier, StalenessBand, StalenessThresholds, Title,
    Url, ValidationError,
};
use proptest::prelude::*;

#[test]
fn library_identifier_accepts_kebab_case_and_rejects_invalid_values() {
    assert_eq!(
        LibraryIdentifier::new("nextjs-15").expect("valid").as_str(),
        "nextjs-15"
    );
    assert!(matches!(
        LibraryIdentifier::new(""),
        Err(ValidationError::EmptyValue { .. })
    ));
    assert!(matches!(
        LibraryIdentifier::new("NextJS"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        LibraryIdentifier::new("next_js"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn library_name_trims_and_limits_length() {
    assert_eq!(
        LibraryName::new(" Next.js ").expect("valid").as_str(),
        "Next.js"
    );
    assert!(matches!(
        LibraryName::new("   "),
        Err(ValidationError::EmptyValue { .. })
    ));
    assert!(LibraryName::new("a".repeat(100)).is_ok());
    assert!(matches!(
        LibraryName::new("a".repeat(101)),
        Err(ValidationError::OutOfRange { .. })
    ));
}

#[test]
fn docs_path_rejects_empty_and_parent_segments() {
    assert_eq!(
        DocsPath::new("docs/app").expect("valid").as_str(),
        "docs/app"
    );
    assert!(matches!(
        DocsPath::new(""),
        Err(ValidationError::EmptyValue { .. })
    ));
    assert!(matches!(
        DocsPath::new("docs/../secrets"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn base_url_requires_https_and_valid_authority() {
    assert_eq!(
        BaseUrl::new("https://example.com/docs")
            .expect("valid")
            .as_str(),
        "https://example.com/docs"
    );
    assert!(matches!(
        BaseUrl::new("http://example.com"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        BaseUrl::new("https://"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        BaseUrl::new("https://[::1"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn commit_sha_accepts_7_to_64_hex_chars() {
    assert_eq!(
        CommitSha::new("abcdef0").expect("valid").as_str(),
        "abcdef0"
    );
    assert!(CommitSha::new("a".repeat(64)).is_ok());
    assert!(matches!(
        CommitSha::new("abcdef"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        CommitSha::new("abcdefg"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn chunk_content_is_non_empty_and_capped_by_bytes() {
    assert_eq!(
        ChunkContent::new("content").expect("valid").as_str(),
        "content"
    );
    assert!(matches!(
        ChunkContent::new(" \n\t"),
        Err(ValidationError::EmptyValue { .. })
    ));
    assert!(ChunkContent::new("a".repeat(65_536)).is_ok());
    assert!(matches!(
        ChunkContent::new("a".repeat(65_537)),
        Err(ValidationError::OutOfRange { .. })
    ));
}

#[test]
fn title_allows_empty_and_caps_chars() {
    assert_eq!(Title::default().as_str(), "");
    assert!(Title::new("").is_ok());
    assert!(Title::new("a".repeat(512)).is_ok());
    assert!(matches!(
        Title::new("a".repeat(513)),
        Err(ValidationError::OutOfRange { .. })
    ));
}

#[test]
fn url_validates_scheme_and_authority_but_default_is_empty() {
    assert_eq!(Url::default().as_str(), "");
    assert_eq!(
        Url::new("https://example.com/page")
            .expect("valid")
            .as_str(),
        "https://example.com/page"
    );
    assert!(matches!(
        Url::new("not a url"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        Url::new("https://"),
        Err(ValidationError::InvalidFormat { .. })
    ));
    assert!(matches!(
        Url::new("https://[::1"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn function_signature_rejects_blank_values() {
    assert_eq!(
        FunctionSignature::new("fn main()").expect("valid").as_str(),
        "fn main()"
    );
    assert!(matches!(
        FunctionSignature::new(" "),
        Err(ValidationError::EmptyValue { .. })
    ));
}

#[test]
fn embedding_requires_exact_dimension() {
    let embedding = Embedding::new(vec![0.0; Embedding::DIM]).expect("valid");
    assert_eq!(embedding.as_slice().len(), 384);
    assert!(matches!(
        Embedding::new(vec![0.0; 383]),
        Err(ValidationError::OutOfRange { .. })
    ));
    assert!(matches!(
        Embedding::new(vec![0.0; 385]),
        Err(ValidationError::OutOfRange { .. })
    ));
}

#[test]
fn staleness_band_marks_stale_and_outdated_as_warnings() {
    assert!(!StalenessBand::Fresh.is_warning());
    assert!(!StalenessBand::Recent.is_warning());
    assert!(StalenessBand::Stale.is_warning());
    assert!(StalenessBand::Outdated.is_warning());
}

#[test]
fn preset_identifier_uses_same_kebab_case_rules() {
    assert_eq!(
        PresetIdentifier::new("react-router")
            .expect("valid")
            .as_str(),
        "react-router"
    );
    assert!(matches!(
        PresetIdentifier::new("react_router"),
        Err(ValidationError::InvalidFormat { .. })
    ));
}

#[test]
fn document_identifier_exposes_db_identifier_and_checked_constructor() {
    assert_eq!(DocumentIdentifier::from(42).as_i64(), 42);
    assert_eq!(DocumentIdentifier::new(1).expect("valid").as_i64(), 1);
    assert!(matches!(
        DocumentIdentifier::new(0),
        Err(ValidationError::OutOfRange { .. })
    ));
}

#[test]
fn staleness_thresholds_require_increasing_positive_values() {
    let thresholds = StalenessThresholds::default();
    assert_eq!(thresholds.fresh_days, 30);
    assert_eq!(thresholds.recent_days, 180);
    assert_eq!(thresholds.stale_days, 365);

    assert!(StalenessThresholds::new(1, 2, 3).is_ok());
    assert!(matches!(
        StalenessThresholds::new(0, 2, 3),
        Err(ValidationError::OutOfRange { .. })
    ));
    assert!(matches!(
        StalenessThresholds::new(2, 2, 3),
        Err(ValidationError::OutOfRange { .. })
    ));
    assert!(matches!(
        StalenessThresholds::new(2, 3, 3),
        Err(ValidationError::OutOfRange { .. })
    ));
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn library_identifier_accepts_valid_kebab_case(name in "[a-z][a-z0-9-]{0,30}") {
        prop_assert!(LibraryIdentifier::new(name).is_ok());
    }
}

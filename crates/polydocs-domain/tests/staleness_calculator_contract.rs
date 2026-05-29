use chrono::{Duration, TimeZone, Utc};
use polydocs_domain::{
    ChunkContent, CommitSha, DocsPath, Document, DocumentIdentifier, LibraryIdentifier,
    StalenessBand, StalenessCalculator, StalenessThresholds, Title, Url,
};

fn document_with_age_days(age_days: i64) -> Document {
    let now = fixed_now();
    Document::new(
        DocumentIdentifier::new(42).unwrap(),
        LibraryIdentifier::new("rust-book").unwrap(),
        DocsPath::new("src/search.md").unwrap(),
        0,
        Title::new("Search").unwrap(),
        ChunkContent::new("Search API details").unwrap(),
        Url::new("https://docs.example.com/search").unwrap(),
        1,
        10,
        now - Duration::days(age_days),
        vec![],
        None,
    )
}

fn fixed_now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 5, 28, 12, 0, 0).unwrap()
}

#[test]
fn calculate_derives_default_bands_with_fixed_now() {
    let cases = [
        (25, StalenessBand::Fresh),
        (100, StalenessBand::Recent),
        (200, StalenessBand::Stale),
        (400, StalenessBand::Outdated),
    ];

    for (age_days, expected_band) in cases {
        let info = StalenessCalculator::calculate(
            &document_with_age_days(age_days),
            fixed_now(),
            &StalenessThresholds::default(),
            None,
            None,
            7,
        );
        assert_eq!(info.age_days, age_days as u64);
        assert_eq!(info.staleness_band, expected_band);
    }
}

#[test]
fn staleness_band_boundaries_follow_req_013() {
    let cases = [
        (29, StalenessBand::Fresh),
        (30, StalenessBand::Recent),
        (179, StalenessBand::Recent),
        (180, StalenessBand::Stale),
        (364, StalenessBand::Stale),
        (365, StalenessBand::Stale),
        (366, StalenessBand::Outdated),
    ];

    for (age_days, expected_band) in cases {
        let info = StalenessCalculator::calculate(
            &document_with_age_days(age_days),
            fixed_now(),
            &StalenessThresholds::default(),
            None,
            None,
            0,
        );
        assert_eq!(info.staleness_band, expected_band, "{age_days} days");
    }
}

#[test]
fn calculate_clamps_future_last_updated_to_zero_days() {
    let future_document = Document {
        last_updated: fixed_now() + Duration::days(3),
        ..document_with_age_days(0)
    };

    let info = StalenessCalculator::calculate(
        &future_document,
        fixed_now(),
        &StalenessThresholds::default(),
        None,
        None,
        0,
    );

    assert_eq!(info.age_days, 0);
    assert_eq!(info.staleness_band, StalenessBand::Fresh);
}

#[test]
fn calculate_uses_custom_thresholds() {
    let thresholds = StalenessThresholds::new(7, 30, 90).unwrap();

    let info = StalenessCalculator::calculate(
        &document_with_age_days(31),
        fixed_now(),
        &thresholds,
        None,
        None,
        0,
    );

    assert_eq!(info.staleness_band, StalenessBand::Stale);
}

#[test]
fn calculate_sets_latest_and_zeroes_commits_when_sha_matches() {
    let synced = CommitSha::new("abcdef1").unwrap();
    let head = CommitSha::new("abcdef1").unwrap();

    let info = StalenessCalculator::calculate(
        &document_with_age_days(10),
        fixed_now(),
        &StalenessThresholds::default(),
        Some(&synced),
        Some(&head),
        12,
    );

    assert!(info.is_latest);
    assert_eq!(info.commits_behind, 0);
}

#[test]
fn calculate_preserves_commits_behind_when_not_latest() {
    let synced = CommitSha::new("abcdef1").unwrap();
    let head = CommitSha::new("1234567").unwrap();

    let info = StalenessCalculator::calculate(
        &document_with_age_days(10),
        fixed_now(),
        &StalenessThresholds::default(),
        Some(&synced),
        Some(&head),
        12,
    );

    assert!(!info.is_latest);
    assert_eq!(info.commits_behind, 12);
}

#[test]
fn calculate_treats_missing_sha_as_not_latest() {
    let head = CommitSha::new("1234567").unwrap();

    let info = StalenessCalculator::calculate(
        &document_with_age_days(10),
        fixed_now(),
        &StalenessThresholds::default(),
        None,
        Some(&head),
        5,
    );

    assert!(!info.is_latest);
    assert_eq!(info.commits_behind, 5);
}

#[test]
fn staleness_band_serializes_as_api_lowercase_enum() {
    assert_eq!(
        serde_json::to_string(&StalenessBand::Outdated).unwrap(),
        "\"outdated\""
    );
    assert_eq!(
        serde_json::from_str::<StalenessBand>("\"fresh\"").unwrap(),
        StalenessBand::Fresh
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::feedback_normalise::{
    FEEDBACK_CATEGORIES, NORMALISED_SCHEMA, QueryRequesters, about_chunk, classify_comment,
    is_self_feedback, normalised_file_name, summarise,
};

#[test]
fn feedback_normalise_helpers_and_schema() {
    assert_eq!(NORMALISED_SCHEMA, "atlas-feedback-normalised/v1");
    assert_eq!(FEEDBACK_CATEGORIES.len(), 8);

    let cats = classify_comment("Result was stale and off-topic for chunk 42");
    assert!(!cats.is_empty());

    let summary = summarise("  First line summary\nSecond line detail  ");
    assert!(!summary.is_empty());

    assert_eq!(about_chunk("no chunk ref", Some(99)), Some(99));

    let mut reqs = QueryRequesters::new();
    reqs.insert(
        "q-1".to_owned(),
        ("agent".to_owned(), "worker-1".to_owned()),
    );
    assert!(is_self_feedback("agent", "worker-1", "q-1", &reqs));
    assert!(!is_self_feedback("human", "drew", "q-1", &reqs));

    let fname = normalised_file_name("2026-12-08");
    assert!(fname.contains("2026-12-08"));
}

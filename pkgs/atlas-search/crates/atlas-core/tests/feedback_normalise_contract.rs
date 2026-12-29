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

    // `about_chunk_id` is only set when the comment names a chunk
    // different from the voted one (design section 6.2 point 2):
    // no chunk named, or the voted chunk named, means `None` — it
    // never falls back to the voted chunk (that is `chunk_id`).
    assert_eq!(about_chunk("no chunk ref", Some(99)), None);
    assert_eq!(
        about_chunk("the answer is in chunk 77 of the same file", Some(42)),
        Some(77)
    );
    assert_eq!(
        about_chunk("Chunk 42 itself is the problem here", Some(42)),
        None
    );
    assert_eq!(about_chunk("see chunk 7 for the right text", None), Some(7));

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

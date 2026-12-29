//! Integration contract tests for `id_store::recommendation_object` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::recommendation_object::{
    Candidate, MAX_CANDIDATES, MAX_PAGE_SIZE, PAGE_PAYLOAD_TYPE, PARENT_PAYLOAD_TYPE,
    RECOMMENDATION_PAGE_DOMAIN, RECOMMENDATION_PARENT_DOMAIN, RetentionClass, page_at, ranked,
};

fn cand(id: &str, score_micros: u64, arrival_sequence: u64) -> Candidate {
    Candidate {
        id: id.to_owned(),
        score_micros,
        arrival_sequence,
    }
}

#[test]
fn constants_and_retention_class_tokens() {
    assert_eq!(RECOMMENDATION_PARENT_DOMAIN, "id/recommendation-parent/v1");
    assert_eq!(RECOMMENDATION_PAGE_DOMAIN, "id/recommendation-page/v1");
    assert_eq!(PARENT_PAYLOAD_TYPE, "recommendation-parent-v1");
    assert_eq!(PAGE_PAYLOAD_TYPE, "recommendation-page-v1");
    assert_eq!(MAX_CANDIDATES, 10_000);
    assert_eq!(MAX_PAGE_SIZE, 1_000);

    assert!(!RetentionClass::HotIntermediate.as_str().is_empty());
    assert!(!RetentionClass::Comparison.as_str().is_empty());
}

#[test]
fn ranked_filters_by_cutoff_and_pages_deterministically() {
    let input = vec![
        cand("item-b", 500, 2),
        cand("item-a", 500, 3),
        cand("item-top", 900, 1),
        cand("item-after-cutoff", 999, 10),
    ];
    let sorted = ranked(&input, 5);
    let ids: Vec<&str> = sorted.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["item-top", "item-a", "item-b"]);

    let page0 = page_at(&input, 5, 2, 0).unwrap();
    assert_eq!(page0.position, 0);
    assert_eq!(page0.entries.len(), 2);
    assert!(!page0.done);

    let page1 = page_at(&input, 5, 2, 2).unwrap();
    assert_eq!(page1.position, 2);
    assert_eq!(page1.entries.len(), 1);
    assert_eq!(page1.entries[0].id, "item-b");
    assert!(page1.done);
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::creator_placement::{
    DAY_MS, ListingFacts, Recency, SignalKind, compute_signals, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;

fn sample_facts(now_ms: u64) -> ListingFacts {
    ListingFacts {
        identity: ProgramIdentity {
            author: "a".repeat(64),
            name: "chess".to_owned(),
            version: 2,
            content_hash: "b".repeat(64),
        },
        first_listed_at_ms: now_ms - 35 * DAY_MS,
        publication_times_ms: vec![
            now_ms - 25 * DAY_MS,
            now_ms - 19 * DAY_MS,
            now_ms - 13 * DAY_MS,
            now_ms - 7 * DAY_MS,
            now_ms - 2 * DAY_MS,
        ],
        worlds: vec!["w1".to_owned(), "w2".to_owned()],
        transparency_worlds: vec!["w1".to_owned(), "w2".to_owned()],
        under_review: false,
    }
}

#[test]
fn compute_and_verify_placement_signals() {
    let now = 100 * DAY_MS;
    let facts = sample_facts(now);
    let signals = compute_signals(&facts, now);

    assert!(signals.continuity.continuous);
    assert_eq!(signals.update_recency.recency, Recency::Fresh);
    assert!(signals.transparency.complete);
    assert!(verify_served(&signals, &facts, now).is_ok());

    let mut tampered = signals;
    tampered.update_recency.recency = Recency::Stale;
    let discrepancy = verify_served(&tampered, &facts, now).unwrap_err();
    assert_eq!(discrepancy.mismatched, vec![SignalKind::UpdateRecency]);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::creator_placement::{
    DAY_MS, ListingFacts, Recency, SignalKind, compute_signals, publication_continuity,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;

fn sample_facts(now_ms: u64) -> ListingFacts {
    ListingFacts {
        identity: ProgramIdentity {
            author: "ab".repeat(32),
            name: "plaza-demo".to_owned(),
            version: 3,
            content_hash: "cd".repeat(32),
        },
        first_listed_at_ms: now_ms - 40 * DAY_MS,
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
fn computes_continuous_fresh_complete_signals_and_verifies() {
    let now_ms = 100 * DAY_MS;
    let facts = sample_facts(now_ms);

    let cont = publication_continuity(&facts, now_ms);
    assert!(cont.listed_before_window);
    assert!(cont.continuous);

    let rec = update_recency(&facts, now_ms);
    assert_eq!(rec.age_days, Some(2));
    assert_eq!(rec.recency, Recency::Fresh);

    let trans = transparency_completeness(&facts);
    assert_eq!(trans.worlds, 2);
    assert_eq!(trans.logged_worlds, 2);
    assert!(trans.complete);

    let signals = compute_signals(&facts, now_ms);
    assert!(verify_served(&signals, &facts, now_ms).is_ok());

    let mut tampered = signals.clone();
    tampered.update_recency.recency = Recency::Stale;
    let err = verify_served(&tampered, &facts, now_ms).unwrap_err();
    assert_eq!(err.mismatched, vec![SignalKind::UpdateRecency]);
}

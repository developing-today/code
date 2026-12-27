//! Integration tests pinning `FeedLedger::snapshot` frontier-pin filtering
//! and stable `(projection_seq, entry_id)` ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedLedger, FrontierPin};

#[test]
fn snapshot_filters_by_pinned_authority_epoch_sequence_inclusive() {
    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [2; 32], 1, 0);
    let a1 = ledger
        .append("a".to_owned(), 1, 5, "o1".to_owned())
        .unwrap();
    let _a2 = ledger
        .append("a".to_owned(), 1, 6, "o2".to_owned())
        .unwrap();
    let _b1 = ledger
        .append("b".to_owned(), 2, 1, "o3".to_owned())
        .unwrap();
    let c1 = ledger
        .append("c".to_owned(), 1, 9, "o4".to_owned())
        .unwrap();
    let _c2 = ledger
        .append("c".to_owned(), 2, 0, "o5".to_owned())
        .unwrap();

    let cutoff = vec![
        FrontierPin {
            authority: "a".to_owned(),
            epoch: 1,
            sequence: 5,
        },
        FrontierPin {
            authority: "c".to_owned(),
            epoch: 1,
            sequence: 10,
        },
    ];

    let snap = ledger.snapshot(&cutoff);
    assert_eq!(snap, vec![a1, c1]);
}

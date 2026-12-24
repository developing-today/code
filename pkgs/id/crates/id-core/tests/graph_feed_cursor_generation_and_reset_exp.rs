//! Integration tests pinning `FeedLedger::{advance_generation, reset}` cursor
//! expiration and high-water mark preservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedCursorError, FeedLedger, FrontierPin};

#[test]
fn advance_generation_and_reset_expire_cursors_and_preserve_high_water() {
    let key = [0x77; 32];
    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [5; 32], 1, 0);
    ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();
    ledger
        .append("a".to_owned(), 1, 2, "o2".to_owned())
        .unwrap();

    let cutoff = vec![FrontierPin {
        authority: "a".to_owned(),
        epoch: 1,
        sequence: 10,
    }];
    let (gen1_cursor, _) = ledger.latest(&key, &cutoff, 5_000);

    ledger.advance_generation(2);
    assert_eq!(ledger.scope().generation, 2);
    assert_eq!(ledger.high_water(), 2);
    assert_eq!(
        ledger.since(&key, gen1_cursor.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );
    assert_eq!(
        ledger.before(&key, gen1_cursor.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );

    let (gen2_cursor, _) = ledger.latest(&key, &cutoff, 5_000);
    ledger.reset(3);
    assert!(ledger.entries().is_empty());
    assert_eq!(ledger.high_water(), 2);
    assert_eq!(
        ledger.since(&key, gen2_cursor.as_bytes(), 100),
        Err(FeedCursorError::Expired)
    );

    // Appending after reset allocates seq 3, never reusing 1 or 2.
    let after_reset = ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();
    assert_eq!(after_reset.projection_seq, 3);
}

//! Integration tests pinning `FeedLedger::before` backward paging in
//! `id_core::graph::feed_cursor`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedLedger, FrontierPin};

#[test]
fn before_pages_older_entries_and_stops_at_oldest_position() {
    let key = [0x19; 32];
    let mut ledger = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [4; 32], 1, 0);
    let e1 = ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();
    let e2 = ledger
        .append("a".to_owned(), 1, 2, "o2".to_owned())
        .unwrap();
    let e3 = ledger
        .append("a".to_owned(), 1, 3, "o3".to_owned())
        .unwrap();

    let cutoff = vec![FrontierPin {
        authority: "a".to_owned(),
        epoch: 1,
        sequence: 10,
    }];
    let (latest_cursor, page) = ledger.latest(&key, &cutoff, 2_000);
    assert_eq!(page, vec![e1.clone(), e2.clone(), e3]);

    // Cursor is at e3; before() returns [e1, e2] and moves cursor to e1.
    let (older_cursor, older) = ledger
        .before(&key, latest_cursor.as_bytes(), 1_000)
        .unwrap();
    assert_eq!(older, vec![e1, e2]);

    // Cursor is now at e1; another before() returns empty and keeps cursor unchanged.
    let (at_origin, empty) = ledger.before(&key, older_cursor.as_bytes(), 1_000).unwrap();
    assert_eq!(empty, [] as [id_core::graph::feed_cursor::FeedEntry; 0]);
    assert_eq!(at_origin, older_cursor);
}

//! Integration tests pinning `FeedLedger::restore` high-water floor and
//! source-key deduplication after restart.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::FeedLedger;

#[test]
fn restore_takes_max_high_water_and_deduplicates_restored_sources() {
    let mut orig = FeedLedger::new("srv".to_owned(), "t1".to_owned(), [9; 32], 1, 0);
    let e1 = orig.append("a".to_owned(), 1, 1, "o1".to_owned()).unwrap();
    let e2 = orig.append("a".to_owned(), 1, 2, "o2".to_owned()).unwrap();
    let saved = orig.entries().to_vec();

    // Even if durable_high_water lags behind entries, restore clamps up to max entry seq.
    let mut restored_low = FeedLedger::restore(
        "srv".to_owned(),
        "t1".to_owned(),
        [9; 32],
        1,
        0,
        saved.clone(),
    );
    assert_eq!(restored_low.high_water(), 2);
    assert_eq!(
        restored_low
            .append("a".to_owned(), 1, 1, "o1".to_owned())
            .unwrap(),
        e1
    );
    let e3 = restored_low
        .append("a".to_owned(), 1, 3, "o3".to_owned())
        .unwrap();
    assert_eq!(e3.projection_seq, 3);

    // If durable_high_water is ahead of retained entries, restore preserves the higher mark.
    let mut restored_high =
        FeedLedger::restore("srv".to_owned(), "t1".to_owned(), [9; 32], 1, 10, saved);
    assert_eq!(restored_high.high_water(), 10);
    assert_eq!(
        restored_high
            .append("a".to_owned(), 1, 2, "o2".to_owned())
            .unwrap(),
        e2
    );
    let e11 = restored_high
        .append("a".to_owned(), 1, 4, "o4".to_owned())
        .unwrap();
    assert_eq!(e11.projection_seq, 11);
}

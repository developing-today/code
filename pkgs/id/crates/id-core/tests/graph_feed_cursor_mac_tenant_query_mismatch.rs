//! Integration tests pinning `FeedCursorError::Mismatch` for MAC, tenant,
//! query, and malformed cursor bytes in `id_core::graph::feed_cursor`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::feed_cursor::{FeedCursorError, FeedLedger, FrontierPin};

#[test]
fn bad_mac_wrong_tenant_wrong_query_and_garbage_bytes_return_mismatch() {
    let key = [0x11; 32];
    let other_key = [0x22; 32];
    let mut ledger = FeedLedger::new("srv".to_owned(), "tenant-a".to_owned(), [7; 32], 1, 0);
    ledger
        .append("a".to_owned(), 1, 1, "o1".to_owned())
        .unwrap();
    let cutoff = vec![FrontierPin {
        authority: "a".to_owned(),
        epoch: 1,
        sequence: 5,
    }];
    let (cursor, _) = ledger.latest(&key, &cutoff, 5_000);

    // Wrong server key.
    assert_eq!(
        ledger.since(&other_key, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Tampered cursor bytes.
    let mut tampered = cursor.as_bytes().to_vec();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert_eq!(
        ledger.since(&key, &tampered, 100),
        Err(FeedCursorError::Mismatch)
    );

    // Wrong tenant.
    let other_tenant = FeedLedger::new("srv".to_owned(), "tenant-b".to_owned(), [7; 32], 1, 0);
    assert_eq!(
        other_tenant.since(&key, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Wrong query fingerprint.
    let other_query = FeedLedger::new("srv".to_owned(), "tenant-a".to_owned(), [8; 32], 1, 0);
    assert_eq!(
        other_query.since(&key, cursor.as_bytes(), 100),
        Err(FeedCursorError::Mismatch)
    );

    // Malformed bytes.
    assert_eq!(
        ledger.since(&key, b"not-cbor", 100),
        Err(FeedCursorError::Mismatch)
    );
}

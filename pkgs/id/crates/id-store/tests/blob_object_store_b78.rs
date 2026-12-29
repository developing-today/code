//! Integration contract tests for `id_store::blob_object_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_store::blob_object_store::{
    BLOB_STORE_SCHEMA_VERSION, BlobObjectStore, BlobObjectStoreError, PutBlobOutcome, PutOutcome,
};
use tempfile::tempdir;

#[test]
fn open_reopen_and_pin_validation() {
    assert_eq!(BLOB_STORE_SCHEMA_VERSION, 1);

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("blobs.redb");
    let store = BlobObjectStore::open(&db_path).unwrap();
    assert!(store.reachable_content_ids().unwrap().is_empty());

    let cid = ContentId::new(HashProfile::RawBlake3_256, [0x42u8; 32]);

    // Blank pin reason must fail with InvalidPinReason.
    let err = store.pin_content(&cid, "   ").unwrap_err();
    assert!(matches!(err, BlobObjectStoreError::InvalidPinReason));

    // Valid pin appears in reachable_content_ids and survives reopen.
    store.pin_content(&cid, "batch78-retention-pin").unwrap();
    let reachable = store.reachable_content_ids().unwrap();
    assert!(reachable.contains(&[0x42u8; 32]));
    drop(store);

    let reopened = BlobObjectStore::open(&db_path).unwrap();
    assert!(
        reopened
            .reachable_content_ids()
            .unwrap()
            .contains(&[0x42u8; 32])
    );

    // Unpinning removes the content ID from reachable set.
    reopened
        .unpin_content(&cid, "batch78-retention-pin")
        .unwrap();
    assert!(
        !reopened
            .reachable_content_ids()
            .unwrap()
            .contains(&[0x42u8; 32])
    );
}

#[test]
fn put_outcome_value_semantics() {
    let a = PutBlobOutcome {
        metadata: PutOutcome::Inserted,
        newly_stored_bytes: true,
    };
    let b = PutBlobOutcome {
        metadata: PutOutcome::AlreadyPresent,
        newly_stored_bytes: false,
    };
    assert_ne!(a, b);
    assert_eq!(a.metadata, PutOutcome::Inserted);
    assert!(a.newly_stored_bytes);
    assert_eq!(b.metadata, PutOutcome::AlreadyPresent);
    assert!(!b.newly_stored_bytes);
}

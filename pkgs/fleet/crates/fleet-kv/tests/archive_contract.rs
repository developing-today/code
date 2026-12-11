#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::archive::{
    ArchiveError, ArchivedKey, ArchivedState, BLOB_RESTORE_PENDING, CHECKPOINT_TARGET_MS,
    Checkpoint, PROTECTION_UNAVAILABLE,
};

#[test]
fn archive_constants_checkpoint_counts_and_errors() {
    assert_eq!(CHECKPOINT_TARGET_MS, 15 * 60 * 1000);
    assert_eq!(
        PROTECTION_UNAVAILABLE,
        "protection_unavailable_needs_phase3"
    );
    assert_eq!(BLOB_RESTORE_PENDING, "archive_blob_restore_needs_read_door");

    let cp = Checkpoint {
        keys: vec![
            ArchivedKey {
                namespace: "ns".to_owned(),
                key: "k1".to_owned(),
                version: 1,
                state: ArchivedState::Live(b"val".to_vec()),
                blob_scope_id: None,
                blob_registry_id: None,
            },
            ArchivedKey {
                namespace: "ns".to_owned(),
                key: "k2".to_owned(),
                version: 2,
                state: ArchivedState::Unprotected,
                blob_scope_id: None,
                blob_registry_id: None,
            },
        ],
        at_ms: 1_700_000_000_000,
    };

    assert_eq!(cp.archived(), 1);
    assert_eq!(cp.unprotected().count(), 1);
    assert_eq!(cp.blobs().count(), 0);
    assert!(!cp.protection_gap().is_empty());

    let err = ArchiveError::Malformed("bad payload");
    assert!(!err.code().is_empty());
    assert!(!err.is_unavailable());
    assert!(err.to_string().contains("bad payload"));
}

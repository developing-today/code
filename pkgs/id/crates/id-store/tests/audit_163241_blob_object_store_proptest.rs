#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::blob_object_store`]:
//! metadata-only vs payload-backed `put_*` idempotence, verified-bytes
//! round-trips, content-pin protection against `delete_unpinned_blob`,
//! and lineage `versions_of` / `heads_of` tracking.
//!
//! Producer batch `163241` (Refs #4405, #20785).

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::{
    BLOB_STORE_SCHEMA_VERSION, BlobObjectStore, BlobObjectStoreError, PutOutcome,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_signed(logical: u8, bytes: &[u8], key_seed: u8) -> OpenedBlobObject {
    let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([1_u8; 32]),
        "test",
        "alice",
        &signing_key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn put_with_bytes_is_idempotent_and_round_trips_verified_payload(
        logical in 1_u8..200_u8,
        key_seed in 1_u8..200_u8,
        payload in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        prop_assert_eq!(BLOB_STORE_SCHEMA_VERSION, 1);
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let opened = make_signed(logical, &payload, key_seed);

        let first = store.put_with_bytes(&opened, &payload).unwrap();
        prop_assert_eq!(first.metadata, PutOutcome::Inserted);
        prop_assert!(first.newly_stored_bytes);
        prop_assert!(store.has_object(&opened.id).unwrap());
        prop_assert!(store.has_payload(&opened.blob.content_id).unwrap());

        // Second identical insert is idempotent.
        let second = store.put_with_bytes(&opened, &payload).unwrap();
        prop_assert_eq!(second.metadata, PutOutcome::AlreadyPresent);
        prop_assert!(!second.newly_stored_bytes);

        // Verified bytes match input exactly.
        let fetched = store.get_verified_bytes(&opened.blob.content_id).unwrap();
        prop_assert_eq!(fetched, Some(payload));
        prop_assert!(store.get_object(&opened.id).unwrap().is_some());
    }

    #[test]
    fn pinned_content_cannot_be_deleted_until_unpinned(
        logical in 1_u8..200_u8,
        key_seed in 1_u8..200_u8,
        payload in prop::collection::vec(any::<u8>(), 1..256),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let opened = make_signed(logical, &payload, key_seed);

        store.put_with_bytes(&opened, &payload).unwrap();
        let cid = opened.blob.content_id;

        store.pin_content(&cid, "pin-1").unwrap();
        prop_assert_eq!(store.list_pins_for_content(&cid).unwrap().len(), 1);

        // Deletion must be refused while pinned. The blob-deletion
        // refusal is `BlobPinned` (blob_object_store.rs
        // `delete_unpinned_blob` docs and `ensure_blob_unpinned_in_txn`);
        // `ContentPinned` is the refusal for orphan-payload deletion.
        let err = store.delete_unpinned_blob(&opened.id).unwrap_err();
        prop_assert!(matches!(err, BlobObjectStoreError::BlobPinned { .. }), "expected BlobPinned");
        prop_assert!(store.has_object(&opened.id).unwrap());
        prop_assert!(store.has_payload(&cid).unwrap());

        // Unpinning allows clean deletion of both object and unreferenced payload.
        prop_assert!(store.unpin_content(&cid, "pin-1").unwrap());
        let outcome = store.delete_unpinned_blob(&opened.id).unwrap();
        prop_assert!(outcome.object_removed);
        prop_assert!(outcome.payload_removed);
        prop_assert!(!store.has_object(&opened.id).unwrap());
        prop_assert!(!store.has_payload(&cid).unwrap());
    }

    #[test]
    fn metadata_only_lineage_tracks_single_head_without_payload(
        logical in 1_u8..200_u8,
        key_seed in 1_u8..200_u8,
        p1 in prop::collection::vec(any::<u8>(), 1..64),
        p2 in prop::collection::vec(any::<u8>(), 65..128),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let v1 = make_signed(logical, &p1, key_seed);
        let v2 = make_signed(logical, &p2, key_seed);

        prop_assert_eq!(store.put_metadata(&v1).unwrap(), PutOutcome::Inserted);
        prop_assert_eq!(store.put_metadata(&v2).unwrap(), PutOutcome::Inserted);
        store
            .add_lineage(BlobLineageEdge {
                from: v1.id,
                to: v2.id,
                kind: BlobLineageKind::Succeeds,
            })
            .unwrap();

        let lid = LogicalBlobId::new([logical; 32]);
        prop_assert_eq!(store.versions_of(&lid).unwrap().len(), 2);
        prop_assert_eq!(
            store.heads_of(&lid, None).unwrap(),
            HeadView::Single(id_core::graph::term::ObjectRef::Envelope(v2.id))
        );
        prop_assert_eq!(store.get_verified_bytes(&v2.blob.content_id).unwrap(), None);
    }
}

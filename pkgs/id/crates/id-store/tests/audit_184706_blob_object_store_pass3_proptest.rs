//! Pass-3 property-based audit tests for `id_store::blob_object_store`.
//!
//! Covers `put_with_bytes` idempotence and BLAKE3-verified round-trips,
//! metadata-only `Succeeds` lineage head traversal, `pin_content` /
//! `unpin_content` deletion gating and reserved `migration:` prefix rejection,
//! mismatched-payload fail-closed rejection, and reachability accounting.
//!
//! Refs #4405.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError, PutOutcome};
use proptest::prelude::*;

fn make_signed(logical: u8, bytes: &[u8], key_byte: u8) -> OpenedBlobObject {
    let signing_key = SigningKey::from_bytes(&[key_byte; 32]);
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
        "audit",
        "alice",
        &signing_key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    /// `put_with_bytes` is idempotent on replay and `get_verified_bytes` /
    /// `get_object` return exact payload bytes and envelope identity.
    #[test]
    fn put_with_bytes_idempotence_and_verified_roundtrip(
        logical in any::<u8>(),
        key_byte in 1_u8..250_u8,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let signed = make_signed(logical, &payload, key_byte);

        let first = store.put_with_bytes(&signed, &payload).unwrap();
        let second = store.put_with_bytes(&signed, &payload).unwrap();
        prop_assert_eq!(first.metadata, PutOutcome::Inserted);
        prop_assert!(first.newly_stored_bytes);
        prop_assert_eq!(second.metadata, PutOutcome::AlreadyPresent);
        prop_assert!(!second.newly_stored_bytes);

        prop_assert!(store.has_object(&signed.id).unwrap());
        prop_assert!(store.has_payload(&signed.blob.content_id).unwrap());
        prop_assert_eq!(store.get_verified_bytes(&signed.blob.content_id).unwrap(), Some(payload));
        prop_assert_eq!(store.get_object(&signed.id).unwrap().unwrap().id, signed.id);
    }

    /// Metadata-only ingestion stores envelopes without payloads and chains
    /// `BlobLineageKind::Succeeds` edges so `heads_of` points strictly to the tip.
    #[test]
    fn metadata_only_lineage_tracks_versions_and_single_head(
        logical in any::<u8>(),
        key_byte in 1_u8..250_u8,
        p1 in prop::collection::vec(any::<u8>(), 1..32),
        p2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(p1 != p2);
        let dir = tempfile::tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("meta.redb")).unwrap();

        let v1 = make_signed(logical, &p1, key_byte);
        let v2 = make_signed(logical, &p2, key_byte);

        prop_assert_eq!(store.put_metadata(&v1).unwrap(), PutOutcome::Inserted);
        prop_assert_eq!(store.put_metadata(&v1).unwrap(), PutOutcome::AlreadyPresent);
        prop_assert_eq!(store.put_metadata(&v2).unwrap(), PutOutcome::Inserted);
        prop_assert!(!store.has_payload(&v1.blob.content_id).unwrap());

        store
            .add_lineage(BlobLineageEdge {
                from: v1.id,
                to: v2.id,
                kind: BlobLineageKind::Succeeds,
            })
            .unwrap();

        let logical_id = LogicalBlobId::new([logical; 32]);
        prop_assert_eq!(store.versions_of(&logical_id).unwrap().len(), 2);
        prop_assert_eq!(
            store.heads_of(&logical_id, None).unwrap(),
            HeadView::Single(id_core::graph::term::ObjectRef::Envelope(v2.id))
        );
        prop_assert_eq!(store.succeeds_edges().unwrap().len(), 1);
    }

    /// `pin_content` rejects blank or `migration:`-prefixed reasons, blocks
    /// `delete_unpinned_blob` while pinned, and permits deletion once unpinned.
    #[test]
    fn pin_and_unpin_gate_deletion_and_reject_reserved_reasons(
        logical in any::<u8>(),
        key_byte in 1_u8..250_u8,
        reason in "[a-z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("pins.redb")).unwrap();
        let signed = make_signed(logical, &payload, key_byte);
        store.put_with_bytes(&signed, &payload).unwrap();

        // Blank and reserved `migration:` reasons are rejected.
        prop_assert!(matches!(
            store.pin_content(&signed.blob.content_id, "   "),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        let migration_reason = format!("migration:{reason}");
        prop_assert!(matches!(
            store.pin_content(&signed.blob.content_id, &migration_reason),
            Err(BlobObjectStoreError::InvalidPinReason)
        ), "expected InvalidPinReason");

        let safe_reason = format!("audit-{reason}");
        store.pin_content(&signed.blob.content_id, &safe_reason).unwrap();
        prop_assert!(store.delete_unpinned_blob(&signed.id).is_err());

        let removed = store.unpin_content(&signed.blob.content_id, &safe_reason).unwrap();
        prop_assert!(removed);
        store.delete_unpinned_blob(&signed.id).unwrap();
        prop_assert!(!store.has_object(&signed.id).unwrap());
    }

    /// `put_with_bytes` fails closed when payload bytes do not match the signed
    /// `content_id` or `byte_len`, leaving zero persisted state.
    #[test]
    fn put_with_bytes_rejects_mismatched_payload_without_persisting(
        logical in any::<u8>(),
        key_byte in 1_u8..250_u8,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("bad.redb")).unwrap();
        let signed = make_signed(logical, &payload, key_byte);

        let mut tampered = payload;
        tampered[0] ^= 0xFF;
        prop_assert!(store.put_with_bytes(&signed, &tampered).is_err());
        prop_assert!(!store.has_object(&signed.id).unwrap());
        prop_assert!(!store.has_payload(&signed.blob.content_id).unwrap());
    }

    /// `list_objects` and `reachable_content_ids` accurately account for every
    /// distinct inserted blob object.
    #[test]
    fn reachable_content_ids_covers_all_inserted_blobs(
        key_byte in 1_u8..250_u8,
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..=4),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("reach.redb")).unwrap();

        let mut inserted = Vec::new();
        for (idx, payload) in payloads.iter().enumerate() {
            let signed = make_signed(idx as u8, payload, key_byte);
            store.put_with_bytes(&signed, payload).unwrap();
            inserted.push(signed);
        }

        prop_assert_eq!(store.list_objects().unwrap().len(), inserted.len());
        let reachable = store.reachable_content_ids().unwrap();
        for signed in &inserted {
            prop_assert!(reachable.contains(signed.blob.content_id.digest()));
        }
    }
}

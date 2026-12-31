//! Property-based tests for [`id_store::blob_object_store`]:
//! shared-payload deduplication and reference-counted deletion, pin-reason
//! validation boundaries and GC reachability export, fail-closed non-BLAKE3
//! hash profile rejection, touching lineage-edge cleanup on delete,
//! [`BlobGcStorage`] inventory/pin/barrier deletion invariants, and
//! tampered-payload rejection atomicity.
//!
//! Producer batch `id-store-audit-blob-object-store-20261227-194633-v1`
//! (Refs #4405, #20785).

use std::collections::BTreeSet;
use std::fmt::Display;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError, PutOutcome};
use id_store::graph_gc::{BlobGcStorage, BlobObjectId, PinHoldReason};
use proptest::prelude::*;
use tempfile::tempdir;

fn fail_err<E: Display>(context: &str, err: E) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn make_signed(logical: u8, bytes: &[u8], key_seed: u8) -> Result<OpenedBlobObject, TestCaseError> {
    let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
    let byte_len =
        u64::try_from(bytes.len()).map_err(|err| fail_err("payload length overflow", err))?;
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len,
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
    .map_err(|err| fail_err("sign blob object", err))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn shared_payload_dedup_and_deletion_retains_bytes_until_last_ref_removed(
        logical_a in 1_u8..100_u8,
        logical_b in 101_u8..200_u8,
        key_seed in 1_u8..200_u8,
        payload in prop::collection::vec(any::<u8>(), 1..256),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;

        let blob_a = make_signed(logical_a, &payload, key_seed)?;
        let blob_b = make_signed(logical_b, &payload, key_seed)?;
        prop_assert_ne!(blob_a.id, blob_b.id);
        prop_assert_eq!(blob_a.blob.content_id, blob_b.blob.content_id);

        let cid = blob_a.blob.content_id;
        let expected_len =
            u64::try_from(payload.len()).map_err(|err| fail_err("payload len", err))?;

        let put_a = store
            .put_with_bytes(&blob_a, &payload)
            .map_err(|err| fail_err("put blob_a", err))?;
        prop_assert_eq!(put_a.metadata, PutOutcome::Inserted);
        prop_assert!(put_a.newly_stored_bytes);

        let put_b = store
            .put_with_bytes(&blob_b, &payload)
            .map_err(|err| fail_err("put blob_b", err))?;
        prop_assert_eq!(put_b.metadata, PutOutcome::Inserted);
        prop_assert!(!put_b.newly_stored_bytes);

        let payload_entries = store
            .list_payload_entries()
            .map_err(|err| fail_err("list_payload_entries", err))?;
        prop_assert_eq!(payload_entries, vec![(cid, expected_len)]);

        let objects = store
            .list_objects()
            .map_err(|err| fail_err("list_objects", err))?;
        prop_assert_eq!(objects.len(), 2);
        prop_assert!(objects.iter().all(|entry| entry.has_payload));

        // Deleting the first referrer must retain the shared payload bytes.
        let del_a = store
            .delete_unpinned_blob(&blob_a.id)
            .map_err(|err| fail_err("delete blob_a", err))?;
        prop_assert!(del_a.object_removed);
        prop_assert!(!del_a.payload_removed);
        prop_assert_eq!(del_a.reclaimed_payload_bytes, 0);
        prop_assert_eq!(del_a.lineage_edges_removed, 0);
        prop_assert!(
            store
                .has_payload(&cid)
                .map_err(|err| fail_err("has_payload after del_a", err))?
        );
        prop_assert_eq!(
            store
                .get_verified_bytes(&cid)
                .map_err(|err| fail_err("get_verified_bytes after del_a", err))?,
            Some(payload)
        );
        let roots_after_a = store
            .reachable_content_ids()
            .map_err(|err| fail_err("reachable_content_ids after del_a", err))?;
        prop_assert!(roots_after_a.contains(cid.digest()));

        // Deleting the final referrer reclaims the payload bytes.
        let del_b = store
            .delete_unpinned_blob(&blob_b.id)
            .map_err(|err| fail_err("delete blob_b", err))?;
        prop_assert!(del_b.object_removed);
        prop_assert!(del_b.payload_removed);
        prop_assert_eq!(del_b.reclaimed_payload_bytes, expected_len);
        prop_assert!(
            !store
                .has_payload(&cid)
                .map_err(|err| fail_err("has_payload after del_b", err))?
        );
        prop_assert_eq!(
            store
                .get_verified_bytes(&cid)
                .map_err(|err| fail_err("get_verified_bytes after del_b", err))?,
            None
        );
        let roots_after_b = store
            .reachable_content_ids()
            .map_err(|err| fail_err("reachable_content_ids after del_b", err))?;
        prop_assert!(roots_after_b.is_empty());

        // Re-deleting an absent blob is a clean no-op.
        let del_again = store
            .delete_unpinned_blob(&blob_b.id)
            .map_err(|err| fail_err("re-delete blob_b", err))?;
        prop_assert!(!del_again.object_removed);
        prop_assert!(!del_again.payload_removed);
        prop_assert_eq!(del_again.reclaimed_payload_bytes, 0);
    }

    #[test]
    fn pin_reason_validation_boundaries_and_gc_reachability(
        digest in prop::array::uniform32(any::<u8>()),
        extra_len in 1_usize..32_usize,
        suffix in "[a-z0-9_-]{1,16}",
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;
        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);

        // Blank, whitespace-only, >256-byte, and reserved `migration:` reasons must fail.
        for bad in ["", "   ", "\t\n"] {
            let err = store.pin_content(&cid, bad);
            prop_assert!(matches!(err, Err(BlobObjectStoreError::InvalidPinReason)));
        }
        let too_long = "p".repeat(256 + extra_len);
        prop_assert!(matches!(
            store.pin_content(&cid, &too_long),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        let reserved = format!("migration:{suffix}");
        prop_assert!(matches!(
            store.pin_content(&cid, &reserved),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        prop_assert!(matches!(
            store.unpin_content(&cid, &reserved),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        // Exact 256-byte reason is admitted and exported to both reachability and GC pins.
        let max_valid = "x".repeat(256);
        store
            .pin_content(&cid, &max_valid)
            .map_err(|err| fail_err("pin max_valid", err))?;

        let pins = store
            .list_pins()
            .map_err(|err| fail_err("list_pins", err))?;
        prop_assert_eq!(pins.len(), 1);
        prop_assert_eq!(pins[0].content_id, cid);
        prop_assert_eq!(pins[0].reason.as_str(), max_valid.as_str());

        let roots = store
            .reachable_content_ids()
            .map_err(|err| fail_err("reachable_content_ids", err))?;
        prop_assert!(roots.contains(&digest));

        let gc_pinned = store
            .gc_pinned_contents()
            .map_err(|err| fail_err("gc_pinned_contents", err))?;
        prop_assert!(gc_pinned.contains(&digest));

        // Orphan payload deletion must fail closed while content is pinned.
        let orphan_err = store.delete_unpinned_orphan_payload(&cid);
        prop_assert!(matches!(
            orphan_err,
            Err(BlobObjectStoreError::ContentPinned { .. })
        ), "expected Err");

        // Unpinning succeeds once, then returns false on repeat.
        prop_assert!(
            store
                .unpin_content(&cid, &max_valid)
                .map_err(|err| fail_err("unpin max_valid", err))?
        );
        prop_assert!(
            !store
                .unpin_content(&cid, &max_valid)
                .map_err(|err| fail_err("repeat unpin max_valid", err))?
        );
        prop_assert!(
            store
                .reachable_content_ids()
                .map_err(|err| fail_err("reachable_content_ids after unpin", err))?
                .is_empty()
        );
    }

    #[test]
    fn non_blake3_hash_profile_rejected_across_content_and_object_queries(
        digest in prop::array::uniform32(any::<u8>()),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;

        let bad_cid = ContentId::new(HashProfile::AtlasChunkSha256Utf8, digest);
        let bad_eid = EnvelopeId::from_content_id(bad_cid);

        prop_assert!(matches!(
            store.get_verified_bytes(&bad_cid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.has_payload(&bad_cid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.pin_content(&bad_cid, "lease-1"),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.unpin_content(&bad_cid, "lease-1"),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.list_pins_for_content(&bad_cid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.delete_unpinned_orphan_payload(&bad_cid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.has_object(&bad_eid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
        prop_assert!(matches!(
            store.delete_unpinned_blob(&bad_eid),
            Err(BlobObjectStoreError::Blob(
                BlobObjectError::UnsupportedHashProfile(HashProfile::AtlasChunkSha256Utf8)
            ))
        ));
    }

    #[test]
    fn delete_unpinned_blob_cleans_up_touching_lineage_edges_and_preserves_untouched(
        logical_main in 1_u8..100_u8,
        logical_other in 101_u8..200_u8,
        key_seed in 1_u8..200_u8,
        seed_byte in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;

        let v1 = make_signed(logical_main, &[seed_byte, 1], key_seed)?;
        let v2 = make_signed(logical_main, &[seed_byte, 2, 2], key_seed)?;
        let v3 = make_signed(logical_main, &[seed_byte, 3, 3, 3], key_seed)?;
        let u1 = make_signed(logical_other, &[seed_byte, 4, 4, 4, 4], key_seed)?;
        let u2 = make_signed(logical_other, &[seed_byte, 5, 5, 5, 5, 5], key_seed)?;

        for blob in [&v1, &v2, &v3, &u1, &u2] {
            let _ = store
                .put_metadata(blob)
                .map_err(|err| fail_err("put_metadata", err))?;
        }

        let edge_12 = BlobLineageEdge {
            from: v1.id,
            to: v2.id,
            kind: BlobLineageKind::Succeeds,
        };
        let edge_23 = BlobLineageEdge {
            from: v2.id,
            to: v3.id,
            kind: BlobLineageKind::Succeeds,
        };
        let edge_other = BlobLineageEdge {
            from: u1.id,
            to: u2.id,
            kind: BlobLineageKind::Succeeds,
        };

        for edge in [edge_12, edge_23, edge_other.clone()] {
            store
                .add_lineage(edge)
                .map_err(|err| fail_err("add_lineage", err))?;
        }

        prop_assert_eq!(
            store
                .succeeds_edges()
                .map_err(|err| fail_err("succeeds_edges before delete", err))?
                .len(),
            3
        );

        // Deleting v2 must remove both touching edges (v1->v2 and v2->v3)
        // while preserving the unrelated edge (u1->u2).
        let outcome = store
            .delete_unpinned_blob(&v2.id)
            .map_err(|err| fail_err("delete v2", err))?;
        prop_assert!(outcome.object_removed);
        prop_assert_eq!(outcome.lineage_edges_removed, 2);

        let remaining = store
            .succeeds_edges()
            .map_err(|err| fail_err("succeeds_edges after delete", err))?;
        prop_assert_eq!(remaining, vec![edge_other]);

        let versions = store
            .versions_of(&LogicalBlobId::new([logical_main; 32]))
            .map_err(|err| fail_err("versions_of after delete", err))?;
        prop_assert_eq!(versions.len(), 2);
        prop_assert!(!versions.contains(&v2.id));
    }

    #[test]
    fn gc_storage_inventory_pins_and_barrier_protected_delete_invariants(
        logical_a in 1_u8..100_u8,
        logical_b in 101_u8..200_u8,
        key_seed in 1_u8..200_u8,
        p1 in prop::collection::vec(any::<u8>(), 1..64),
        p2 in prop::collection::vec(any::<u8>(), 65..128),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;

        let b1 = make_signed(logical_a, &p1, key_seed)?;
        let b2 = make_signed(logical_b, &p2, key_seed)?;

        let _ = store
            .put_with_bytes(&b1, &p1)
            .map_err(|err| fail_err("put b1", err))?;
        let _ = store
            .put_with_bytes(&b2, &p2)
            .map_err(|err| fail_err("put b2", err))?;
        store
            .pin_content(&b1.blob.content_id, "retention-lease")
            .map_err(|err| fail_err("pin b1", err))?;

        let b1_gc_id = BlobObjectId::from_bytes(*b1.id.content_id().digest());
        let b2_gc_id = BlobObjectId::from_bytes(*b2.id.content_id().digest());

        let inventory = store
            .gc_inventory()
            .map_err(|err| fail_err("gc_inventory", err))?;
        prop_assert_eq!(inventory.len(), 2);
        prop_assert!(inventory.iter().all(|entry| entry.has_payload));

        let gc_pins = store
            .gc_store_pins()
            .map_err(|err| fail_err("gc_store_pins", err))?;
        prop_assert!(gc_pins.iter().any(|pin| {
            pin.blob_id == b1_gc_id
                && pin.reason == PinHoldReason::ExplicitPin
                && pin.holder == "retention-lease"
        }), "expected the asserted condition to hold");
        prop_assert!(!gc_pins.iter().any(|pin| pin.blob_id == b2_gc_id));

        // Barrier-protected blob must fail closed without mutating storage.
        let mut protected = BTreeSet::new();
        protected.insert(b2_gc_id);
        let barrier_err = store.gc_delete_blobs(&[b2_gc_id], &protected, &BTreeSet::new());
        prop_assert!(matches!(
            barrier_err,
            Err(BlobObjectStoreError::BlobPinned { .. })
        ), "expected Err");
        prop_assert!(
            store
                .has_object(&b2.id)
                .map_err(|err| fail_err("has_object b2 after barrier refusal", err))?
        );

        // Duplicate collectible IDs are deduplicated and reclaim payload bytes exactly once.
        let expected_p2_len =
            u64::try_from(p2.len()).map_err(|err| fail_err("p2 len", err))?;
        let deletion = store
            .gc_delete_blobs(&[b2_gc_id, b2_gc_id], &BTreeSet::new(), &BTreeSet::new())
            .map_err(|err| fail_err("gc_delete_blobs", err))?;
        prop_assert_eq!(deletion.collected_blobs, vec![b2_gc_id]);
        prop_assert_eq!(deletion.payloads_deleted, 1);
        prop_assert_eq!(deletion.bytes_collected, expected_p2_len);
        prop_assert!(
            !store
                .has_object(&b2.id)
                .map_err(|err| fail_err("has_object b2 after gc", err))?
        );
        prop_assert!(
            store
                .has_object(&b1.id)
                .map_err(|err| fail_err("has_object b1 after gc", err))?
        );
    }

    #[test]
    fn put_with_bytes_rejects_mismatched_payload_without_mutating_store(
        logical in 1_u8..200_u8,
        key_seed in 1_u8..200_u8,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        extra_byte in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|err| fail_err("open store", err))?;

        let opened = make_signed(logical, &payload, key_seed)?;
        let mut tampered = payload;
        tampered.push(extra_byte);

        let err = store.put_with_bytes(&opened, &tampered);
        prop_assert!(matches!(err, Err(BlobObjectStoreError::Blob(_))));
        prop_assert!(
            !store
                .has_object(&opened.id)
                .map_err(|err| fail_err("has_object after tamper", err))?
        );
        prop_assert!(
            !store
                .has_payload(&opened.blob.content_id)
                .map_err(|err| fail_err("has_payload after tamper", err))?
        );
        prop_assert!(
            store
                .list_objects()
                .map_err(|err| fail_err("list_objects after tamper", err))?
                .is_empty()
        );
    }
}

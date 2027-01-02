//! Pass-5 property-based audit tests for `id_store::blob_object_store` (Refs #4405).
//!
//! Validates:
//! - Verified payload deduplication across distinct logical blobs, idempotent re-puts,
//!   tampered byte rejection (`DigestMismatch`), and reopen durability across restarts.
//! - Metadata-only version chains (`put_metadata` + `add_lineage(Succeeds)`) without
//!   ingesting payload bytes (`get_verified_bytes == Ok(None)`), `versions_of`, and `heads_of`.
//! - Explicit retention pins (`pin_content` / `unpin_content`), invalid and reserved
//!   `migration:` pin reason rejection, `BlobPinned` protection on `delete_unpinned_blob`,
//!   and shared-payload preservation vs. exact byte reclamation on deletion.

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::term::ObjectRef;
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError, PutOutcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_signed(
    logical_bytes: [u8; 32],
    payload: &[u8],
    signing_key: &SigningKey,
) -> Result<OpenedBlobObject, TestCaseError> {
    let byte_len = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload len overflow: {err}")))?;
    BlobObjectV1 {
        logical_id: LogicalBlobId::new(logical_bytes),
        content_id: raw_content_id(payload),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([7u8; 32]),
        "audit",
        "producer",
        signing_key,
    )
    .map_err(|err| TestCaseError::fail(format!("sign blob object failed: {err:?}")))
}

fn arb_reason() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}".prop_filter("non-reserved pin reason", |s| !s.starts_with("migration:"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn dedup_idempotence_tamper_rejection_and_restart_durability(
        logical_a in any::<[u8; 32]>(),
        logical_b in any::<[u8; 32]>(),
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(logical_a != logical_b);
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("blobs.redb");
        let key = SigningKey::from_bytes(&key_seed);

        let obj_a = make_signed(logical_a, &payload, &key)?;
        let obj_b = make_signed(logical_b, &payload, &key)?;

        {
            let store = BlobObjectStore::open(&path)
                .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

            let first = store.put_with_bytes(&obj_a, &payload)
                .map_err(|err| TestCaseError::fail(format!("put a failed: {err}")))?;
            prop_assert_eq!(first.metadata, PutOutcome::Inserted);
            prop_assert!(first.newly_stored_bytes);

            // Re-putting identical object + bytes is idempotent.
            let repeat = store.put_with_bytes(&obj_a, &payload)
                .map_err(|err| TestCaseError::fail(format!("re-put a failed: {err}")))?;
            prop_assert_eq!(repeat.metadata, PutOutcome::AlreadyPresent);
            prop_assert!(!repeat.newly_stored_bytes);

            // Second logical blob with identical bytes deduplicates payload storage.
            let second = store.put_with_bytes(&obj_b, &payload)
                .map_err(|err| TestCaseError::fail(format!("put b failed: {err}")))?;
            prop_assert_eq!(second.metadata, PutOutcome::Inserted);
            prop_assert!(!second.newly_stored_bytes);

            // Tampered payload rejected with DigestMismatch.
            let mut tampered = payload.clone();
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0xff;
            prop_assert!(matches!(
                store.put_with_bytes(&obj_a, &tampered),
                Err(BlobObjectStoreError::Blob(BlobObjectError::DigestMismatch))
            ));

            prop_assert_eq!(
                store.list_payload_entries()
                    .map_err(|err| TestCaseError::fail(format!("list_payload_entries failed: {err}")))?
                    .len(),
                1
            );
        }

        // Reopen from disk and verify full durability.
        let reopened = BlobObjectStore::open(&path)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert_eq!(
            reopened.get_object(&obj_a.id)
                .map_err(|err| TestCaseError::fail(format!("get_object a failed: {err}")))?,
            Some(obj_a.clone())
        );
        prop_assert_eq!(
            reopened.get_object(&obj_b.id)
                .map_err(|err| TestCaseError::fail(format!("get_object b failed: {err}")))?,
            Some(obj_b)
        );
        prop_assert_eq!(
            reopened.get_verified_bytes(&obj_a.blob.content_id)
                .map_err(|err| TestCaseError::fail(format!("get_verified_bytes failed: {err}")))?,
            Some(payload)
        );
    }

    #[test]
    fn metadata_only_version_chain_tracks_head_without_ingesting_bytes(
        logical_bytes in any::<[u8; 32]>(),
        key_seed in any::<[u8; 32]>(),
        p1 in prop::collection::vec(any::<u8>(), 1..64),
        p2 in prop::collection::vec(any::<u8>(), 1..64),
        p3 in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(p1 != p2 && p2 != p3 && p1 != p3);
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let store = BlobObjectStore::open(dir.path().join("meta.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        let key = SigningKey::from_bytes(&key_seed);

        let v1 = make_signed(logical_bytes, &p1, &key)?;
        let v2 = make_signed(logical_bytes, &p2, &key)?;
        let v3 = make_signed(logical_bytes, &p3, &key)?;

        for obj in [&v1, &v2, &v3] {
            prop_assert_eq!(
                store.put_metadata(obj)
                    .map_err(|err| TestCaseError::fail(format!("put_metadata failed: {err}")))?,
                PutOutcome::Inserted
            );
            prop_assert_eq!(
                store.get_verified_bytes(&obj.blob.content_id)
                    .map_err(|err| TestCaseError::fail(format!("get_verified_bytes failed: {err}")))?,
                None
            );
        }

        store.add_lineage(BlobLineageEdge {
            from: v1.id,
            to: v2.id,
            kind: BlobLineageKind::Succeeds,
        })
        .map_err(|err| TestCaseError::fail(format!("add_lineage 1->2 failed: {err}")))?;
        store.add_lineage(BlobLineageEdge {
            from: v2.id,
            to: v3.id,
            kind: BlobLineageKind::Succeeds,
        })
        .map_err(|err| TestCaseError::fail(format!("add_lineage 2->3 failed: {err}")))?;

        let lid = LogicalBlobId::new(logical_bytes);
        let versions = store.versions_of(&lid)
            .map_err(|err| TestCaseError::fail(format!("versions_of failed: {err}")))?;
        prop_assert_eq!(versions.len(), 3);
        prop_assert_eq!(
            store.heads_of(&lid, None)
                .map_err(|err| TestCaseError::fail(format!("heads_of failed: {err}")))?,
            HeadView::Single(ObjectRef::Envelope(v3.id))
        );
    }

    #[test]
    fn pins_protect_deletion_and_shared_payload_reclaims_only_on_last_ref(
        logical_a in any::<[u8; 32]>(),
        logical_b in any::<[u8; 32]>(),
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        reason in arb_reason(),
    ) {
        prop_assume!(logical_a != logical_b);
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let store = BlobObjectStore::open(dir.path().join("pins.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        let key = SigningKey::from_bytes(&key_seed);

        let obj_a = make_signed(logical_a, &payload, &key)?;
        let obj_b = make_signed(logical_b, &payload, &key)?;
        let cid = obj_a.blob.content_id;

        // Invalid pin reasons rejected.
        prop_assert!(matches!(
            store.pin_content(&cid, ""),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        prop_assert!(matches!(
            store.pin_content(&cid, "   "),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        prop_assert!(matches!(
            store.pin_content(&cid, "migration:reserved"),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        store.put_with_bytes(&obj_a, &payload)
            .map_err(|err| TestCaseError::fail(format!("put a failed: {err}")))?;
        store.put_with_bytes(&obj_b, &payload)
            .map_err(|err| TestCaseError::fail(format!("put b failed: {err}")))?;

        store.pin_content(&cid, &reason)
            .map_err(|err| TestCaseError::fail(format!("pin_content failed: {err}")))?;

        // Active pin blocks deletion of either blob referencing cid.
        let delete_pinned = matches!(
            store.delete_unpinned_blob(&obj_a.id),
            Err(BlobObjectStoreError::BlobPinned { .. })
        );
        prop_assert!(delete_pinned);

        let unpinned = store
            .unpin_content(&cid, &reason)
            .map_err(|err| TestCaseError::fail(format!("unpin_content failed: {err}")))?;
        prop_assert!(unpinned);

        // Deleting obj_a leaves payload intact because obj_b still references cid.
        let del_a = store.delete_unpinned_blob(&obj_a.id)
            .map_err(|err| TestCaseError::fail(format!("delete a failed: {err}")))?;
        prop_assert!(del_a.object_removed);
        prop_assert!(!del_a.payload_removed);
        prop_assert_eq!(del_a.reclaimed_payload_bytes, 0);
        let payload_after_a = store
            .has_payload(&cid)
            .map_err(|err| TestCaseError::fail(format!("has_payload after a failed: {err}")))?;
        prop_assert!(payload_after_a);

        // Deleting obj_b reclaims the exact payload byte count.
        let expected_bytes = u64::try_from(payload.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        let del_b = store.delete_unpinned_blob(&obj_b.id)
            .map_err(|err| TestCaseError::fail(format!("delete b failed: {err}")))?;
        prop_assert!(del_b.object_removed);
        prop_assert!(del_b.payload_removed);
        prop_assert_eq!(del_b.reclaimed_payload_bytes, expected_bytes);
        let payload_after_b = store
            .has_payload(&cid)
            .map_err(|err| TestCaseError::fail(format!("has_payload after b failed: {err}")))?;
        prop_assert!(!payload_after_b);
    }
}

//! Property-based audit suite for [`id_store::blob_object_store`].
//!
//! Covers metadata idempotence and persistence across reopen, verified payload
//! deduplication and tamper rejection, retention pin validation boundaries and
//! reachability export, sibling refcount preservation on delete, `id/succeeds`
//! chain head computation and lineage cleanup, hash-profile fail-closed checks,
//! and GC sweep/delete atomicity invariants.

use std::collections::BTreeSet;
use std::fmt::Display;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::term::ObjectRef;
use id_core::graph::version::HeadView;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError, PutOutcome};
use id_store::graph_gc::{BlobGcStorage, BlobObjectId, PartitionGcBarrier, PinHoldReason};
use proptest::prelude::*;
use tempfile::tempdir;

fn fail_err<E: Display>(context: &str, err: E) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn len_u64(bytes: &[u8]) -> Result<u64, TestCaseError> {
    u64::try_from(bytes.len()).map_err(|err| fail_err("payload length u64 conversion", err))
}

fn make_signed_blob(
    logical_byte: u8,
    bytes: &[u8],
    media_type: &str,
    key_seed: u8,
) -> Result<OpenedBlobObject, TestCaseError> {
    let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
    let byte_len = len_u64(bytes)?;
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical_byte; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len,
        media_type: media_type.to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([1u8; 32]),
        "audit",
        "proptest",
        &signing_key,
    )
    .map_err(|err| fail_err("sign blob object", err))
}

fn open_temp_store() -> Result<(tempfile::TempDir, BlobObjectStore), TestCaseError> {
    let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
    let path = dir.path().join("blob_audit.redb");
    let store = BlobObjectStore::open(&path).map_err(|err| fail_err("open store", err))?;
    Ok((dir, store))
}

fn valid_pin_reason_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,48}".prop_filter("must not start with reserved migration: prefix", |s| {
        !s.starts_with("migration:")
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_put_metadata_idempotent_and_persists_across_reopen(
        logical_byte in any::<u8>(),
        key_seed in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let path = dir.path().join("meta_roundtrip.redb");
        let obj = make_signed_blob(logical_byte, &payload, "application/octet-stream", key_seed)?;
        let expected_len = len_u64(&payload)?;

        {
            let store = BlobObjectStore::open(&path).map_err(|err| fail_err("open store", err))?;
            let first = store.put_metadata(&obj).map_err(|err| fail_err("put_metadata first", err))?;
            let second = store.put_metadata(&obj).map_err(|err| fail_err("put_metadata second", err))?;
            prop_assert_eq!(first, PutOutcome::Inserted);
            prop_assert_eq!(second, PutOutcome::AlreadyPresent);

            prop_assert!(store.has_object(&obj.id).map_err(|err| fail_err("has_object", err))?);
            prop_assert!(!store.has_payload(&obj.blob.content_id).map_err(|err| fail_err("has_payload", err))?);
            prop_assert_eq!(
                store.get_verified_bytes(&obj.blob.content_id).map_err(|err| fail_err("get_verified_bytes", err))?,
                None
            );

            let listed = store.list_objects().map_err(|err| fail_err("list_objects", err))?;
            prop_assert_eq!(listed.len(), 1);
            if let Some(entry) = listed.first() {
                prop_assert_eq!(entry.envelope_id, obj.id);
                prop_assert_eq!(entry.logical_id, obj.blob.logical_id);
                prop_assert_eq!(entry.content_id, obj.blob.content_id);
                prop_assert_eq!(entry.byte_len, expected_len);
                prop_assert!(!entry.has_payload);
            }

            let versions = store
                .versions_of(&obj.blob.logical_id)
                .map_err(|err| fail_err("versions_of", err))?;
            prop_assert_eq!(versions, vec![obj.id]);

            let roots = store
                .reachable_content_ids()
                .map_err(|err| fail_err("reachable_content_ids", err))?;
            prop_assert!(roots.contains(obj.blob.content_id.digest()));
        }

        let reopened = BlobObjectStore::open(&path).map_err(|err| fail_err("reopen store", err))?;
        let fetched = reopened
            .get_object(&obj.id)
            .map_err(|err| fail_err("get_object after reopen", err))?;
        prop_assert_eq!(fetched, Some(obj));
    }

    #[test]
    fn prop_put_with_bytes_deduplicates_and_rejects_tamper(
        logical_a in 0u8..=127u8,
        delta in 1u8..=127u8,
        key_seed in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let logical_b = logical_a.wrapping_add(delta);
        prop_assume!(logical_a != logical_b);

        let dir = tempdir().map_err(|err| fail_err("create tempdir", err))?;
        let path = dir.path().join("dedup.redb");
        let obj_a = make_signed_blob(logical_a, &payload, "text/plain", key_seed)?;
        let obj_b = make_signed_blob(logical_b, &payload, "text/plain", key_seed)?;
        let expected_len = len_u64(&payload)?;

        {
            let store = BlobObjectStore::open(&path).map_err(|err| fail_err("open store", err))?;
            let out_a = store
                .put_with_bytes(&obj_a, &payload)
                .map_err(|err| fail_err("put_with_bytes a", err))?;
            prop_assert_eq!(out_a.metadata, PutOutcome::Inserted);
            prop_assert!(out_a.newly_stored_bytes);

            let out_b = store
                .put_with_bytes(&obj_b, &payload)
                .map_err(|err| fail_err("put_with_bytes b", err))?;
            prop_assert_eq!(out_b.metadata, PutOutcome::Inserted);
            prop_assert!(!out_b.newly_stored_bytes);

            let out_repeat = store
                .put_with_bytes(&obj_a, &payload)
                .map_err(|err| fail_err("put_with_bytes repeat", err))?;
            prop_assert_eq!(out_repeat.metadata, PutOutcome::AlreadyPresent);
            prop_assert!(!out_repeat.newly_stored_bytes);

            let payload_entries = store
                .list_payload_entries()
                .map_err(|err| fail_err("list_payload_entries", err))?;
            prop_assert_eq!(payload_entries, vec![(obj_a.blob.content_id, expected_len)]);

            let mut tampered = payload.clone();
            let idx = flip_idx.index(tampered.len());
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 0x5Au8;
            }
            let tamper_res = store.put_with_bytes(&obj_a, &tampered);
            prop_assert!(matches!(
                tamper_res,
                Err(BlobObjectStoreError::Blob(BlobObjectError::DigestMismatch))
            ));
        }

        let reopened = BlobObjectStore::open(&path).map_err(|err| fail_err("reopen store", err))?;
        let verified = reopened
            .get_verified_bytes(&obj_a.blob.content_id)
            .map_err(|err| fail_err("get_verified_bytes", err))?;
        prop_assert_eq!(verified, Some(payload));
    }

    #[test]
    fn prop_pin_validation_boundaries_and_reachability_lifecycle(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        reason in valid_pin_reason_strategy(),
        blank_len in 0usize..=16usize,
        oversize_extra in 1usize..=32usize,
    ) {
        let (_dir, store) = open_temp_store()?;
        let cid = raw_content_id(&payload);

        // Blank, >256-byte, and reserved "migration:" reasons must fail closed.
        let blank_reason = " ".repeat(blank_len);
        prop_assert!(matches!(
            store.pin_content(&cid, &blank_reason),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        let oversize_reason = "x".repeat(256usize.saturating_add(oversize_extra));
        prop_assert!(matches!(
            store.pin_content(&cid, &oversize_reason),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        let reserved_reason = format!("migration:{reason}");
        prop_assert!(matches!(
            store.pin_content(&cid, &reserved_reason),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        prop_assert!(matches!(
            store.unpin_content(&cid, &reserved_reason),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        // Valid pin appears in list_pins, list_pins_for_content, and reachable_content_ids.
        store
            .pin_content(&cid, &reason)
            .map_err(|err| fail_err("pin_content", err))?;

        let pins_for = store
            .list_pins_for_content(&cid)
            .map_err(|err| fail_err("list_pins_for_content", err))?;
        prop_assert_eq!(pins_for, vec![reason.clone()]);

        let all_pins = store.list_pins().map_err(|err| fail_err("list_pins", err))?;
        prop_assert_eq!(all_pins.len(), 1);
        if let Some(pin) = all_pins.first() {
            prop_assert_eq!(pin.content_id, cid);
            prop_assert_eq!(pin.reason.as_str(), reason.as_str());
        }

        let roots_pinned = store
            .reachable_content_ids()
            .map_err(|err| fail_err("reachable_content_ids pinned", err))?;
        prop_assert!(roots_pinned.contains(cid.digest()));

        // Pinned orphan content must refuse orphan deletion with ContentPinned.
        prop_assert!(matches!(
            store.delete_unpinned_orphan_payload(&cid),
            Err(BlobObjectStoreError::ContentPinned { content_id, .. }) if content_id == cid
        ), "expected Err");

        // Unpin is exact once, then idempotently false, and removes content from roots.
        let removed_first = store
            .unpin_content(&cid, &reason)
            .map_err(|err| fail_err("unpin_content first", err))?;
        let removed_second = store
            .unpin_content(&cid, &reason)
            .map_err(|err| fail_err("unpin_content second", err))?;
        prop_assert!(removed_first);
        prop_assert!(!removed_second);

        let roots_unpinned = store
            .reachable_content_ids()
            .map_err(|err| fail_err("reachable_content_ids unpinned", err))?;
        prop_assert!(!roots_unpinned.contains(cid.digest()));
    }

    #[test]
    fn prop_delete_unpinned_blob_preserves_shared_payload_until_last_sibling(
        sibling_count in 2usize..=4usize,
        base_logical in 0u8..=200u8,
        key_seed in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 1..=192),
    ) {
        let (_dir, store) = open_temp_store()?;
        let expected_len = len_u64(&payload)?;
        let shared_cid = raw_content_id(&payload);

        let mut objs = Vec::with_capacity(sibling_count);
        for idx in 0..sibling_count {
            let offset = u8::try_from(idx).map_err(|err| fail_err("offset u8", err))?;
            let obj = make_signed_blob(
                base_logical.wrapping_add(offset),
                &payload,
                "application/octet-stream",
                key_seed,
            )?;
            let _ = store
                .put_with_bytes(&obj, &payload)
                .map_err(|err| fail_err("put_with_bytes sibling", err))?;
            objs.push(obj);
        }

        // Delete all siblings except the last: payload must stay alive.
        let last_idx = objs.len().saturating_sub(1);
        for obj in objs.iter().take(last_idx) {
            let del = store
                .delete_unpinned_blob(&obj.id)
                .map_err(|err| fail_err("delete non-final sibling", err))?;
            prop_assert!(del.object_removed);
            prop_assert!(!del.payload_removed);
            prop_assert_eq!(del.reclaimed_payload_bytes, 0);
            prop_assert_eq!(del.lineage_edges_removed, 0);
            prop_assert!(store.has_payload(&shared_cid).map_err(|err| fail_err("has_payload alive", err))?);
        }

        // Delete final sibling: payload must be reclaimed with exact byte count.
        if let Some(last_obj) = objs.last() {
            let del_last = store
                .delete_unpinned_blob(&last_obj.id)
                .map_err(|err| fail_err("delete final sibling", err))?;
            prop_assert!(del_last.object_removed);
            prop_assert!(del_last.payload_removed);
            prop_assert_eq!(del_last.reclaimed_payload_bytes, expected_len);
            prop_assert_eq!(del_last.lineage_edges_removed, 0);
            prop_assert!(!store.has_payload(&shared_cid).map_err(|err| fail_err("has_payload gone", err))?);

            // Second delete on already-removed ID is an idempotent no-op.
            let del_again = store
                .delete_unpinned_blob(&last_obj.id)
                .map_err(|err| fail_err("delete idempotent repeat", err))?;
            prop_assert!(!del_again.object_removed);
            prop_assert!(!del_again.payload_removed);
            prop_assert_eq!(del_again.reclaimed_payload_bytes, 0);
            prop_assert_eq!(del_again.lineage_edges_removed, 0);
        }
    }

    #[test]
    fn prop_succeeds_chain_head_and_lineage_cleanup_on_delete(
        chain_len in 2usize..=5usize,
        logical_byte in any::<u8>(),
        key_seed in any::<u8>(),
        salt in any::<u8>(),
    ) {
        let (_dir, store) = open_temp_store()?;
        let logical_id = LogicalBlobId::new([logical_byte; 32]);

        let mut versions = Vec::with_capacity(chain_len);
        for step in 0..chain_len {
            let step_byte = u8::try_from(step).map_err(|err| fail_err("step u8", err))?;
            let payload = vec![salt, step_byte, salt.wrapping_add(step_byte)];
            let obj = make_signed_blob(logical_byte, &payload, "image/png", key_seed)?;
            let _ = store
                .put_metadata(&obj)
                .map_err(|err| fail_err("put_metadata chain", err))?;
            versions.push(obj);
        }

        for pair in versions.windows(2) {
            if let (Some(prev), Some(next)) = (pair.first(), pair.get(1)) {
                store
                    .add_lineage(BlobLineageEdge {
                        from: prev.id,
                        to: next.id,
                        kind: BlobLineageKind::Succeeds,
                    })
                    .map_err(|err| fail_err("add_lineage succeeds", err))?;
            }
        }

        let listed_versions = store
            .versions_of(&logical_id)
            .map_err(|err| fail_err("versions_of chain", err))?;
        prop_assert_eq!(listed_versions.len(), chain_len);

        let edges = store
            .succeeds_edges()
            .map_err(|err| fail_err("succeeds_edges", err))?;
        prop_assert_eq!(edges.len(), chain_len.saturating_sub(1));

        if let (Some(head_obj), Some(prev_obj)) = (
            versions.last(),
            versions.get(chain_len.saturating_sub(2)),
        ) {
            let head = store
                .heads_of(&logical_id, None)
                .map_err(|err| fail_err("heads_of tip", err))?;
            prop_assert_eq!(head, HeadView::Single(ObjectRef::Envelope(head_obj.id)));

            // Deleting the tip removes exactly 1 touching lineage edge and shifts head to prev_obj.
            let del_tip = store
                .delete_unpinned_blob(&head_obj.id)
                .map_err(|err| fail_err("delete tip", err))?;
            prop_assert!(del_tip.object_removed);
            prop_assert_eq!(del_tip.lineage_edges_removed, 1);

            let new_head = store
                .heads_of(&logical_id, None)
                .map_err(|err| fail_err("heads_of after delete", err))?;
            prop_assert_eq!(new_head, HeadView::Single(ObjectRef::Envelope(prev_obj.id)));
        }
    }

    #[test]
    fn prop_non_raw_blake3_profile_rejected_across_content_apis(
        digest in prop::array::uniform32(any::<u8>()),
        reason in valid_pin_reason_strategy(),
    ) {
        let (_dir, store) = open_temp_store()?;
        let bad_cid = ContentId::new(HashProfile::AtlasChunkSha256Utf8, digest);
        let bad_env = EnvelopeId::from_content_id(bad_cid);

        prop_assert!(matches!(
            store.get_verified_bytes(&bad_cid),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.pin_content(&bad_cid, &reason),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.unpin_content(&bad_cid, &reason),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.has_payload(&bad_cid),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.list_pins_for_content(&bad_cid),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.delete_unpinned_orphan_payload(&bad_cid),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.has_object(&bad_env),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
        prop_assert!(matches!(
            store.delete_unpinned_blob(&bad_env),
            Err(BlobObjectStoreError::Blob(BlobObjectError::UnsupportedHashProfile(
                HashProfile::AtlasChunkSha256Utf8
            )))
        ));
    }

    #[test]
    fn prop_gc_delete_blobs_canonical_sorting_dedup_and_atomic_pin_guard(
        key_seed in any::<u8>(),
        bytes_a in prop::collection::vec(any::<u8>(), 1..=96),
        bytes_b in prop::collection::vec(any::<u8>(), 1..=96),
        bytes_prot in prop::collection::vec(any::<u8>(), 1..=96),
    ) {
        prop_assume!(bytes_a != bytes_b && bytes_a != bytes_prot && bytes_b != bytes_prot);

        let (_dir, store) = open_temp_store()?;
        let obj_a = make_signed_blob(10, &bytes_a, "application/octet-stream", key_seed)?;
        let obj_b = make_signed_blob(11, &bytes_b, "application/octet-stream", key_seed)?;
        let obj_prot = make_signed_blob(12, &bytes_prot, "application/octet-stream", key_seed)?;

        let _ = store.put_with_bytes(&obj_a, &bytes_a).map_err(|err| fail_err("put a", err))?;
        let _ = store.put_with_bytes(&obj_b, &bytes_b).map_err(|err| fail_err("put b", err))?;
        let _ = store.put_with_bytes(&obj_prot, &bytes_prot).map_err(|err| fail_err("put prot", err))?;

        let id_a = BlobObjectId::from_envelope_id(obj_a.id).map_err(|err| fail_err("id_a", err))?;
        let id_b = BlobObjectId::from_envelope_id(obj_b.id).map_err(|err| fail_err("id_b", err))?;
        let id_prot =
            BlobObjectId::from_envelope_id(obj_prot.id).map_err(|err| fail_err("id_prot", err))?;
        let missing_id = BlobObjectId::from_bytes([0xFE; 32]);

        // Including a protected ID in the batch must abort atomically with zero deletions.
        let protected = BTreeSet::from([id_prot]);
        let abort_res = <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
            &store,
            &[id_a, id_prot, id_b],
            &protected,
            &BTreeSet::new(),
        );
        prop_assert!(matches!(abort_res, Err(BlobObjectStoreError::BlobPinned { .. })), "expected Err");
        prop_assert!(store.has_object(&obj_a.id).map_err(|err| fail_err("a intact", err))?);
        prop_assert!(store.has_object(&obj_b.id).map_err(|err| fail_err("b intact", err))?);
        prop_assert!(store.has_object(&obj_prot.id).map_err(|err| fail_err("prot intact", err))?);

        // Deleting unpinned objects with duplicates, reverse order, and missing ID returns
        // canonical sorted deduplicated collected_blobs and exact payload/byte totals.
        let (min_id, max_id) = if id_a < id_b { (id_a, id_b) } else { (id_b, id_a) };
        let expected_bytes = len_u64(&bytes_a)?.saturating_add(len_u64(&bytes_b)?);

        let out = <BlobObjectStore as BlobGcStorage>::gc_delete_blobs(
            &store,
            &[max_id, missing_id, min_id, max_id, missing_id],
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .map_err(|err| fail_err("gc_delete_blobs", err))?;

        prop_assert_eq!(out.collected_blobs, vec![min_id, max_id]);
        prop_assert_eq!(out.payloads_deleted, 2);
        prop_assert_eq!(out.bytes_collected, expected_bytes);
        prop_assert!(!store.has_object(&obj_a.id).map_err(|err| fail_err("a deleted", err))?);
        prop_assert!(!store.has_object(&obj_b.id).map_err(|err| fail_err("b deleted", err))?);
        prop_assert!(store.has_object(&obj_prot.id).map_err(|err| fail_err("prot still alive", err))?);
    }

    #[test]
    fn prop_gc_sweep_respects_explicit_pins_and_shared_payloads(
        key_seed in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 1..=160),
        pin_reason in valid_pin_reason_strategy(),
    ) {
        let (_dir, store) = open_temp_store()?;
        let expected_len = len_u64(&payload)?;
        let shared_cid = raw_content_id(&payload);

        let sib_a = make_signed_blob(30, &payload, "application/octet-stream", key_seed)?;
        let sib_b = make_signed_blob(31, &payload, "application/octet-stream", key_seed)?;
        let _ = store.put_with_bytes(&sib_a, &payload).map_err(|err| fail_err("put sib_a", err))?;
        let _ = store.put_with_bytes(&sib_b, &payload).map_err(|err| fail_err("put sib_b", err))?;

        let gc_a = BlobObjectId::from_envelope_id(sib_a.id).map_err(|err| fail_err("gc_a", err))?;
        let gc_b = BlobObjectId::from_envelope_id(sib_b.id).map_err(|err| fail_err("gc_b", err))?;

        let mut barrier = PartitionGcBarrier::solo(0);
        barrier
            .add_live_reference(gc_b, "live-sib-b")
            .map_err(|err| fail_err("add_live_reference", err))?;
        barrier
            .tombstone_blob(gc_a, 10, 1)
            .map_err(|err| fail_err("tombstone gc_a", err))?;

        // Sweep 1 collects sib_a but preserves shared payload because sib_b is live.
        let rep1 = store
            .execute_gc_sweep(&mut barrier, 100)
            .map_err(|err| fail_err("sweep 1", err))?;
        prop_assert_eq!(rep1.collected_blobs, vec![gc_a]);
        prop_assert_eq!(rep1.objects_collected, 1);
        prop_assert_eq!(rep1.payloads_deleted, 0);
        prop_assert_eq!(rep1.bytes_collected, 0);
        prop_assert!(store.has_payload(&shared_cid).map_err(|err| fail_err("payload alive", err))?);

        // Pin shared content, remove live reference on sib_b, tombstone sib_b -> retained by ExplicitPin.
        store
            .pin_content(&shared_cid, &pin_reason)
            .map_err(|err| fail_err("pin shared", err))?;
        prop_assert!(barrier.remove_live_reference(gc_b, "live-sib-b"));
        barrier
            .tombstone_blob(gc_b, 200, 2)
            .map_err(|err| fail_err("tombstone gc_b", err))?;

        let plan_held = store
            .plan_gc_sweep(&barrier, 300)
            .map_err(|err| fail_err("plan_gc_sweep held", err))?;
        prop_assert!(plan_held.collectible.is_empty());
        prop_assert_eq!(plan_held.retained.len(), 1);
        if let Some(retained) = plan_held.retained.first() {
            prop_assert!(retained.reasons.contains(&PinHoldReason::ExplicitPin));
        }

        // Unpin shared content -> sweep collects sib_b and reclaims exact payload bytes.
        prop_assert!(store.unpin_content(&shared_cid, &pin_reason).map_err(|err| fail_err("unpin", err))?);
        let rep2 = store
            .execute_gc_sweep(&mut barrier, 400)
            .map_err(|err| fail_err("sweep 2", err))?;
        prop_assert_eq!(rep2.collected_blobs, vec![gc_b]);
        prop_assert_eq!(rep2.objects_collected, 1);
        prop_assert_eq!(rep2.payloads_deleted, 1);
        prop_assert_eq!(rep2.bytes_collected, expected_len);
        prop_assert!(!store.has_payload(&shared_cid).map_err(|err| fail_err("payload reclaimed", err))?);
    }
}

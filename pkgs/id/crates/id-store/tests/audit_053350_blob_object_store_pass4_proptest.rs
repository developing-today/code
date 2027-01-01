//! Pass-4 property-based audit tests for `id_store::blob_object_store` (IDEA-0450).
//!
//! ## ABI.md Boundary Note
//! Pass-4 property-based audit tests for `id_store::blob_object_store` exercise pure-Rust blob storage invariants and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `5e8aba6169de11245558850f7de6124f9be0d3ac` (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::term::ObjectRef;
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::{BlobObjectStore, BlobObjectStoreError, PutOutcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_signed(
    logical_seed: u8,
    bytes: &[u8],
    media_type: &str,
    signing_key: &SigningKey,
) -> OpenedBlobObject {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical_seed; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: media_type.to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([7u8; 32]),
        "audit-053350",
        "auditor",
        signing_key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `put_metadata` is idempotent, never stores payload bytes, and still exports the
    /// content digest in `reachable_content_ids`.
    #[test]
    fn metadata_only_put_is_idempotent_and_reachable(
        logical_seed in 1u8..250u8,
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let key = SigningKey::from_bytes(&[11u8; 32]);
        let opened = make_signed(logical_seed, &payload, "application/octet-stream", &key);

        prop_assert_eq!(store.put_metadata(&opened).unwrap(), PutOutcome::Inserted);
        prop_assert_eq!(store.put_metadata(&opened).unwrap(), PutOutcome::AlreadyPresent);
        prop_assert!(store.has_object(&opened.id).unwrap());
        prop_assert!(!store.has_payload(&opened.blob.content_id).unwrap());
        prop_assert_eq!(store.get_verified_bytes(&opened.blob.content_id).unwrap(), None);

        let roots = store.reachable_content_ids().unwrap();
        prop_assert!(roots.contains(opened.blob.content_id.digest()));

        let listed = store.list_objects().unwrap();
        prop_assert_eq!(listed.len(), 1);
        prop_assert_eq!(listed[0].envelope_id, opened.id);
        prop_assert!(!listed[0].has_payload);
    }

    /// Deduplicated payload bytes shared by two distinct logical blobs are stored once,
    /// preserved when the first blob is deleted, and reclaimed when the last reference is deleted.
    #[test]
    fn shared_payload_dedup_and_refcount_reclamation(
        seed_a in 1u8..120u8,
        seed_b in 121u8..250u8,
        payload in prop::collection::vec(any::<u8>(), 1..256),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let key = SigningKey::from_bytes(&[22u8; 32]);

        let a = make_signed(seed_a, &payload, "text/plain", &key);
        let b = make_signed(seed_b, &payload, "text/plain", &key);
        prop_assert_ne!(a.id, b.id);
        prop_assert_eq!(a.blob.content_id, b.blob.content_id);

        let out_a = store.put_with_bytes(&a, &payload).unwrap();
        prop_assert_eq!(out_a.metadata, PutOutcome::Inserted);
        prop_assert!(out_a.newly_stored_bytes);

        let out_b = store.put_with_bytes(&b, &payload).unwrap();
        prop_assert_eq!(out_b.metadata, PutOutcome::Inserted);
        prop_assert!(!out_b.newly_stored_bytes);

        let verified_a = store.get_verified_bytes(&a.blob.content_id).unwrap();
        prop_assert_eq!(
            verified_a.as_deref(),
            Some(payload.as_slice()),
        );

        let del_a = store.delete_unpinned_blob(&a.id).unwrap();
        prop_assert!(del_a.object_removed);
        prop_assert!(!del_a.payload_removed);
        prop_assert_eq!(del_a.reclaimed_payload_bytes, 0);
        prop_assert!(store.has_payload(&b.blob.content_id).unwrap());

        let del_b = store.delete_unpinned_blob(&b.id).unwrap();
        prop_assert!(del_b.object_removed);
        prop_assert!(del_b.payload_removed);
        prop_assert_eq!(del_b.reclaimed_payload_bytes, payload.len() as u64);
        prop_assert!(!store.has_payload(&b.blob.content_id).unwrap());

        // Second delete is a clean no-op.
        let del_again = store.delete_unpinned_blob(&b.id).unwrap();
        prop_assert!(!del_again.object_removed);
        prop_assert!(!del_again.payload_removed);
        prop_assert_eq!(del_again.reclaimed_payload_bytes, 0);
    }

    /// Pin reason validation rejects blank, oversized (>256 bytes), and `migration:`-prefixed
    /// reasons; valid pins block deletion until unpinned.
    #[test]
    fn pin_reason_guards_and_deletion_protection(
        reason in "[a-zA-Z0-9._-]{1,48}",
        mig_suffix in "[a-z0-9-]{0,24}",
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(!reason.starts_with("migration:"));

        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let key = SigningKey::from_bytes(&[33u8; 32]);
        let obj = make_signed(9, &payload, "application/octet-stream", &key);
        let cid = obj.blob.content_id;

        store.put_with_bytes(&obj, &payload).unwrap();

        // Reject invalid reasons.
        prop_assert!(matches!(
            store.pin_content(&cid, "   "),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        let too_long = "x".repeat(257);
        prop_assert!(matches!(
            store.pin_content(&cid, &too_long),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        let reserved = format!("migration:{mig_suffix}");
        prop_assert!(matches!(
            store.pin_content(&cid, &reserved),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));
        prop_assert!(matches!(
            store.unpin_content(&cid, &reserved),
            Err(BlobObjectStoreError::InvalidPinReason)
        ));

        // Valid pin blocks deletion.
        store.pin_content(&cid, &reason).unwrap();
        prop_assert_eq!(store.list_pins_for_content(&cid).unwrap(), vec![reason.clone()]);
        prop_assert!(matches!(
            store.delete_unpinned_blob(&obj.id),
            Err(BlobObjectStoreError::BlobPinned { .. })
        ), "expected the blob to be refused as pinned");

        // Unpin is idempotent and re-enables deletion.
        prop_assert!(store.unpin_content(&cid, &reason).unwrap());
        prop_assert!(!store.unpin_content(&cid, &reason).unwrap());
        let deleted = store.delete_unpinned_blob(&obj.id).unwrap();
        prop_assert!(deleted.object_removed);
        prop_assert!(deleted.payload_removed);
    }

    /// Linear `Succeeds` lineage chain of length N yields N versions, N-1 succeeds edges,
    /// and a single head equal to the final version.
    #[test]
    fn succeeds_chain_yields_single_terminal_head(
        logical_seed in 1u8..250u8,
        chain_len in 1usize..6usize,
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let key = SigningKey::from_bytes(&[44u8; 32]);
        let logical_id = LogicalBlobId::new([logical_seed; 32]);

        let mut nodes = Vec::with_capacity(chain_len);
        for step in 0..chain_len {
            let body = format!("chain-{logical_seed}-version-{step}");
            let opened = make_signed(logical_seed, body.as_bytes(), "text/plain", &key);
            store.put_metadata(&opened).unwrap();
            nodes.push(opened);
        }
        for pair in nodes.windows(2) {
            store
                .add_lineage(BlobLineageEdge {
                    from: pair[0].id,
                    to: pair[1].id,
                    kind: BlobLineageKind::Succeeds,
                })
                .unwrap();
        }

        prop_assert_eq!(store.versions_of(&logical_id).unwrap().len(), chain_len);
        prop_assert_eq!(store.succeeds_edges().unwrap().len(), chain_len - 1);
        let last_id = nodes.last().unwrap().id;
        prop_assert_eq!(
            store.heads_of(&logical_id, None).unwrap(),
            HeadView::Single(ObjectRef::Envelope(last_id)),
        );
    }
}

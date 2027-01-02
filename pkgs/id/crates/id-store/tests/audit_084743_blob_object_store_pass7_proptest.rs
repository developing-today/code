//! Pass 7 property-based integration tests for `id_store::blob_object_store`
//! (`BlobObjectStore::open`, `put_metadata` idempotence, `put_with_bytes`
//! deduplication and restart persistence, tamper rejection, and lineage
//! version-head convergence).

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

fn make_signed_blob(
    logical_byte: u8,
    bytes: &[u8],
    media_type: &str,
    signing_key: &SigningKey,
) -> Result<OpenedBlobObject, TestCaseError> {
    let byte_len = u64::try_from(bytes.len())
        .map_err(|e| TestCaseError::fail(format!("byte_len overflow: {e}")))?;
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
        "pass7",
        "alice",
        signing_key,
    )
    .map_err(|e| TestCaseError::fail(format!("BlobObjectV1::sign: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `put_metadata` is idempotent (`Inserted` then `AlreadyPresent`), does
    /// not fabricate payload bytes (`get_verified_bytes == Ok(None)`), and
    /// indexes the envelope under `versions_of`.
    #[test]
    fn prop_put_metadata_idempotent_and_payload_absent(
        logical_byte in 1u8..=250u8,
        payload in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let obj = make_signed_blob(logical_byte, &payload, "application/octet-stream", &key)?;

        let first = store
            .put_metadata(&obj)
            .map_err(|e| TestCaseError::fail(format!("put_metadata 1: {e}")))?;
        prop_assert_eq!(first, PutOutcome::Inserted);

        let second = store
            .put_metadata(&obj)
            .map_err(|e| TestCaseError::fail(format!("put_metadata 2: {e}")))?;
        prop_assert_eq!(second, PutOutcome::AlreadyPresent);

        let fetched = store
            .get_verified_bytes(&obj.blob.content_id)
            .map_err(|e| TestCaseError::fail(format!("get_verified_bytes: {e}")))?;
        prop_assert_eq!(fetched, None);

        let versions = store
            .versions_of(&LogicalBlobId::new([logical_byte; 32]))
            .map_err(|e| TestCaseError::fail(format!("versions_of: {e}")))?;
        prop_assert_eq!(versions.len(), 1);
    }

    /// `put_with_bytes` deduplicates identical payloads across distinct logical
    /// blobs and persists verified bytes across store reopen.
    #[test]
    fn prop_put_with_bytes_dedup_and_restart_persistence(
        logical_a in 1u8..=120u8,
        logical_b in 121u8..=240u8,
        payload in proptest::collection::vec(any::<u8>(), 0..=512),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let path = dir.path().join("blobs.redb");
        let key = SigningKey::from_bytes(&[13u8; 32]);
        let obj_a = make_signed_blob(logical_a, &payload, "text/plain", &key)?;
        let obj_b = make_signed_blob(logical_b, &payload, "text/plain", &key)?;

        {
            let store = BlobObjectStore::open(&path)
                .map_err(|e| TestCaseError::fail(format!("open 1: {e}")))?;
            let out_a = store
                .put_with_bytes(&obj_a, &payload)
                .map_err(|e| TestCaseError::fail(format!("put_with_bytes a: {e}")))?;
            prop_assert_eq!(out_a.metadata, PutOutcome::Inserted);
            prop_assert!(out_a.newly_stored_bytes);

            let out_b = store
                .put_with_bytes(&obj_b, &payload)
                .map_err(|e| TestCaseError::fail(format!("put_with_bytes b: {e}")))?;
            prop_assert_eq!(out_b.metadata, PutOutcome::Inserted);
            prop_assert!(!out_b.newly_stored_bytes);
        }

        let reopened = BlobObjectStore::open(&path)
            .map_err(|e| TestCaseError::fail(format!("open 2: {e}")))?;
        let bytes = reopened
            .get_verified_bytes(&obj_a.blob.content_id)
            .map_err(|e| TestCaseError::fail(format!("get_verified_bytes: {e}")))?;
        prop_assert_eq!(bytes, Some(payload));
    }

    /// Tampering with any byte of a non-empty payload causes `put_with_bytes`
    /// to fail with `BlobObjectStoreError::Blob(_)` without persisting payload bytes.
    #[test]
    fn prop_put_with_bytes_rejects_tampered_payload(
        logical_byte in 1u8..=250u8,
        payload in proptest::collection::vec(any::<u8>(), 1..=256),
        flip_offset in any::<usize>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
        let key = SigningKey::from_bytes(&[19u8; 32]);
        let obj = make_signed_blob(logical_byte, &payload, "application/octet-stream", &key)?;

        let mut tampered = payload;
        let idx = flip_offset % tampered.len();
        tampered[idx] ^= 0xFF;

        let res = store.put_with_bytes(&obj, &tampered);
        prop_assert!(matches!(res, Err(BlobObjectStoreError::Blob(_))));

        let stored = store
            .get_verified_bytes(&obj.blob.content_id)
            .map_err(|e| TestCaseError::fail(format!("get_verified_bytes: {e}")))?;
        prop_assert_eq!(stored, None);
    }

    /// A linear `BlobLineageKind::Succeeds` chain of `n` distinct versions of
    /// one `LogicalBlobId` converges to `HeadView::Single(Envelope(last))`.
    #[test]
    fn prop_lineage_chain_advances_single_head(
        logical_byte in 1u8..=250u8,
        version_count in 2usize..=4usize,
        seed_byte in 1u8..=200u8,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let store = BlobObjectStore::open(dir.path().join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
        let key = SigningKey::from_bytes(&[seed_byte; 32]);

        let mut objs = Vec::with_capacity(version_count);
        for v in 0..version_count {
            let body = format!("version-{v}-seed-{seed_byte}");
            let obj = make_signed_blob(logical_byte, body.as_bytes(), "text/plain", &key)?;
            store
                .put_metadata(&obj)
                .map_err(|e| TestCaseError::fail(format!("put_metadata {v}: {e}")))?;
            objs.push(obj);
        }

        for pair in objs.windows(2) {
            store
                .add_lineage(BlobLineageEdge {
                    from: pair[0].id,
                    to: pair[1].id,
                    kind: BlobLineageKind::Succeeds,
                })
                .map_err(|e| TestCaseError::fail(format!("add_lineage: {e}")))?;
        }

        let logical_id = LogicalBlobId::new([logical_byte; 32]);
        let versions = store
            .versions_of(&logical_id)
            .map_err(|e| TestCaseError::fail(format!("versions_of: {e}")))?;
        prop_assert_eq!(versions.len(), version_count);

        let Some(last) = objs.last() else {
            return Err(TestCaseError::fail("empty version list"));
        };
        let heads = store
            .heads_of(&logical_id, None)
            .map_err(|e| TestCaseError::fail(format!("heads_of: {e}")))?;
        prop_assert_eq!(heads, HeadView::Single(ObjectRef::Envelope(last.id)));
    }
}

//! Cross-module property-based integration tests for
//! `id_store::node_backup`, `id_store::blob_migration`, and
//! `id_store::blob_object_store`.
//!
//! Covers:
//! 1. `blob_object_store`: `put_with_bytes` insert/dedup semantics,
//!    `get_object`/`get_verified_bytes` roundtrip, pin validation, and
//!    reopen persistence.
//! 2. `blob_migration`: `execute_migration` lifecycle, idempotent replay
//!    returning the identical `BlobMigrationReceipt`, and `unpin_source`
//!    pin release.
//! 3. `blob_migration`: `plan_migration` -> `abort_migration` pin release
//!    and rejection of subsequent execution on aborted plans.
//! 4. `node_backup`: `create_node_backup`, `verify_node_backup`,
//!    `restore_node_backup` parity for a node containing a `BlobObjectStore`,
//!    and fail-closed tamper rejection leaving `target_root` untouched.
//! 5. `node_backup::compact`: `compact_node_redb_stores` byte accounting
//!    invariants and post-compaction `BlobObjectStore` integrity.
//! 6. Cross-module bridge: `BlobMigrationStore::execute_migration` ->
//!    `compact_node_redb_stores` -> `create_node_backup` ->
//!    `restore_node_backup` -> restored `BlobObjectStore` parity.

use std::collections::BTreeSet;
use std::fs;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobKeyMaterial, BlobMigrationExecutor, BlobMigrationKeyPair,
    BlobMigrationPlan, BlobMigrationPlanPayload, BlobMigrationPolicyContext,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_migration::{BlobMigrationStoreError, MigrationState, UnpinSourceOutcome};
use id_store::blob_object_store::{
    BLOB_STORE_SCHEMA_VERSION, BlobObjectStore, BlobObjectStoreError, PutOutcome,
};
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores, create_node_backup,
    restore_node_backup, verify_node_backup,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn scoped(label: &str) -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: BTreeSet::from([label.to_owned()]),
    }
}

fn make_plaintext_blob(
    logical_seed: u8,
    bytes: &[u8],
    signer: &SigningKey,
) -> Result<OpenedBlobObject, TestCaseError> {
    let byte_len = u64::try_from(bytes.len())
        .map_err(|e| TestCaseError::fail(format!("byte_len conv: {e}")))?;
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical_seed; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([1u8; 32]),
        "xmod-audit",
        "alice",
        signer,
    )
    .map_err(|e| TestCaseError::fail(format!("blob sign: {e}")))
}

fn make_migration_plan(
    nonce: u8,
    tenant_id: u64,
    source: &OpenedBlobObject,
    operator: &SigningKey,
) -> Result<BlobMigrationPlan, TestCaseError> {
    BlobMigrationPlan::sign(
        BlobMigrationPlanPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            plan_nonce: [nonce; 16],
            logical_id: source.blob.logical_id,
            source_object_id: source.id,
            source_content_id: source.blob.content_id,
            source_encryption: source.blob.encryption,
            target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
            target_tier: BlobDeduplicationTier::MultiTenantPartitionedAead {
                tenant_id,
                jurisdiction: "eu-west".to_owned(),
            },
            source_residency: source.blob.residency_scope.clone(),
            target_residency: scoped("eu-west"),
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "xmod proptest migration".to_owned(),
        },
        operator,
    )
    .map_err(|e| TestCaseError::fail(format!("plan sign: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn blob_object_store_put_verify_dedup_and_pin_invariants(
        seed in 1u8..=200u8,
        logical in 1u8..=200u8,
        payload in proptest::collection::vec(any::<u8>(), 1..256),
        pin_reason in arb_ident(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let db_path = dir.path().join("blobs.redb");
        let signer = signing_key(seed);
        let blob = make_plaintext_blob(logical, &payload, &signer)?;

        {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
            prop_assert_eq!(BLOB_STORE_SCHEMA_VERSION, 1);

            let first = store
                .put_with_bytes(&blob, &payload)
                .map_err(|e| TestCaseError::fail(format!("put1: {e}")))?;
            prop_assert_eq!(first.metadata, PutOutcome::Inserted);
            prop_assert!(first.newly_stored_bytes);

            let second = store
                .put_with_bytes(&blob, &payload)
                .map_err(|e| TestCaseError::fail(format!("put2: {e}")))?;
            prop_assert_eq!(second.metadata, PutOutcome::AlreadyPresent);
            prop_assert!(!second.newly_stored_bytes);

            let fetched = store
                .get_verified_bytes(&blob.blob.content_id)
                .map_err(|e| TestCaseError::fail(format!("get_verified_bytes: {e}")))?;
            prop_assert_eq!(fetched.as_deref(), Some(payload.as_slice()));

            let blank_pin = store.pin_content(&blob.blob.content_id, "   ");
            prop_assert!(matches!(blank_pin, Err(BlobObjectStoreError::InvalidPinReason)));

            store
                .pin_content(&blob.blob.content_id, &pin_reason)
                .map_err(|e| TestCaseError::fail(format!("pin: {e}")))?;
        }

        // Reopen and verify persistence.
        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(format!("reopen: {e}")))?;
        let obj = reopened
            .get_object(&blob.id)
            .map_err(|e| TestCaseError::fail(format!("get_object: {e}")))?;
        prop_assert!(obj.is_some());
        let reachable = reopened
            .reachable_content_ids()
            .map_err(|e| TestCaseError::fail(format!("reachable: {e}")))?;
        prop_assert!(reachable.contains(blob.blob.content_id.digest()));
    }

    #[test]
    fn blob_migration_execute_idempotence_and_source_unpin(
        seed in 1u8..=100u8,
        nonce in 1u8..=200u8,
        tenant_id in 1u64..1000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let db_path = dir.path().join("mig.redb");
        let author = signing_key(seed);
        let operator = signing_key(seed.wrapping_add(1));
        let exec_key = signing_key(seed.wrapping_add(2));

        let src = make_plaintext_blob(nonce, &payload, &author)?;
        let plan = make_migration_plan(nonce, tenant_id, &src, &operator)?;
        let plan_id = plan
            .plan_id()
            .map_err(|e| TestCaseError::fail(format!("plan_id: {e}")))?;

        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let k_dst = BlobKeyMaterial::keyed_tenant_aead(tenant_id, 1, [seed; 32])
            .map_err(|e| TestCaseError::fail(format!("key_mat: {e}")))?;
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "node-audit",
            signing_key: &exec_key,
        };

        let store = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
        store
            .put_with_bytes(&src, &payload)
            .map_err(|e| TestCaseError::fail(format!("put: {e}")))?;

        let receipt1 = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 1_000)
            .map_err(|e| TestCaseError::fail(format!("exec1: {e}")))?;

        // Re-executing the identical plan must be idempotent and return the same receipt.
        let receipt2 = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 2_000)
            .map_err(|e| TestCaseError::fail(format!("exec2: {e}")))?;
        prop_assert_eq!(&receipt1, &receipt2);
        prop_assert!(
            store
                .has_object(&receipt1.payload.target_object_id)
                .map_err(|e| TestCaseError::fail(format!("has_object: {e}")))?,
            "executed migration target object must be stored"
        );

        let unpinned = store
            .migrations()
            .unpin_source(&plan_id, 3_000)
            .map_err(|e| TestCaseError::fail(format!("unpin: {e}")))?;
        prop_assert_eq!(unpinned, UnpinSourceOutcome::Unpinned);
        prop_assert!(
            !store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .map_err(|e| TestCaseError::fail(format!("is_pinned: {e}")))?,
            "source must not stay pinned after unpin_source"
        );
    }

    #[test]
    fn blob_migration_abort_releases_pins_and_blocks_execute(
        seed in 1u8..=100u8,
        nonce in 1u8..=200u8,
        tenant_id in 1u64..1000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let db_path = dir.path().join("abort.redb");
        let author = signing_key(seed);
        let operator = signing_key(seed.wrapping_add(1));
        let exec_key = signing_key(seed.wrapping_add(2));

        let src = make_plaintext_blob(nonce, &payload, &author)?;
        let plan = make_migration_plan(nonce, tenant_id, &src, &operator)?;
        let plan_id = plan
            .plan_id()
            .map_err(|e| TestCaseError::fail(format!("plan_id: {e}")))?;

        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let k_dst = BlobKeyMaterial::keyed_tenant_aead(tenant_id, 1, [seed; 32])
            .map_err(|e| TestCaseError::fail(format!("key_mat: {e}")))?;
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "node-audit",
            signing_key: &exec_key,
        };

        let store = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
        store
            .put_with_bytes(&src, &payload)
            .map_err(|e| TestCaseError::fail(format!("put: {e}")))?;

        let planned = store
            .migrations()
            .plan_migration(&plan, None, &policy_ctx, 100)
            .map_err(|e| TestCaseError::fail(format!("plan: {e}")))?;
        prop_assert_eq!(planned.state, MigrationState::Planned);
        prop_assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .map_err(|e| TestCaseError::fail(format!("pinned: {e}")))?,
            "source must be pinned by the planned migration"
        );

        let aborted = store
            .migrations()
            .abort_migration(&plan_id, "cancelled-in-proptest", 200)
            .map_err(|e| TestCaseError::fail(format!("abort: {e}")))?;
        prop_assert_eq!(aborted.state, MigrationState::Aborted);
        prop_assert!(
            !store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .map_err(|e| TestCaseError::fail(format!("unpinned: {e}")))?,
            "source must not stay pinned after abort"
        );

        let retry = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 300);
        prop_assert!(matches!(
            retry,
            Err(BlobMigrationStoreError::InvalidStateTransition { .. })
        ), "expected InvalidStateTransition when executing an aborted plan");
    }

    #[test]
    fn node_backup_create_verify_restore_and_tamper_rejection(
        node_id in arb_ident(),
        seed in 1u8..=200u8,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
        created_at_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let src_root = dir.path().join("src-node");
        fs::create_dir_all(&src_root).map_err(|e| TestCaseError::fail(format!("mkdir: {e}")))?;

        let signer = signing_key(seed);
        let blob = make_plaintext_blob(seed, &payload, &signer)?;
        {
            let store = BlobObjectStore::open(src_root.join("blobs.redb"))
                .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
            store
                .put_with_bytes(&blob, &payload)
                .map_err(|e| TestCaseError::fail(format!("put: {e}")))?;
        }
        fs::write(src_root.join("node.json"), format!("{{\"node\":\"{node_id}\"}}"))
            .map_err(|e| TestCaseError::fail(format!("write node.json: {e}")))?;

        let archive_path = dir.path().join("node.idb2");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at_ms);
        let summary = create_node_backup(&src_root, &archive_path, &opts)
            .map_err(|e| TestCaseError::fail(format!("create_node_backup: {e}")))?;
        prop_assert_eq!(&summary.node_id, &node_id);

        let verified = verify_node_backup(&archive_path)
            .map_err(|e| TestCaseError::fail(format!("verify_node_backup: {e}")))?;
        prop_assert_eq!(&verified.archive_blake3, &summary.archive_blake3);

        let dst_root = dir.path().join("dst-node");
        let restored = restore_node_backup(&archive_path, &dst_root, &NodeRestoreOptions::default())
            .map_err(|e| TestCaseError::fail(format!("restore: {e}")))?;
        prop_assert_eq!(&restored.manifest_digest, &summary.manifest_digest);

        let restored_store = BlobObjectStore::open(dst_root.join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("reopen restored: {e}")))?;
        let got = restored_store
            .get_verified_bytes(&blob.blob.content_id)
            .map_err(|e| TestCaseError::fail(format!("get_verified: {e}")))?;
        prop_assert_eq!(got.as_deref(), Some(payload.as_slice()));

        // Tampering with 1 byte of the archive must fail verify and restore fail-closed.
        let mut raw = fs::read(&archive_path)
            .map_err(|e| TestCaseError::fail(format!("read archive: {e}")))?;
        if let Some(last) = raw.last_mut() {
            *last ^= 0xff;
        }
        let tampered_path = dir.path().join("tampered.idb2");
        fs::write(&tampered_path, &raw)
            .map_err(|e| TestCaseError::fail(format!("write tampered: {e}")))?;
        prop_assert!(verify_node_backup(&tampered_path).is_err());

        let untouched_root = dir.path().join("untouched");
        prop_assert!(
            restore_node_backup(&tampered_path, &untouched_root, &NodeRestoreOptions::default())
                .is_err()
        );
        prop_assert!(!untouched_root.exists());
    }

    #[test]
    fn node_backup_compact_redb_preserves_blob_store_integrity(
        seed in 1u8..=200u8,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let node_root = dir.path().join("compact-node");
        fs::create_dir_all(&node_root).map_err(|e| TestCaseError::fail(format!("mkdir: {e}")))?;

        let signer = signing_key(seed);
        let blob = make_plaintext_blob(seed, &payload, &signer)?;
        {
            let store = BlobObjectStore::open(node_root.join("blobs.redb"))
                .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
            store
                .put_with_bytes(&blob, &payload)
                .map_err(|e| TestCaseError::fail(format!("put: {e}")))?;
        }

        let report = compact_node_redb_stores(&node_root)
            .map_err(|e| TestCaseError::fail(format!("compact: {e}")))?;
        prop_assert_eq!(report.stores.len(), 1);
        prop_assert_eq!(
            report.total_reclaimed_bytes,
            report.total_before_bytes.saturating_sub(report.total_after_bytes)
        );

        let reopened = BlobObjectStore::open(node_root.join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("reopen: {e}")))?;
        let got = reopened
            .get_verified_bytes(&blob.blob.content_id)
            .map_err(|e| TestCaseError::fail(format!("get_verified: {e}")))?;
        prop_assert_eq!(got.as_deref(), Some(payload.as_slice()));
    }

    #[test]
    fn cross_module_blob_migration_compact_backup_restore_parity(
        node_id in arb_ident(),
        seed in 1u8..=100u8,
        nonce in 1u8..=200u8,
        tenant_id in 1u64..1000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(format!("tempdir: {e}")))?;
        let src_root = dir.path().join("bridge-src");
        fs::create_dir_all(&src_root).map_err(|e| TestCaseError::fail(format!("mkdir: {e}")))?;

        let author = signing_key(seed);
        let operator = signing_key(seed.wrapping_add(1));
        let exec_key = signing_key(seed.wrapping_add(2));
        let src = make_plaintext_blob(nonce, &payload, &author)?;
        let plan = make_migration_plan(nonce, tenant_id, &src, &operator)?;
        let plan_id = plan
            .plan_id()
            .map_err(|e| TestCaseError::fail(format!("plan_id: {e}")))?;

        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let k_dst = BlobKeyMaterial::keyed_tenant_aead(tenant_id, 1, [seed; 32])
            .map_err(|e| TestCaseError::fail(format!("key_mat: {e}")))?;
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "bridge-node",
            signing_key: &exec_key,
        };

        let receipt = {
            let store = BlobObjectStore::open(src_root.join("blobs.redb"))
                .map_err(|e| TestCaseError::fail(format!("open: {e}")))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(format!("put: {e}")))?;
            store
                .migrations()
                .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 5_000)
                .map_err(|e| TestCaseError::fail(format!("execute_migration: {e}")))?
        };

        let _compact_report = compact_node_redb_stores(&src_root)
            .map_err(|e| TestCaseError::fail(format!("compact: {e}")))?;

        let archive_path = dir.path().join("bridge.idb2");
        let _backup_summary =
            create_node_backup(&src_root, &archive_path, &NodeBackupOptions::new(node_id, 9_000))
                .map_err(|e| TestCaseError::fail(format!("backup: {e}")))?;

        let dst_root = dir.path().join("bridge-dst");
        let _restore_summary =
            restore_node_backup(&archive_path, &dst_root, &NodeRestoreOptions::default())
                .map_err(|e| TestCaseError::fail(format!("restore: {e}")))?;

        let restored = BlobObjectStore::open(dst_root.join("blobs.redb"))
            .map_err(|e| TestCaseError::fail(format!("open restored: {e}")))?;
        prop_assert!(
            restored
                .has_object(&receipt.payload.target_object_id)
                .map_err(|e| TestCaseError::fail(format!("has target: {e}")))?,
            "restored store must hold the migration target object"
        );
        prop_assert_eq!(
            restored
                .succeeds_edges()
                .map_err(|e| TestCaseError::fail(format!("succeeds: {e}")))?
                .len(),
            1
        );
        let restored_receipt = restored
            .migrations()
            .get_receipt(&plan_id)
            .map_err(|e| TestCaseError::fail(format!("get_receipt: {e}")))?;
        prop_assert_eq!(restored_receipt.as_ref(), Some(&receipt));
    }
}

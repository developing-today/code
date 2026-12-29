//! Comprehensive ACID `redb` persistence, crash recovery, idempotency,
//! COAF isolation, GC deletion safety, and `proptest!` suites for
//! `id-store::blob_migration` (`IDEA-0654`, `IDEA-0450`, `IDEA-0519`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobKeyMaterial, BlobMigrationError, BlobMigrationExecutor,
    BlobMigrationKeyPair, BlobMigrationPlan, BlobMigrationPlanPayload, BlobMigrationPolicyContext,
    ResidencyRelation, ResidencyWaiver, ResidencyWaiverPayload, open_blob_payload,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::term::ObjectRef;
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

use crate::blob_object_store::{
    BLOB_PAYLOADS, BLOB_STORE_SCHEMA_VERSION, BlobObjectStore, BlobObjectStoreError,
};
use crate::graph_gc::{BlobObjectId, PartitionGcBarrier, PeerReplicaId, PinHoldReason};

use super::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn scoped(labels: &[&str]) -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: labels.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn tenant_tier(tenant_id: u64, jurisdiction: &str) -> BlobDeduplicationTier {
    BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id,
        jurisdiction: jurisdiction.to_owned(),
    }
}

fn make_plaintext_blob(
    logical: u8,
    bytes: &[u8],
    residency_scope: BlobResidencyScope,
    signer: &SigningKey,
) -> OpenedBlobObject {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([1u8; 32]),
        "store-test",
        "alice",
        signer,
    )
    .unwrap()
}

fn make_plan(
    nonce: u8,
    source: &OpenedBlobObject,
    source_tier: BlobDeduplicationTier,
    target_encryption: BlobEncryptionProfile,
    target_tier: BlobDeduplicationTier,
    target_residency: BlobResidencyScope,
    operator: &SigningKey,
) -> BlobMigrationPlan {
    BlobMigrationPlan::sign(
        BlobMigrationPlanPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            plan_nonce: [nonce; 16],
            logical_id: source.blob.logical_id,
            source_object_id: source.id,
            source_content_id: source.blob.content_id,
            source_encryption: source.blob.encryption,
            target_encryption,
            source_tier,
            target_tier,
            source_residency: source.blob.residency_scope.clone(),
            target_residency,
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "store migration test".to_owned(),
        },
        operator,
    )
    .unwrap()
}

fn make_waiver(
    nonce: u8,
    policy_epoch: u64,
    plan: &BlobMigrationPlan,
    issuer: &SigningKey,
) -> ResidencyWaiver {
    ResidencyWaiver::sign(
        ResidencyWaiverPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            waiver_nonce: [nonce; 16],
            policy_epoch,
            plan_id: plan.plan_id().unwrap(),
            logical_id: plan.payload.logical_id,
            source_object_id: plan.payload.source_object_id,
            source_residency: plan.payload.source_residency.clone(),
            target_residency: plan.payload.target_residency.clone(),
            policy_issuer_pk: issuer.verifying_key().to_bytes(),
            reason: "approved residency move".to_owned(),
        },
        issuer,
    )
    .unwrap()
}

#[test]
fn legacy_v1_store_opens_additively_with_migration_tables() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("legacy_v1.redb");

    // Simulate a legacy v1 database created BEFORE the 3 migration tables existed.
    {
        let db = Database::create(&path).unwrap();
        let txn = db.begin_write().unwrap();
        {
            const META: TableDefinition<'static, &'static str, &'static [u8]> =
                TableDefinition::new("blob_meta_v1");
            const OBJS: TableDefinition<'static, &'static [u8], &'static [u8]> =
                TableDefinition::new("blob_objects_v1");
            const BY_C: TableDefinition<'static, &'static [u8], ()> =
                TableDefinition::new("blob_by_content_v1");
            const BY_L: TableDefinition<'static, &'static [u8], ()> =
                TableDefinition::new("blob_by_logical_v1");
            const LIN: TableDefinition<'static, &'static [u8], &'static [u8]> =
                TableDefinition::new("blob_lineage_v1");
            const PAY: TableDefinition<'static, &'static [u8], &'static [u8]> =
                TableDefinition::new("blob_payloads_v1");
            const PINS: TableDefinition<'static, &'static [u8], &'static str> =
                TableDefinition::new("blob_pins_v1");
            let mut meta = txn.open_table(META).unwrap();
            meta.insert(
                "schema_version",
                BLOB_STORE_SCHEMA_VERSION.to_be_bytes().as_slice(),
            )
            .unwrap();
            let _ = txn.open_table(OBJS).unwrap();
            let _ = txn.open_table(BY_C).unwrap();
            let _ = txn.open_table(BY_L).unwrap();
            let _ = txn.open_table(LIN).unwrap();
            let _ = txn.open_table(PAY).unwrap();
            let _ = txn.open_table(PINS).unwrap();
        }
        txn.commit().unwrap();
    }

    let store = BlobObjectStore::open(&path).unwrap();
    assert_eq!(store.list_objects().unwrap().len(), 0);
    assert_eq!(store.migrations().list_migrations().unwrap().len(), 0);
    assert_eq!(store.migrations().active_migration_pins().unwrap().len(), 0);
}

#[test]
fn full_lifecycle_planned_staged_committed_source_unpinned_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lifecycle.redb");
    let author = key(1);
    let operator = key(2);
    let exec_key = key(3);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let plaintext = b"durable tenant secret blob bytes";
    let src = make_plaintext_blob(5, plaintext, BlobResidencyScope::Unscoped, &author);
    let t_tier = tenant_tier(77, "eu-west");
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        t_tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(77, 1, [0x42; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "node-a",
        signing_key: &exec_key,
    };

    // Phase 1: Put source & Plan
    {
        let store = BlobObjectStore::open(&path).unwrap();
        store.put_with_bytes(&src, plaintext).unwrap();
        let rec = store
            .migrations()
            .plan_migration(&plan, None, &policy_ctx, 100)
            .unwrap();
        assert_eq!(rec.state, MigrationState::Planned);
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
    }

    // Phase 2: Reopen & Stage (target remains isolated from live tables)
    let target_id;
    let target_payload_cid;
    {
        let store = BlobObjectStore::open(&path).unwrap();
        let rec = store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys, &executor, 200)
            .unwrap();
        assert_eq!(rec.state, MigrationState::Staged);
        target_id = rec.target_blob_id.unwrap();
        target_payload_cid = rec.target_content_id.unwrap();
        assert_ne!(target_payload_cid, src.blob.content_id);
        assert!(!store.has_object(&target_id).unwrap());
        assert!(!store.has_payload(&target_payload_cid).unwrap());
        assert_eq!(store.succeeds_edges().unwrap().len(), 0);
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&target_id)
                .unwrap()
        );
    }

    // Phase 3: Reopen & Atomic Commit
    let receipt;
    {
        let store = BlobObjectStore::open(&path).unwrap();
        receipt = store
            .migrations()
            .commit_migration(&plan_id, &policy_ctx, 300)
            .unwrap();
        assert_eq!(receipt.payload.target_object_id, target_id);
        assert!(store.has_object(&target_id).unwrap());
        assert!(store.has_payload(&target_payload_cid).unwrap());
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
        assert_eq!(
            store.heads_of(&src.blob.logical_id, None).unwrap(),
            HeadView::Single(ObjectRef::Envelope(target_id))
        );
        // Pins still held while Committed.
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&target_id)
                .unwrap()
        );
    }

    // Phase 4: Reopen, verify target ciphertext decrypts to exact plaintext, then unpin source.
    {
        let store = BlobObjectStore::open(&path).unwrap();
        let ct = store
            .get_verified_bytes(&target_payload_cid)
            .unwrap()
            .unwrap();
        let target_obj = store.get_object(&target_id).unwrap().unwrap();
        let decrypted = open_blob_payload(
            &ct,
            &k_dst,
            &id_core::graph::blob_migration::BlobSealContext {
                logical_id: target_obj.blob.logical_id,
                media_type: &target_obj.blob.media_type,
                encryption: target_obj.blob.encryption,
                tier: &t_tier,
                residency_scope: &target_obj.blob.residency_scope,
            },
        )
        .unwrap();
        assert_eq!(decrypted, plaintext);

        assert_eq!(
            store.migrations().unpin_source(&plan_id, 400).unwrap(),
            UnpinSourceOutcome::Unpinned
        );
        assert_eq!(
            store.migrations().unpin_source(&plan_id, 401).unwrap(),
            UnpinSourceOutcome::AlreadyUnpinned
        );
        assert!(
            !store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
        assert!(
            !store
                .migrations()
                .is_blob_pinned_by_migration(&target_id)
                .unwrap()
        );
        assert_eq!(
            store.migrations().get_receipt(&plan_id).unwrap(),
            Some(receipt)
        );
    }
}

#[test]
fn idempotent_reexecution_committed_and_source_unpinned_zero_dups() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("idempotent.redb");
    let author = key(10);
    let operator = key(11);
    let exec_key = key(12);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let bytes = b"idempotent migration bytes";
    let src = make_plaintext_blob(12, bytes, BlobResidencyScope::Unscoped, &author);
    let tier = tenant_tier(5, "eu-west");
    let plan = make_plan(
        2,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(5, 1, [0x55; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    let receipt_1;
    {
        let store = BlobObjectStore::open(&path).unwrap();
        store.put_with_bytes(&src, bytes).unwrap();
        receipt_1 = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 10)
            .unwrap();
        // Re-execute while Committed -> byte-identical receipt, 0 dup edges/objects.
        let receipt_2 = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 20)
            .unwrap();
        assert_eq!(
            receipt_1.to_canonical_cbor().unwrap(),
            receipt_2.to_canonical_cbor().unwrap()
        );
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
        assert_eq!(store.list_objects().unwrap().len(), 2);

        store.migrations().unpin_source(&plan_id, 30).unwrap();
    }

    // Reopen and re-execute while SourceUnpinned -> exact same receipt, still 0 dups!
    let reopened = BlobObjectStore::open(&path).unwrap();
    let receipt_3 = reopened
        .migrations()
        .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 40)
        .unwrap();
    assert_eq!(
        receipt_1.to_canonical_cbor().unwrap(),
        receipt_3.to_canonical_cbor().unwrap()
    );
    assert_eq!(reopened.succeeds_edges().unwrap().len(), 1);
    assert_eq!(reopened.list_objects().unwrap().len(), 2);
}

#[test]
fn crash_after_planned_and_crash_after_staged_recover_cleanly() {
    let dir = tempdir().unwrap();
    let author = key(20);
    let operator = key(21);
    let exec_key = key(22);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let bytes = b"crash recovery blob";
    let src = make_plaintext_blob(20, bytes, BlobResidencyScope::Unscoped, &author);
    let tier = tenant_tier(8, "eu-west");
    let plan = make_plan(
        3,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(8, 1, [0x77; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    // Case A: Crash right after Planned.
    let path_a = dir.path().join("crash_planned.redb");
    {
        let store = BlobObjectStore::open(&path_a).unwrap();
        store.put_with_bytes(&src, bytes).unwrap();
        store
            .migrations()
            .plan_migration(&plan, None, &policy_ctx, 10)
            .unwrap();
    }
    {
        let store = BlobObjectStore::open(&path_a).unwrap();
        assert_eq!(store.list_objects().unwrap().len(), 1);
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
        let rcpt = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 20)
            .unwrap();
        assert!(store.has_object(&rcpt.payload.target_object_id).unwrap());
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
    }

    // Case B: Crash right after Staged -> staged data completely isolated on reopen.
    let path_b = dir.path().join("crash_staged.redb");
    let staged_target_id;
    {
        let store = BlobObjectStore::open(&path_b).unwrap();
        store.put_with_bytes(&src, bytes).unwrap();
        store
            .migrations()
            .plan_migration(&plan, None, &policy_ctx, 10)
            .unwrap();
        let rec = store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys, &executor, 15)
            .unwrap();
        staged_target_id = rec.target_blob_id.unwrap();
    }
    {
        let store = BlobObjectStore::open(&path_b).unwrap();
        assert!(!store.has_object(&staged_target_id).unwrap());
        assert_eq!(store.succeeds_edges().unwrap().len(), 0);
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&src.id)
                .unwrap()
        );
        assert!(
            store
                .migrations()
                .is_blob_pinned_by_migration(&staged_target_id)
                .unwrap()
        );
        // Re-staging with identical inputs is idempotent, and execute_migration commits atomically.
        let _ = store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys, &executor, 16)
            .unwrap();
        let rcpt = store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 25)
            .unwrap();
        assert_eq!(rcpt.payload.target_object_id, staged_target_id);
        assert!(store.has_object(&staged_target_id).unwrap());
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
    }
}

#[test]
fn abort_and_mid_migration_failures_preserve_source_and_explicit_pins() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("abort.redb")).unwrap();
    let author = key(30);
    let operator = key(31);
    let exec_key = key(32);
    let rogue = key(33);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let bytes = b"source bytes must stay intact";
    let src = make_plaintext_blob(30, bytes, scoped(&["eu-west"]), &author);
    store.put_with_bytes(&src, bytes).unwrap();
    store
        .pin_content(&src.blob.content_id, "user-explicit-pin")
        .unwrap();

    // Unauthorized residency widening fails closed before touching DB.
    let widen_plan = make_plan(
        4,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["us-east"]),
        &operator,
    );
    let bad_waiver = make_waiver(1, 1, &widen_plan, &rogue);
    let plain_keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &BlobKeyMaterial::plaintext(),
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };
    assert!(matches!(
        store.migrations().execute_migration(
            &widen_plan,
            None,
            &policy_ctx,
            &plain_keys,
            &executor,
            10
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::ResidencyWideningRequiresWaiver { .. }
        ))
    ));
    assert!(matches!(
        store.migrations().execute_migration(
            &widen_plan,
            Some(&bad_waiver),
            &policy_ctx,
            &plain_keys,
            &executor,
            10
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::UnauthorizedWaiverIssuer
        ))
    ));
    assert_eq!(store.migrations().list_migrations().unwrap().len(), 0);

    // Abort from Planned and from Staged preserves source + explicit pin.
    let tier = tenant_tier(11, "eu-west");
    let plan_p = make_plan(
        5,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let pid_p = plan_p.plan_id().unwrap();
    store
        .migrations()
        .plan_migration(&plan_p, None, &policy_ctx, 100)
        .unwrap();

    // Concurrent in-flight plan on same source rejected!
    let plan_s = make_plan(
        6,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    assert!(matches!(
        store.migrations().plan_migration(&plan_s, None, &policy_ctx, 105),
        Err(BlobMigrationStoreError::ConcurrentMigrationActive {
            active_plan_id,
            ..
        }) if active_plan_id == pid_p
    ));

    let aborted_p = store
        .migrations()
        .abort_migration(&pid_p, "operator cancelled before staging", 110)
        .unwrap();
    assert_eq!(aborted_p.state, MigrationState::Aborted);
    assert!(
        !store
            .migrations()
            .is_blob_pinned_by_migration(&src.id)
            .unwrap()
    );

    // Now plan_s can proceed to Staged, then abort from Staged!
    let pid_s = plan_s.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(11, 1, [0x91; 32]).unwrap();
    store
        .migrations()
        .plan_migration(&plan_s, None, &policy_ctx, 120)
        .unwrap();
    // Wrong key during stage fails closed without corrupting Planned state or source!
    let wrong_keys = BlobMigrationKeyPair {
        source_key: &k_dst,
        target_key: &k_dst,
    };
    assert!(
        store
            .migrations()
            .stage_migration(&pid_s, &policy_ctx, &wrong_keys, &executor, 125)
            .is_err()
    );
    assert_eq!(
        store
            .migrations()
            .get_migration(&pid_s)
            .unwrap()
            .unwrap()
            .state,
        MigrationState::Planned
    );

    let good_keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let staged = store
        .migrations()
        .stage_migration(&pid_s, &policy_ctx, &good_keys, &executor, 130)
        .unwrap();
    let staged_tid = staged.target_blob_id.unwrap();
    let aborted_s = store
        .migrations()
        .abort_migration(&pid_s, "aborted after staging", 140)
        .unwrap();
    assert_eq!(aborted_s.state, MigrationState::Aborted);
    assert!(!store.has_object(&staged_tid).unwrap());
    assert_eq!(store.succeeds_edges().unwrap().len(), 0);
    assert_eq!(
        store
            .get_verified_bytes(&src.blob.content_id)
            .unwrap()
            .as_deref(),
        Some(bytes.as_slice())
    );
    assert_eq!(
        store.list_pins_for_content(&src.blob.content_id).unwrap(),
        vec!["user-explicit-pin".to_owned()]
    );

    // Tampered source ciphertext in BLOB_PAYLOADS fails closed with CorruptPayload.
    {
        let txn = store.begin_write().unwrap();
        {
            let mut payloads = txn.open_table(BLOB_PAYLOADS).unwrap();
            payloads
                .insert(
                    src.blob.content_id.digest().as_slice(),
                    b"corrupt!".as_slice(),
                )
                .unwrap();
        }
        txn.commit().unwrap();
    }
    let plan_t = make_plan(
        7,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tenant_tier(11, "eu-west"),
        scoped(&["eu-west"]),
        &operator,
    );
    assert!(matches!(
        store.migrations().execute_migration(
            &plan_t,
            None,
            &policy_ctx,
            &good_keys,
            &executor,
            150
        ),
        Err(BlobMigrationStoreError::Store(
            BlobObjectStoreError::CorruptPayload { .. }
        ))
    ));
}

#[test]
fn all_invalid_state_transitions_fail_closed() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("transitions.redb")).unwrap();
    let author = key(40);
    let operator = key(41);
    let exec_key = key(42);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let bytes = b"state machine test payload";
    let src = make_plaintext_blob(40, bytes, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src, bytes).unwrap();
    let tier = tenant_tier(1, "eu-west");
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(1, 1, [0x12; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    // Planned -> Committed / SourceUnpinned refused.
    let p1 = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let pid1 = p1.plan_id().unwrap();
    store
        .migrations()
        .plan_migration(&p1, None, &policy_ctx, 1)
        .unwrap();
    assert!(matches!(
        store.migrations().commit_migration(&pid1, &policy_ctx, 2),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Planned,
            to: MigrationState::Committed,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().unpin_source(&pid1, 2),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Planned,
            to: MigrationState::SourceUnpinned,
            ..
        })
    ));

    // Staged -> Planned / SourceUnpinned refused.
    store
        .migrations()
        .stage_migration(&pid1, &policy_ctx, &keys, &executor, 3)
        .unwrap();
    assert!(matches!(
        store.migrations().plan_migration(&p1, None, &policy_ctx, 4),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Staged,
            to: MigrationState::Planned,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().unpin_source(&pid1, 4),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Staged,
            to: MigrationState::SourceUnpinned,
            ..
        })
    ));

    // Committed -> Planned / Staged / Aborted refused.
    store
        .migrations()
        .commit_migration(&pid1, &policy_ctx, 5)
        .unwrap();
    assert!(matches!(
        store.migrations().plan_migration(&p1, None, &policy_ctx, 6),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Committed,
            to: MigrationState::Planned,
            ..
        })
    ));
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&pid1, &policy_ctx, &keys, &executor, 6),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Committed,
            to: MigrationState::Staged,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().abort_migration(&pid1, "too late", 6),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Committed,
            to: MigrationState::Aborted,
            ..
        })
    ));

    // SourceUnpinned -> Planned / Staged / Committed / Aborted refused.
    store.migrations().unpin_source(&pid1, 7).unwrap();
    assert!(matches!(
        store.migrations().plan_migration(&p1, None, &policy_ctx, 8),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::SourceUnpinned,
            to: MigrationState::Planned,
            ..
        })
    ));
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&pid1, &policy_ctx, &keys, &executor, 8),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::SourceUnpinned,
            to: MigrationState::Staged,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().commit_migration(&pid1, &policy_ctx, 8),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::SourceUnpinned,
            to: MigrationState::Committed,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().abort_migration(&pid1, "already done", 8),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::SourceUnpinned,
            to: MigrationState::Aborted,
            ..
        })
    ));

    // Aborted -> ALL transitions refused.
    let src2 = make_plaintext_blob(41, bytes, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src2, bytes).unwrap();
    let p2 = make_plan(
        2,
        &src2,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let pid2 = p2.plan_id().unwrap();
    store
        .migrations()
        .plan_migration(&p2, None, &policy_ctx, 10)
        .unwrap();
    store
        .migrations()
        .abort_migration(&pid2, "aborted cleanly", 11)
        .unwrap();
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&p2, None, &policy_ctx, 12),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Aborted,
            to: MigrationState::Planned,
            ..
        })
    ));
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&pid2, &policy_ctx, &keys, &executor, 12),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Aborted,
            to: MigrationState::Staged,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().commit_migration(&pid2, &policy_ctx, 12),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Aborted,
            to: MigrationState::Committed,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().unpin_source(&pid2, 12),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Aborted,
            to: MigrationState::SourceUnpinned,
            ..
        })
    ));
    assert!(matches!(
        store.migrations().abort_migration(&pid2, "twice", 12),
        Err(BlobMigrationStoreError::InvalidStateTransition {
            from: MigrationState::Aborted,
            to: MigrationState::Aborted,
            ..
        })
    ));
}

#[test]
fn cross_tenant_coaf_isolation_and_delete_unpinned_blob_safety() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("coaf_gc.redb")).unwrap();
    let author = key(50);
    let operator = key(51);
    let exec_key = key(52);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let bytes = b"identical plaintext across two tenants";
    let src_a = make_plaintext_blob(50, bytes, BlobResidencyScope::Unscoped, &author);
    let src_b = make_plaintext_blob(51, bytes, BlobResidencyScope::Unscoped, &author);
    // Both plaintext sources share one payload entry in BLOB_PAYLOADS.
    assert!(
        store
            .put_with_bytes(&src_a, bytes)
            .unwrap()
            .newly_stored_bytes
    );
    assert!(
        !store
            .put_with_bytes(&src_b, bytes)
            .unwrap()
            .newly_stored_bytes
    );

    let t1 = tenant_tier(1, "eu-west");
    let t2 = tenant_tier(2, "eu-west");
    let same_raw = [0x88; 32];
    let k1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, same_raw).unwrap();
    let k2 = BlobKeyMaterial::keyed_tenant_aead(2, 1, same_raw).unwrap();
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    let p1 = make_plan(
        1,
        &src_a,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        t1.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let p2 = make_plan(
        2,
        &src_b,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        t2.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let r1 = store
        .migrations()
        .execute_migration(
            &p1,
            None,
            &policy_ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &k1,
            },
            &executor,
            10,
        )
        .unwrap();
    let r2 = store
        .migrations()
        .execute_migration(
            &p2,
            None,
            &policy_ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &k2,
            },
            &executor,
            20,
        )
        .unwrap();

    // COAF isolation: distinct ciphertext ContentIds and distinct dedup partition keys!
    assert_ne!(r1.payload.target_content_id, r2.payload.target_content_id);
    assert_ne!(
        t1.dedup_partition_key(&r1.payload.target_content_id),
        t2.dedup_partition_key(&r2.payload.target_content_id)
    );
    assert!(store.has_payload(&r1.payload.target_content_id).unwrap());
    assert!(store.has_payload(&r2.payload.target_content_id).unwrap());

    // Deleting src_a while Committed fails closed with BlobPinned!
    assert!(matches!(
        store.delete_unpinned_blob(&src_a.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));

    // Unpin p1 while p2 STILL actively pins src_b (sharing plaintext content_id):
    // - src_b remains rejected by delete_unpinned_blob (active migration pin on src_b)
    // - src_a's envelope + touching succeeds edge are removed cleanly while preserving the
    //   shared plaintext payload for src_b + p2!
    store
        .migrations()
        .unpin_source(&p1.plan_id().unwrap(), 30)
        .unwrap();
    assert!(matches!(
        store.delete_unpinned_blob(&src_b.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));

    let del_a = store.delete_unpinned_blob(&src_a.id).unwrap();
    assert!(del_a.object_removed);
    assert!(!del_a.payload_removed);
    assert_eq!(del_a.reclaimed_payload_bytes, 0);
    assert_eq!(del_a.lineage_edges_removed, 1);
    assert!(store.has_payload(&src_a.blob.content_id).unwrap());
    assert!(store.has_object(&src_b.id).unwrap());
    assert_eq!(
        store.heads_of(&src_a.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(r1.payload.target_object_id))
    );

    // Unpin p2 and delete src_b -> frees the now-unreferenced plaintext payload cleanly!
    store
        .migrations()
        .unpin_source(&p2.plan_id().unwrap(), 31)
        .unwrap();
    let del_b = store.delete_unpinned_blob(&src_b.id).unwrap();
    assert!(del_b.object_removed);
    assert!(del_b.payload_removed);
    assert_eq!(del_b.reclaimed_payload_bytes, bytes.len() as u64);
    assert!(!store.has_payload(&src_b.blob.content_id).unwrap());
    assert_eq!(
        store.heads_of(&src_b.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(r2.payload.target_object_id))
    );
}

#[test]
fn store_and_barrier_gc_sweep_holds_active_migration_until_unpin_and_heal() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("gc_wiring.redb")).unwrap();
    let author = key(60);
    let operator = key(61);
    let exec_key = key(62);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let bytes = b"partition-safe gc migration payload";
    let src = make_plaintext_blob(60, bytes, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src, bytes).unwrap();

    let peer_b = PeerReplicaId::new("host-b").unwrap();
    let mut barrier = PartitionGcBarrier::new(500, [peer_b.clone()]);
    let src_gc_id = BlobObjectId::from_envelope_id(src.id).unwrap();
    barrier
        .add_live_reference(src_gc_id, "graph:live-v1")
        .unwrap();

    let tier = tenant_tier(9, "eu-west");
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(9, 1, [0x44; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    // Execute to Committed and sync barrier.
    let rcpt = store
        .migrations()
        .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 100)
        .unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&plan_id, &mut barrier, 10, None, 100)
        .unwrap();

    // Even far in the future, Committed holds ActiveMigration + LineageSuccessorPending.
    let rep_committed = store.execute_gc_sweep(&mut barrier, 100_000).unwrap();
    assert_eq!(rep_committed.objects_collected, 0);
    assert_eq!(rep_committed.retained_count, 2);
    assert!(
        rep_committed
            .retained_by_reason
            .get(&PinHoldReason::ActiveMigration)
            .copied()
            .unwrap_or(0)
            >= 2
    );

    // Unpin source and transfer live ref -> source tombstoned at (200, epoch 10).
    store.migrations().unpin_source(&plan_id, 200).unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&plan_id, &mut barrier, 10, Some("graph:live-v1"), 200)
        .unwrap();

    // Mid-partition: peer_b unacked -> 0 collected even at t = 10_000.
    let rep_part = store.execute_gc_sweep(&mut barrier, 10_000).unwrap();
    assert_eq!(rep_part.objects_collected, 0);
    let src_ret = rep_part
        .retained
        .iter()
        .find(|r| r.blob_id == src_gc_id)
        .unwrap();
    assert!(
        src_ret
            .reasons
            .contains(&PinHoldReason::UnacknowledgedReplicaFrontier)
    );

    // Partition heals: peer_b acks epoch 10, but t = 699 is 1ms before grace expires -> still 0!
    barrier.record_peer_frontier_ack(&peer_b, 10).unwrap();
    let rep_grace = store.execute_gc_sweep(&mut barrier, 699).unwrap();
    assert_eq!(rep_grace.objects_collected, 0);

    // At t = 700 (200 + 500): source is genuinely collected while target survives!
    let rep_done = store.execute_gc_sweep(&mut barrier, 700).unwrap();
    assert_eq!(rep_done.collected_blobs, vec![src_gc_id]);
    assert_eq!(rep_done.objects_collected, 1);
    assert_eq!(rep_done.payloads_deleted, 1);
    assert_eq!(rep_done.bytes_collected, bytes.len() as u64);
    assert!(!store.has_object(&src.id).unwrap());
    assert!(store.has_object(&rcpt.payload.target_object_id).unwrap());
    assert_eq!(
        store.heads_of(&src.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(rcpt.payload.target_object_id))
    );
}

#[derive(Clone, Copy, Debug)]
enum StepOp {
    Plan,
    Stage,
    Commit,
    Unpin,
    Abort,
    Reopen,
    Execute,
    TryDeleteSource,
}

fn arb_step_op() -> impl Strategy<Value = StepOp> {
    prop_oneof![
        Just(StepOp::Plan),
        Just(StepOp::Stage),
        Just(StepOp::Commit),
        Just(StepOp::Unpin),
        Just(StepOp::Abort),
        Just(StepOp::Reopen),
        Just(StepOp::Execute),
        Just(StepOp::TryDeleteSource),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_migration_state_machine_and_crash_replay_invariants(
        ops in proptest::collection::vec(arb_step_op(), 1..=20),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("prop_sm.redb");
        let author = key(70);
        let operator = key(71);
        let exec_key = key(72);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let bytes = b"proptest state machine payload";
        let src = make_plaintext_blob(70, bytes, BlobResidencyScope::Unscoped, &author);
        let tier = tenant_tier(3, "eu-west");
        let plan = make_plan(
            9,
            &src,
            BlobDeduplicationTier::LocalSingleUserPlaintext,
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            tier,
            scoped(&["eu-west"]),
            &operator,
        );
        let plan_id = plan.plan_id().unwrap();
        let k_dst = BlobKeyMaterial::keyed_tenant_aead(3, 1, [0x33; 32]).unwrap();
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "prop-exec",
            signing_key: &exec_key,
        };

        let mut store = BlobObjectStore::open(&path).unwrap();
        store.put_with_bytes(&src, bytes).unwrap();

        let mut expected_state: Option<MigrationState> = None;
        let mut committed_receipt_cbor: Option<Vec<u8>> = None;
        let mut source_deleted = false;
        let mut tick = 10u64;

        for op in ops {
            tick += 10;
            match op {
                StepOp::Plan => {
                    let res = store.migrations().plan_migration(&plan, None, &policy_ctx, tick);
                    match expected_state {
                        None if !source_deleted => {
                            prop_assert!(res.is_ok());
                            expected_state = Some(MigrationState::Planned);
                        }
                        Some(MigrationState::Planned) => prop_assert!(res.is_ok()),
                        _ => prop_assert!(res.is_err()),
                    }
                }
                StepOp::Stage => {
                    let res = store
                        .migrations()
                        .stage_migration(&plan_id, &policy_ctx, &keys, &executor, tick);
                    match expected_state {
                        Some(MigrationState::Planned | MigrationState::Staged) => {
                            prop_assert!(res.is_ok());
                            expected_state = Some(MigrationState::Staged);
                        }
                        _ => prop_assert!(res.is_err()),
                    }
                }
                StepOp::Commit => {
                    let res = store.migrations().commit_migration(&plan_id, &policy_ctx, tick);
                    match expected_state {
                        Some(MigrationState::Staged | MigrationState::Committed) => {
                            let r = res.unwrap();
                            let cbor = r.to_canonical_cbor().unwrap();
                            if let Some(ref prev) = committed_receipt_cbor {
                                prop_assert_eq!(prev, &cbor);
                            } else {
                                committed_receipt_cbor = Some(cbor);
                            }
                            expected_state = Some(MigrationState::Committed);
                        }
                        _ => prop_assert!(res.is_err()),
                    }
                }
                StepOp::Unpin => {
                    let res = store.migrations().unpin_source(&plan_id, tick);
                    match expected_state {
                        Some(MigrationState::Committed | MigrationState::SourceUnpinned) => {
                            prop_assert!(res.is_ok());
                            expected_state = Some(MigrationState::SourceUnpinned);
                        }
                        _ => prop_assert!(res.is_err()),
                    }
                }
                StepOp::Abort => {
                    let res = store.migrations().abort_migration(&plan_id, "prop abort", tick);
                    match expected_state {
                        Some(MigrationState::Planned | MigrationState::Staged) => {
                            prop_assert!(res.is_ok());
                            expected_state = Some(MigrationState::Aborted);
                        }
                        _ => prop_assert!(res.is_err()),
                    }
                }
                StepOp::Reopen => {
                    drop(store);
                    store = BlobObjectStore::open(&path).unwrap();
                }
                StepOp::Execute => {
                    let res = store.migrations().execute_migration(
                        &plan,
                        None,
                        &policy_ctx,
                        &keys,
                        &executor,
                        tick,
                    );
                    match expected_state {
                        None if source_deleted => prop_assert!(res.is_err()),
                        Some(MigrationState::Aborted) => prop_assert!(res.is_err()),
                        Some(MigrationState::SourceUnpinned) => {
                            let r = res.unwrap();
                            let r_cbor = r.to_canonical_cbor().unwrap();
                            prop_assert_eq!(
                                committed_receipt_cbor.as_deref(),
                                Some(r_cbor.as_slice())
                            );
                        }
                        None
                        | Some(
                            MigrationState::Planned
                            | MigrationState::Staged
                            | MigrationState::Committed,
                        ) => {
                            let r = res.unwrap();
                            let cbor = r.to_canonical_cbor().unwrap();
                            if let Some(ref prev) = committed_receipt_cbor {
                                prop_assert_eq!(prev, &cbor);
                            } else {
                                committed_receipt_cbor = Some(cbor);
                            }
                            expected_state = Some(MigrationState::Committed);
                        }
                    }
                }
                StepOp::TryDeleteSource => {
                    let res = store.delete_unpinned_blob(&src.id);
                    if matches!(
                        expected_state,
                        Some(
                            MigrationState::Planned
                                | MigrationState::Staged
                                | MigrationState::Committed
                        )
                    ) {
                        // NEVER deleted while pinned!
                        let is_pinned =
                            matches!(res, Err(BlobObjectStoreError::BlobPinned { .. }));
                        prop_assert!(is_pinned);
                    } else if res.is_ok() {
                        source_deleted = true;
                    }
                }
            }

            // Global invariants checked after EVERY step:
            let observed = store.migrations().get_migration(&plan_id).unwrap().map(|r| r.state);
            prop_assert_eq!(observed, expected_state);
            let succeeds_count = store.succeeds_edges().unwrap().len();
            if matches!(expected_state, Some(MigrationState::Committed | MigrationState::SourceUnpinned)) {
                let expected_edges = usize::from(!source_deleted);
                prop_assert_eq!(succeeds_count, expected_edges);
            } else {
                prop_assert_eq!(succeeds_count, 0);
            }
            if !source_deleted {
                let stored_bytes = store.get_verified_bytes(&src.blob.content_id).unwrap();
                prop_assert_eq!(stored_bytes.as_deref(), Some(bytes.as_slice()));
            }
        }
    }
}

#[test]
fn shared_content_active_migration_gc_plan_and_execute_agree() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("shared_gc.redb")).unwrap();
    let author = key(81);
    let operator = key(82);
    let exec_key = key(83);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let shared_bytes = b"shared deduplicated payload bytes across siblings";
    let garbage_bytes = b"unrelated expired garbage bytes";
    let second_orphan_bytes = b"second unrelated expired garbage";
    let blob_a = make_plaintext_blob(81, shared_bytes, BlobResidencyScope::Unscoped, &author);
    let blob_b = make_plaintext_blob(82, shared_bytes, BlobResidencyScope::Unscoped, &author);
    let second_sibling =
        make_plaintext_blob(84, shared_bytes, BlobResidencyScope::Unscoped, &author);
    let blob_c = make_plaintext_blob(83, garbage_bytes, BlobResidencyScope::Unscoped, &author);
    let second_orphan = make_plaintext_blob(
        85,
        second_orphan_bytes,
        BlobResidencyScope::Unscoped,
        &author,
    );
    let shared_cid = blob_a.blob.content_id;
    assert_eq!(blob_b.blob.content_id, shared_cid);
    assert_eq!(second_sibling.blob.content_id, shared_cid);

    store.put_with_bytes(&blob_a, shared_bytes).unwrap();
    store.put_with_bytes(&blob_b, shared_bytes).unwrap();
    store.put_with_bytes(&second_sibling, shared_bytes).unwrap();
    store.put_with_bytes(&blob_c, garbage_bytes).unwrap();
    store
        .put_with_bytes(&second_orphan, second_orphan_bytes)
        .unwrap();

    // Start active migration on blob_a ONLY (Planned).
    let tier = tenant_tier(81, "eu-west");
    let plan_a = make_plan(
        1,
        &blob_a,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let pid_a = plan_a.plan_id().unwrap();
    store
        .migrations()
        .plan_migration(&plan_a, None, &policy_ctx, 10)
        .unwrap();

    let id_a = BlobObjectId::from_envelope_id(blob_a.id).unwrap();
    let id_b = BlobObjectId::from_envelope_id(blob_b.id).unwrap();
    let second_sib_id = BlobObjectId::from_envelope_id(second_sibling.id).unwrap();
    let id_c = BlobObjectId::from_envelope_id(blob_c.id).unwrap();
    let second_orphan_id = BlobObjectId::from_envelope_id(second_orphan.id).unwrap();

    let mut barrier = PartitionGcBarrier::solo(100);
    barrier
        .add_live_reference(second_sib_id, "keep-for-stage-2")
        .unwrap();
    barrier
        .add_live_reference(second_orphan_id, "keep-for-stage-2")
        .unwrap();
    barrier.tombstone_blob(id_a, 100, 1).unwrap();
    barrier.tombstone_blob(id_b, 100, 1).unwrap();
    barrier.tombstone_blob(id_c, 100, 1).unwrap();

    // Plan and execute_planned_gc_sweep MUST agree with exact byte parity!
    let plan = store.plan_gc_sweep(&barrier, 500).unwrap();
    let mut expected_collectible = vec![id_b, id_c];
    expected_collectible.sort();
    let planned_ids: Vec<BlobObjectId> = plan.collectible.iter().map(|c| c.blob_id).collect();
    assert_eq!(planned_ids, expected_collectible);
    assert_eq!(plan.estimated_bytes_reclaimable, garbage_bytes.len() as u64);
    let a_ret = plan.retained.iter().find(|r| r.blob_id == id_a).unwrap();
    assert!(a_ret.reasons.contains(&PinHoldReason::ActiveMigration));

    let report = store.execute_planned_gc_sweep(&mut barrier, &plan).unwrap();
    assert_eq!(report.collected_blobs, expected_collectible);
    assert_eq!(report.objects_collected, 2);
    assert_eq!(report.payloads_deleted, 1);
    assert_eq!(report.bytes_collected, garbage_bytes.len() as u64);
    assert!(store.has_object(&blob_a.id).unwrap());
    assert!(!store.has_object(&blob_b.id).unwrap());
    assert!(!store.has_object(&blob_c.id).unwrap());
    assert_eq!(
        store.get_verified_bytes(&shared_cid).unwrap().as_deref(),
        Some(shared_bytes.as_slice())
    );

    // Move plan_a to Staged and run direct execute_gc_sweep collecting [second_sibling, second_orphan].
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(81, 1, [0x91; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-shared",
        signing_key: &exec_key,
    };
    store
        .migrations()
        .stage_migration(&pid_a, &policy_ctx, &keys, &executor, 600)
        .unwrap();

    assert!(barrier.remove_live_reference(second_sib_id, "keep-for-stage-2"));
    assert!(barrier.remove_live_reference(second_orphan_id, "keep-for-stage-2"));
    barrier.tombstone_blob(second_sib_id, 600, 2).unwrap();
    barrier.tombstone_blob(second_orphan_id, 600, 2).unwrap();

    // First verify an explicit user pin on shared_cid still protects second_sibling!
    store
        .pin_content(&shared_cid, "explicit-shared-hold")
        .unwrap();
    assert!(matches!(
        store.delete_unpinned_blob(&second_sibling.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));
    let held_plan = store.plan_gc_sweep(&barrier, 1_000).unwrap();
    assert!(
        held_plan
            .retained
            .iter()
            .find(|r| r.blob_id == second_sib_id)
            .unwrap()
            .reasons
            .contains(&PinHoldReason::ExplicitPin)
    );
    assert!(
        store
            .unpin_content(&shared_cid, "explicit-shared-hold")
            .unwrap()
    );

    // Without explicit user pin, direct execute_gc_sweep collects [second_sibling, second_orphan] while keeping blob_a + shared_cid!
    let mut expected_2 = vec![second_sib_id, second_orphan_id];
    expected_2.sort();
    let rep2 = store.execute_gc_sweep(&mut barrier, 1_000).unwrap();
    assert_eq!(rep2.collected_blobs, expected_2);
    assert_eq!(rep2.objects_collected, 2);
    assert_eq!(rep2.payloads_deleted, 1);
    assert_eq!(rep2.bytes_collected, second_orphan_bytes.len() as u64);
    assert!(store.has_object(&blob_a.id).unwrap());
    assert_eq!(
        store.get_verified_bytes(&shared_cid).unwrap().as_deref(),
        Some(shared_bytes.as_slice())
    );

    // Even if an unrelated envelope is the SOLE row in BLOB_BY_CONTENT referencing a Staged
    // migration's target_content_id, delete_unpinned_blob removes the envelope while preserving
    // BLOB_PAYLOADS[target_cid] via ensure_content_unpinned_in_txn!
    let staged_payload = {
        let read = store.begin_read().unwrap();
        let tbl = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        let raw = tbl.get(pid_a.as_bytes().as_slice()).unwrap().unwrap();
        decode_staged_artifact(raw.value())
            .unwrap()
            .target_payload_bytes
    };
    let target_cid = raw_content_id(&staged_payload);
    let sib_staged_target =
        make_plaintext_blob(88, &staged_payload, BlobResidencyScope::Unscoped, &author);
    store
        .put_with_bytes(&sib_staged_target, &staged_payload)
        .unwrap();
    let del_sib = store.delete_unpinned_blob(&sib_staged_target.id).unwrap();
    assert!(del_sib.object_removed);
    assert!(!del_sib.payload_removed);
    assert_eq!(del_sib.reclaimed_payload_bytes, 0);
    assert!(store.has_payload(&target_cid).unwrap());
}

#[test]
fn migration_conflict_checks_on_plan_stage_and_execute_waiver_mismatch() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("conflicts.redb")).unwrap();
    let author = key(86);
    let operator = key(87);
    let issuer = key(88);
    let rogue = key(89);
    let exec_1 = key(90);
    let exec_2 = key(91);

    let mut issuers = BTreeSet::new();
    issuers.insert(issuer.verifying_key().to_bytes());
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &issuers,
        min_policy_epoch: 1,
    };

    let bytes = b"conflict test payload";
    let src = make_plaintext_blob(86, bytes, scoped(&["eu-west"]), &author);
    store.put_with_bytes(&src, bytes).unwrap();

    // Widening plan requiring waiver.
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tenant_tier(86, "eu-west"),
        scoped(&["eu-west", "us-east"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let valid_w1 = make_waiver(1, 2, &plan, &issuer);
    let valid_w2 = make_waiver(2, 2, &plan, &issuer);
    let rogue_w = make_waiver(3, 2, &plan, &rogue);
    let mut bad_sig_w = valid_w1.clone();
    bad_sig_w.signature[0] ^= 0xFF;

    store
        .migrations()
        .plan_migration(&plan, Some(&valid_w1), &policy_ctx, 10)
        .unwrap();

    // M16b: re-planning same plan with different waiver fails closed with Conflict.
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&plan, Some(&valid_w2), &policy_ctx, 11),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));

    // A tightening plan cannot have its own signed waiver. Replaying a valid
    // widening waiver against it must fail binding before the record comparison.
    let src_tight = make_plaintext_blob(87, bytes, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src_tight, bytes).unwrap();
    let tight_plan = make_plan(
        2,
        &src_tight,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west"]),
        &operator,
    );
    let original = store
        .migrations()
        .plan_migration(&tight_plan, None, &policy_ctx, 10)
        .unwrap();
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&tight_plan, Some(&valid_w1), &policy_ctx, 11),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::WaiverBindingMismatch { field: "plan_id" }
        ))
    ));
    assert_eq!(
        store
            .migrations()
            .get_migration(&tight_plan.plan_id().unwrap())
            .unwrap()
            .unwrap(),
        original
    );

    let k1 = BlobKeyMaterial::keyed_tenant_aead(86, 1, [0x11; 32]).unwrap();
    let k2 = BlobKeyMaterial::keyed_tenant_aead(86, 1, [0x22; 32]).unwrap();
    let keys_1 = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k1,
    };
    let keys_2 = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k2,
    };
    let executor_1 = BlobMigrationExecutor {
        signer_id: "exec-1",
        signing_key: &exec_1,
    };
    let executor_2 = BlobMigrationExecutor {
        signer_id: "exec-2",
        signing_key: &exec_2,
    };

    // PROD-4 + M16a: execute_migration on Planned widening plan refuses forged, rogue, different, or None waiver!
    assert!(matches!(
        store.migrations().execute_migration(
            &plan,
            Some(&bad_sig_w),
            &policy_ctx,
            &keys_1,
            &executor_1,
            15
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::InvalidSignature
        ))
    ));
    assert!(matches!(
        store.migrations().execute_migration(
            &plan,
            Some(&rogue_w),
            &policy_ctx,
            &keys_1,
            &executor_1,
            16
        ),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    assert!(matches!(
        store.migrations().execute_migration(
            &plan,
            Some(&valid_w2),
            &policy_ctx,
            &keys_1,
            &executor_1,
            17
        ),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    assert!(matches!(
        store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys_1, &executor_1, 18),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    assert_eq!(
        store
            .migrations()
            .get_migration(&plan_id)
            .unwrap()
            .unwrap()
            .state,
        MigrationState::Planned
    );

    // M16c: stage_migration idempotency vs Conflict on different executor key OR different target AEAD key.
    store
        .migrations()
        .stage_migration(&plan_id, &policy_ctx, &keys_1, &executor_1, 20)
        .unwrap();
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys_1, &executor_2, 21),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys_2, &executor_1, 22),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    // Identical inputs remain idempotent.
    assert_eq!(
        store
            .migrations()
            .stage_migration(&plan_id, &policy_ctx, &keys_1, &executor_1, 23)
            .unwrap()
            .state,
        MigrationState::Staged
    );

    // Execute with matching valid_w1 commits cleanly; mismatched waiver on Committed still fails closed with Conflict.
    let rcpt = store
        .migrations()
        .execute_migration(
            &plan,
            Some(&valid_w1),
            &policy_ctx,
            &keys_1,
            &executor_1,
            30,
        )
        .unwrap();
    assert_eq!(
        store
            .migrations()
            .execute_migration(
                &plan,
                Some(&valid_w1),
                &policy_ctx,
                &keys_1,
                &executor_1,
                31
            )
            .unwrap(),
        rcpt
    );
    assert!(matches!(
        store.migrations().execute_migration(
            &plan,
            Some(&rogue_w),
            &policy_ctx,
            &keys_1,
            &executor_1,
            32
        ),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
    assert!(matches!(
        store
            .migrations()
            .execute_migration(&plan, None, &policy_ctx, &keys_1, &executor_1, 33),
        Err(BlobMigrationStoreError::Conflict { .. })
    ));
}

#[test]
fn corrupted_table_key_vs_plan_id_fails_closed_everywhere() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("corrupt_key.redb")).unwrap();
    let author = key(92);
    let operator = key(93);
    let exec_key = key(94);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let src1 = make_plaintext_blob(92, b"payload one", BlobResidencyScope::Unscoped, &author);
    let src2 = make_plaintext_blob(93, b"payload two", BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src1, b"payload one").unwrap();
    store.put_with_bytes(&src2, b"payload two").unwrap();

    let tier = tenant_tier(92, "eu-west");
    let p1 = make_plan(
        1,
        &src1,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let p2 = make_plan(
        2,
        &src2,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let pid1 = p1.plan_id().unwrap();
    let pid2 = p2.plan_id().unwrap();

    let k_dst = BlobKeyMaterial::keyed_tenant_aead(92, 1, [0x55; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-corrupt",
        signing_key: &exec_key,
    };

    store
        .migrations()
        .plan_migration(&p1, None, &policy_ctx, 10)
        .unwrap();
    store
        .migrations()
        .stage_migration(&pid1, &policy_ctx, &keys, &executor, 11)
        .unwrap();
    store
        .migrations()
        .plan_migration(&p2, None, &policy_ctx, 12)
        .unwrap();
    store
        .migrations()
        .stage_migration(&pid2, &policy_ctx, &keys, &executor, 13)
        .unwrap();

    // Save original bytes for pid1 across all 3 migration tables.
    let (backup_record_one, backup_staged_one, backup_pin_one, record_two, staged_two, pin_two) = {
        let read = store.begin_read().unwrap();
        let mig_tbl = read.open_table(BLOB_MIGRATIONS).unwrap();
        let staged_tbl = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        let pin_tbl = read.open_table(BLOB_MIGRATION_PINS).unwrap();
        (
            mig_tbl
                .get(pid1.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
            staged_tbl
                .get(pid1.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
            pin_tbl
                .get(pid1.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
            mig_tbl
                .get(pid2.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
            staged_tbl
                .get(pid2.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
            pin_tbl
                .get(pid2.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec(),
        )
    };

    // 1. Overwrite BLOB_MIGRATIONS[pid1] with pid2's valid CBOR bytes -> CorruptRecord!
    {
        let txn = store.begin_write().unwrap();
        {
            let mut mig_tbl = txn.open_table(BLOB_MIGRATIONS).unwrap();
            mig_tbl
                .insert(pid1.as_bytes().as_slice(), record_two.as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
    }
    assert!(matches!(
        store.migrations().get_migration(&pid1),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store.migrations().list_migrations(),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&p1, None, &policy_ctx, 20),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store.migrations().commit_migration(&pid1, &policy_ctx, 20),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store.migrations().unpin_source(&pid1, 20),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store.migrations().abort_migration(&pid1, "abort", 20),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));

    // Restore BLOB_MIGRATIONS[pid1], corrupt BLOB_MIGRATION_STAGED[pid1] with pid2's bytes.
    {
        let txn = store.begin_write().unwrap();
        {
            let mut mig_tbl = txn.open_table(BLOB_MIGRATIONS).unwrap();
            mig_tbl
                .insert(pid1.as_bytes().as_slice(), backup_record_one.as_slice())
                .unwrap();
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).unwrap();
            staged_tbl
                .insert(pid1.as_bytes().as_slice(), staged_two.as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
    }
    assert!(matches!(
        store
            .migrations()
            .stage_migration(&pid1, &policy_ctx, &keys, &executor, 21),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    assert!(matches!(
        store.migrations().commit_migration(&pid1, &policy_ctx, 21),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));

    // Restore BLOB_MIGRATION_STAGED[pid1], corrupt BLOB_MIGRATION_PINS[pid1] with pid2's bytes.
    {
        let txn = store.begin_write().unwrap();
        {
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).unwrap();
            staged_tbl
                .insert(pid1.as_bytes().as_slice(), backup_staged_one.as_slice())
                .unwrap();
            let mut pin_tbl = txn.open_table(BLOB_MIGRATION_PINS).unwrap();
            pin_tbl
                .insert(pid1.as_bytes().as_slice(), pin_two.as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
    }
    assert!(matches!(
        store.migrations().active_migration_pins(),
        Err(BlobMigrationStoreError::CorruptRecord { .. })
    ));
    let barrier = PartitionGcBarrier::solo(0);
    assert!(matches!(
        store.plan_gc_sweep(&barrier, 100),
        Err(crate::graph_gc::BlobGcError::Storage(
            BlobObjectStoreError::CorruptMigrationState(_)
        ))
    ));

    // Restore pins -> store reads cleanly again.
    {
        let txn = store.begin_write().unwrap();
        {
            let mut pin_tbl = txn.open_table(BLOB_MIGRATION_PINS).unwrap();
            pin_tbl
                .insert(pid1.as_bytes().as_slice(), backup_pin_one.as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
    }
    assert_eq!(store.migrations().active_migration_pins().unwrap().len(), 2);
}

#[test]
fn staged_table_row_exists_when_staged_and_is_deleted_on_abort_and_commit() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("staged_cleanup.redb")).unwrap();
    let author = key(95);
    let operator = key(96);
    let exec_key = key(97);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let src_abort = make_plaintext_blob(95, b"to abort", BlobResidencyScope::Unscoped, &author);
    let src_commit = make_plaintext_blob(96, b"to commit", BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src_abort, b"to abort").unwrap();
    store.put_with_bytes(&src_commit, b"to commit").unwrap();

    let tier = tenant_tier(95, "eu-west");
    let p_abort = make_plan(
        1,
        &src_abort,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let p_commit = make_plan(
        2,
        &src_commit,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let pid_abort = p_abort.plan_id().unwrap();
    let pid_commit = p_commit.plan_id().unwrap();

    let k_dst = BlobKeyMaterial::keyed_tenant_aead(95, 1, [0x66; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-m15b",
        signing_key: &exec_key,
    };

    // 1. Stage -> row exists in BLOB_MIGRATION_STAGED -> abort -> row MUST be None (kills M15b).
    store
        .migrations()
        .plan_migration(&p_abort, None, &policy_ctx, 10)
        .unwrap();
    store
        .migrations()
        .stage_migration(&pid_abort, &policy_ctx, &keys, &executor, 11)
        .unwrap();
    {
        let read = store.begin_read().unwrap();
        let staged = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        assert!(
            staged
                .get(pid_abort.as_bytes().as_slice())
                .unwrap()
                .is_some()
        );
    }
    store
        .migrations()
        .abort_migration(&pid_abort, "operator cancel", 12)
        .unwrap();
    {
        let read = store.begin_read().unwrap();
        let staged = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        assert!(
            staged
                .get(pid_abort.as_bytes().as_slice())
                .unwrap()
                .is_none()
        );
    }

    // 2. Stage -> row exists in BLOB_MIGRATION_STAGED -> commit -> row MUST be None.
    store
        .migrations()
        .plan_migration(&p_commit, None, &policy_ctx, 20)
        .unwrap();
    store
        .migrations()
        .stage_migration(&pid_commit, &policy_ctx, &keys, &executor, 21)
        .unwrap();
    {
        let read = store.begin_read().unwrap();
        let staged = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        assert!(
            staged
                .get(pid_commit.as_bytes().as_slice())
                .unwrap()
                .is_some()
        );
    }
    store
        .migrations()
        .commit_migration(&pid_commit, &policy_ctx, 22)
        .unwrap();
    {
        let read = store.begin_read().unwrap();
        let staged = read.open_table(BLOB_MIGRATION_STAGED).unwrap();
        assert!(
            staged
                .get(pid_commit.as_bytes().as_slice())
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn fresh_barrier_without_sync_retains_staged_and_committed_via_durable_migration_pins() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("fresh_barrier.redb")).unwrap();
    let author = key(98);
    let operator = key(99);
    let exec_key = key(100);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let bytes = b"durable migration pin test payload";
    let src = make_plaintext_blob(98, bytes, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src, bytes).unwrap();
    let src_gc = BlobObjectId::from_envelope_id(src.id).unwrap();

    let tier = tenant_tier(98, "eu-west");
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let pid = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(98, 1, [0x77; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-m11",
        signing_key: &exec_key,
    };

    // Planned -> delete_unpinned_blob rejected (kills M11b).
    store
        .migrations()
        .plan_migration(&plan, None, &policy_ctx, 10)
        .unwrap();
    assert!(matches!(
        store.delete_unpinned_blob(&src.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));

    // Staged -> fresh barrier WITHOUT sync_barrier_for_migration retains source solely via BLOB_MIGRATION_PINS (kills M11a).
    store
        .migrations()
        .stage_migration(&pid, &policy_ctx, &keys, &executor, 20)
        .unwrap();
    assert!(matches!(
        store.delete_unpinned_blob(&src.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));
    let mut fresh_staged_barrier = PartitionGcBarrier::solo(0);
    fresh_staged_barrier.tombstone_blob(src_gc, 10, 1).unwrap();
    let staged_plan = store.plan_gc_sweep(&fresh_staged_barrier, 10_000).unwrap();
    assert_eq!(staged_plan.collectible.len(), 0);
    let src_staged_ret = staged_plan
        .retained
        .iter()
        .find(|r| r.blob_id == src_gc)
        .unwrap();
    assert!(
        src_staged_ret
            .reasons
            .contains(&PinHoldReason::ActiveMigration)
    );
    assert!(
        src_staged_ret
            .reasons
            .contains(&PinHoldReason::LineageSuccessorPending)
    );
    let staged_rep = store
        .execute_gc_sweep(&mut fresh_staged_barrier, 10_000)
        .unwrap();
    assert_eq!(staged_rep.objects_collected, 0);

    // Committed -> fresh barrier WITHOUT sync_barrier_for_migration retains BOTH source and target solely via BLOB_MIGRATION_PINS!
    let rcpt = store
        .migrations()
        .commit_migration(&pid, &policy_ctx, 30)
        .unwrap();
    let dst_id = rcpt.payload.target_object_id;
    let dst_gc = BlobObjectId::from_envelope_id(dst_id).unwrap();
    assert!(matches!(
        store.delete_unpinned_blob(&src.id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));
    assert!(matches!(
        store.delete_unpinned_blob(&dst_id),
        Err(BlobObjectStoreError::BlobPinned { .. })
    ));

    let mut fresh_committed_barrier = PartitionGcBarrier::solo(0);
    fresh_committed_barrier
        .tombstone_blob(src_gc, 10, 1)
        .unwrap();
    fresh_committed_barrier
        .tombstone_blob(dst_gc, 10, 1)
        .unwrap();
    let committed_plan = store
        .plan_gc_sweep(&fresh_committed_barrier, 10_000)
        .unwrap();
    assert_eq!(committed_plan.collectible.len(), 0);
    assert_eq!(committed_plan.retained.len(), 2);
    for id in [src_gc, dst_gc] {
        let entry = committed_plan
            .retained
            .iter()
            .find(|r| r.blob_id == id)
            .unwrap();
        assert!(entry.reasons.contains(&PinHoldReason::ActiveMigration));
        assert!(
            entry
                .reasons
                .contains(&PinHoldReason::LineageSuccessorPending)
        );
    }
    let committed_rep = store
        .execute_gc_sweep(&mut fresh_committed_barrier, 10_000)
        .unwrap();
    assert_eq!(committed_rep.objects_collected, 0);
}

#[test]
fn plan_migration_widening_and_incomparable_residency_fails_closed_without_valid_waiver() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("plan_waiver_gate.redb")).unwrap();
    let author = key(110);
    let operator = key(111);
    let policy_issuer = key(112);
    let rogue_issuer = key(113);

    let mut authorized = BTreeSet::new();
    authorized.insert(policy_issuer.verifying_key().to_bytes());
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &authorized,
        min_policy_epoch: 5,
    };

    let bytes = b"residency-restricted blob payload";
    let src = make_plaintext_blob(110, bytes, scoped(&["eu-west"]), &author);
    store.put_with_bytes(&src, bytes).unwrap();

    // 1. Proper superset widening: {"eu-west"} -> {"eu-west", "us-east"}.
    let superset_plan = make_plan(
        21,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west", "us-east"]),
        &operator,
    );
    // 2. Scoped -> Unscoped widening: {"eu-west"} -> Unscoped.
    let unscoped_plan = make_plan(
        22,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobResidencyScope::Unscoped,
        &operator,
    );
    // 3. Disjoint / incomparable shift: {"eu-west"} -> {"us-east"}.
    let incomparable_plan = make_plan(
        23,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["us-east"]),
        &operator,
    );

    // Direct plan_migration(..., None, ...) MUST fail closed without persisting any
    // migration row or pin in redb (kills M2_migration_waiver_bypass at mod.rs:134).
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&superset_plan, None, &policy_ctx, 100),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::ResidencyWideningRequiresWaiver {
                relation: ResidencyRelation::Widening,
            }
        ))
    ));
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&unscoped_plan, None, &policy_ctx, 101),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::ResidencyWideningRequiresWaiver {
                relation: ResidencyRelation::Widening,
            }
        ))
    ));
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&incomparable_plan, None, &policy_ctx, 102),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::ResidencyWideningRequiresWaiver {
                relation: ResidencyRelation::Incomparable,
            }
        ))
    ));

    // Unauthorized issuer waiver and wrong-plan waiver MUST also fail closed directly
    // at plan_migration time without mutating redb.
    let rogue_waiver = make_waiver(1, 5, &superset_plan, &rogue_issuer);
    assert!(matches!(
        store
            .migrations()
            .plan_migration(&superset_plan, Some(&rogue_waiver), &policy_ctx, 103),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::UnauthorizedWaiverIssuer
        ))
    ));
    let wrong_plan_waiver = make_waiver(2, 5, &incomparable_plan, &policy_issuer);
    assert!(matches!(
        store.migrations().plan_migration(
            &superset_plan,
            Some(&wrong_plan_waiver),
            &policy_ctx,
            104
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::WaiverBindingMismatch { field: "plan_id" }
        ))
    ));

    // Verify ZERO records or active migration pins were persisted on any rejected call.
    for p in [&superset_plan, &unscoped_plan, &incomparable_plan] {
        let pid = p.plan_id().unwrap();
        assert!(store.migrations().get_migration(&pid).unwrap().is_none());
    }
    assert_eq!(store.migrations().list_migrations().unwrap().len(), 0);
    assert_eq!(store.migrations().active_migration_pins().unwrap().len(), 0);
    assert!(
        !store
            .migrations()
            .is_blob_pinned_by_migration(&src.id)
            .unwrap()
    );

    // Positive control: authorized signed waiver bound to superset_plan succeeds.
    let valid_waiver = make_waiver(3, 5, &superset_plan, &policy_issuer);
    let planned = store
        .migrations()
        .plan_migration(&superset_plan, Some(&valid_waiver), &policy_ctx, 110)
        .unwrap();
    assert_eq!(planned.state, MigrationState::Planned);
    assert_eq!(planned.plan_id, superset_plan.plan_id().unwrap());
    assert!(
        store
            .migrations()
            .is_blob_pinned_by_migration(&src.id)
            .unwrap()
    );
}

#[test]
fn commit_migration_rejects_corrupted_staged_payload_bytes_without_writing_target() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("corrupt_staged_payload.redb")).unwrap();
    let author = key(120);
    let operator = key(121);
    let exec_key = key(122);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };

    let plaintext = b"staged payload content-digest integrity check bytes";
    let src = make_plaintext_blob(120, plaintext, BlobResidencyScope::Unscoped, &author);
    store.put_with_bytes(&src, plaintext).unwrap();

    let tier = tenant_tier(120, "eu-west");
    let plan = make_plan(
        31,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &operator,
    );
    let plan_id = plan.plan_id().unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(120, 1, [0x88; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-m1a",
        signing_key: &exec_key,
    };

    store
        .migrations()
        .plan_migration(&plan, None, &policy_ctx, 10)
        .unwrap();
    let staged_rec = store
        .migrations()
        .stage_migration(&plan_id, &policy_ctx, &keys, &executor, 20)
        .unwrap();
    let target_blob_id = staged_rec.target_blob_id.unwrap();
    let target_content_id = staged_rec.target_content_id.unwrap();
    assert!(!store.has_object(&target_blob_id).unwrap());
    assert!(!store.has_payload(&target_content_id).unwrap());

    // Tamper 1 bit of staged.target_payload_bytes in BLOB_MIGRATION_STAGED[plan_id]
    // while preserving plan_id, target_envelope_cbor, succeeds_edge_cbor, and receipt_cbor.
    let orig_staged_raw = {
        let txn = store.begin_write().unwrap();
        let orig = {
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).unwrap();
            let raw = staged_tbl
                .get(plan_id.as_bytes().as_slice())
                .unwrap()
                .unwrap()
                .value()
                .to_vec();
            let mut staged = decode_staged_artifact(&raw).unwrap();
            assert_ne!(staged.target_payload_bytes.len(), 0);
            staged.target_payload_bytes[0] ^= 0x01;
            let tampered = encode_staged_artifact(&staged).unwrap();
            staged_tbl
                .insert(plan_id.as_bytes().as_slice(), tampered.as_slice())
                .unwrap();
            raw
        };
        txn.commit().unwrap();
        orig
    };

    // commit_migration MUST fail closed with BlobObjectError::DigestMismatch (kills M1a)
    // and MUST NOT write target metadata/payload or advance state out of Staged.
    assert!(matches!(
        store
            .migrations()
            .commit_migration(&plan_id, &policy_ctx, 30),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::Blob(BlobObjectError::DigestMismatch)
        ))
    ));
    assert!(!store.has_object(&target_blob_id).unwrap());
    assert!(!store.has_payload(&target_content_id).unwrap());
    assert_eq!(
        store
            .migrations()
            .get_migration(&plan_id)
            .unwrap()
            .unwrap()
            .state,
        MigrationState::Staged
    );

    // Positive control: restoring the intact staged artifact allows commit_migration to succeed.
    {
        let txn = store.begin_write().unwrap();
        {
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).unwrap();
            staged_tbl
                .insert(plan_id.as_bytes().as_slice(), orig_staged_raw.as_slice())
                .unwrap();
        }
        txn.commit().unwrap();
    }
    let receipt = store
        .migrations()
        .commit_migration(&plan_id, &policy_ctx, 40)
        .unwrap();
    assert_eq!(receipt.payload.target_object_id, target_blob_id);
    assert!(store.has_object(&target_blob_id).unwrap());
    assert!(store.has_payload(&target_content_id).unwrap());
    assert_eq!(
        store
            .migrations()
            .get_migration(&plan_id)
            .unwrap()
            .unwrap()
            .state,
        MigrationState::Committed
    );
}

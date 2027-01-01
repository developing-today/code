#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::blob_migration`
//! (`pkgs/id/crates/id-store/src/blob_migration/mod.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T10:35:49Z,
//! local=2026-12-26T04:35:49-06:00.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobKeyMaterial, BlobMigrationExecutor, BlobMigrationKeyPair,
    BlobMigrationPlan, BlobMigrationPlanPayload, BlobMigrationPolicyContext, MigrationPlanId,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_migration::{
    BlobMigrationStore, BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState,
    UnpinSourceOutcome,
};
use id_store::blob_object_store::BlobObjectStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn scoped_eu() -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: BTreeSet::from(["eu-west".to_owned()]),
    }
}

fn make_plaintext_blob(logical: u8, payload: &[u8], signer: &SigningKey) -> OpenedBlobObject {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(payload),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: payload.len() as u64,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([7u8; 32]),
        "audit-103549",
        "alice",
        signer,
    )
    .unwrap()
}

fn make_plan(
    nonce: u8,
    source: &OpenedBlobObject,
    tenant_id: u64,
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
            target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
            target_tier: BlobDeduplicationTier::MultiTenantPartitionedAead {
                tenant_id,
                jurisdiction: "eu-west".to_owned(),
            },
            source_residency: source.blob.residency_scope.clone(),
            target_residency: scoped_eu(),
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "audit-103549 proptest migration".to_owned(),
        },
        operator,
    )
    .unwrap()
}

fn arb_state() -> impl Strategy<Value = MigrationState> {
    prop_oneof![
        Just(MigrationState::Planned),
        Just(MigrationState::Staged),
        Just(MigrationState::Committed),
        Just(MigrationState::SourceUnpinned),
        Just(MigrationState::Aborted),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_migration_state_wire_tag_bijection_and_unknown_rejection(
        state in arb_state(),
        unknown in "[a-z0-9_-]{1,24}".prop_filter("exclude canonical tags", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
    ) {
        let tag = state.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);
    }

    #[test]
    fn prop_abort_reason_validation_precedes_storage_lookup(
        plan_bytes in prop::array::uniform32(any::<u8>()),
        ws_len in 0usize..16,
        over_len in (MAX_ABORT_REASON_BYTES + 1)..=(MAX_ABORT_REASON_BYTES + 32),
        ctrl in prop_oneof![0u8..0x20u8, Just(0x7fu8)],
        valid_reason in "[A-Za-z0-9][A-Za-z0-9 _.-]{0,63}",
        now_ms in any::<u64>(),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("abort_validation.redb")).unwrap();
        let mig = BlobMigrationStore::new(&store);
        let plan_id = MigrationPlanId::new(plan_bytes);

        let blank = " ".repeat(ws_len);
        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &blank, now_ms),
            Err(BlobMigrationStoreError::InvalidAbortReason)
        ));

        let too_long = "a".repeat(over_len);
        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &too_long, now_ms),
            Err(BlobMigrationStoreError::InvalidAbortReason)
        ));

        let with_ctrl = format!("bad{}reason", char::from(ctrl));
        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &with_ctrl, now_ms),
            Err(BlobMigrationStoreError::InvalidAbortReason)
        ));

        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &valid_reason, now_ms),
            Err(BlobMigrationStoreError::MigrationNotFound(id)) if id == plan_id
        ));
    }

    #[test]
    fn prop_full_lifecycle_idempotence_and_pin_invariants(
        payload in prop::collection::vec(any::<u8>(), 1..=96),
        logical in any::<u8>(),
        nonce in 1u8..=u8::MAX,
        tenant_id in 1u64..10_000u64,
        t0 in 1u64..100_000u64,
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("lifecycle.redb")).unwrap();
        let mig = BlobMigrationStore::new(&store);

        let author = signing_key(11);
        let operator = signing_key(12);
        let exec_key = signing_key(13);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };

        let src = make_plaintext_blob(logical, &payload, &author);
        store.put_with_bytes(&src, &payload).unwrap();
        let plan = make_plan(nonce, &src, tenant_id, &operator);
        let plan_id = plan.plan_id().unwrap();

        let k_dst = BlobKeyMaterial::keyed_tenant_aead(tenant_id, 1, [0x5Au8; 32]).unwrap();
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "audit-node",
            signing_key: &exec_key,
        };

        // Plan + idempotent re-plan
        let planned = mig.plan_migration(&plan, None, &policy_ctx, t0).unwrap();
        prop_assert_eq!(planned.state, MigrationState::Planned);
        prop_assert!(mig.is_blob_pinned_by_migration(&src.id).unwrap());
        prop_assert!(mig.is_content_pinned_by_migration(&src.blob.content_id).unwrap());
        let planned_again = mig.plan_migration(&plan, None, &policy_ctx, t0 + 1).unwrap();
        prop_assert_eq!(planned_again, planned);

        // Stage + isolation + idempotent re-stage
        let staged = mig
            .stage_migration(&plan_id, &policy_ctx, &keys, &executor, t0 + 2)
            .unwrap();
        prop_assert_eq!(staged.state, MigrationState::Staged);
        let target_id = staged.target_blob_id.unwrap();
        let target_cid = staged.target_content_id.unwrap();
        prop_assert!(!store.has_object(&target_id).unwrap());
        prop_assert!(!store.has_payload(&target_cid).unwrap());
        prop_assert!(store.succeeds_edges().unwrap().is_empty());
        prop_assert!(mig.is_blob_pinned_by_migration(&target_id).unwrap());
        let staged_again = mig
            .stage_migration(&plan_id, &policy_ctx, &keys, &executor, t0 + 3)
            .unwrap();
        prop_assert_eq!(staged_again, staged);

        // Commit + idempotent re-commit + execute_migration replay
        let receipt = mig.commit_migration(&plan_id, &policy_ctx, t0 + 4).unwrap();
        prop_assert_eq!(receipt.payload.target_object_id, target_id);
        prop_assert!(store.has_object(&target_id).unwrap());
        prop_assert!(store.has_payload(&target_cid).unwrap());
        prop_assert_eq!(store.succeeds_edges().unwrap().len(), 1);

        let receipt_replay = mig.commit_migration(&plan_id, &policy_ctx, t0 + 5).unwrap();
        prop_assert_eq!(receipt_replay, receipt.clone());
        prop_assert_eq!(store.succeeds_edges().unwrap().len(), 1);

        let exec_replay = mig
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, t0 + 6)
            .unwrap();
        prop_assert_eq!(exec_replay, receipt.clone());

        // Unpin + idempotent second unpin + receipt retained
        prop_assert_eq!(
            mig.unpin_source(&plan_id, t0 + 7).unwrap(),
            UnpinSourceOutcome::Unpinned
        );
        prop_assert_eq!(
            mig.unpin_source(&plan_id, t0 + 8).unwrap(),
            UnpinSourceOutcome::AlreadyUnpinned
        );
        prop_assert!(mig.active_migration_pins().unwrap().is_empty());
        prop_assert!(!mig.is_blob_pinned_by_migration(&src.id).unwrap());
        prop_assert!(!mig.is_blob_pinned_by_migration(&target_id).unwrap());
        prop_assert_eq!(mig.get_receipt(&plan_id).unwrap(), Some(receipt));
    }

    #[test]
    fn prop_abort_clears_pins_and_blocks_subsequent_execute(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        logical in any::<u8>(),
        nonce in 1u8..=u8::MAX,
        stage_first in any::<bool>(),
        reason in "[A-Za-z0-9][A-Za-z0-9 _.-]{0,47}",
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("abort.redb")).unwrap();
        let mig = BlobMigrationStore::new(&store);

        let author = signing_key(21);
        let operator = signing_key(22);
        let exec_key = signing_key(23);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };

        let src = make_plaintext_blob(logical, &payload, &author);
        store.put_with_bytes(&src, &payload).unwrap();
        let plan = make_plan(nonce, &src, 99, &operator);
        let plan_id = plan.plan_id().unwrap();

        let k_dst = BlobKeyMaterial::keyed_tenant_aead(99, 1, [0x33u8; 32]).unwrap();
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "audit-node",
            signing_key: &exec_key,
        };

        let _ = mig.plan_migration(&plan, None, &policy_ctx, 10).unwrap();
        if stage_first {
            let _ = mig
                .stage_migration(&plan_id, &policy_ctx, &keys, &executor, 20)
                .unwrap();
        }

        let aborted = mig.abort_migration(&plan_id, &reason, 30).unwrap();
        prop_assert_eq!(aborted.state, MigrationState::Aborted);
        prop_assert_eq!(aborted.abort_reason.as_deref(), Some(reason.as_str()));
        prop_assert_eq!(aborted.target_blob_id, None);
        prop_assert_eq!(aborted.target_content_id, None);
        prop_assert!(mig.active_migration_pins().unwrap().is_empty());
        prop_assert!(store.has_object(&src.id).unwrap());

        let replay_err = mig
            .execute_migration(&plan, None, &policy_ctx, &keys, &executor, 40)
            .unwrap_err();
        prop_assert!(
            matches!(
                replay_err,
                BlobMigrationStoreError::InvalidStateTransition {
                    from: MigrationState::Aborted,
                    to: MigrationState::Committed,
                    ..
                }
            ),
            "expected InvalidStateTransition from Aborted to Committed"
        );
    }
}

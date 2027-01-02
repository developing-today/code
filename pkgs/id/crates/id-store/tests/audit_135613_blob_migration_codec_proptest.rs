//! Property-based audit suite for `id_store::blob_migration::codec`
//! (`pkgs/id/crates/id-store/src/blob_migration/codec.rs`), exercised through
//! `BlobMigrationStore` persistence and cold-reopen closed canonical CBOR decoding.
//!
//! Refs #4405.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T13:56:13Z,
//! local=2026-12-29T07:56:13-06:00.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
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
use id_store::blob_migration::{
    BlobMigrationStore, BlobMigrationStoreError, MigrationState, UnpinSourceOutcome,
};
use id_store::blob_object_store::BlobObjectStore;
use proptest::prelude::*;
use redb::{Database, ReadableTable as _, TableDefinition};
use tempfile::tempdir;

const BLOB_MIGRATIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_migrations_v1");
const BLOB_MIGRATION_PINS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("blob_migration_pins_v1");

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn scoped_eu() -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: BTreeSet::from(["eu-west".to_owned()]),
    }
}

fn make_plaintext_blob(
    logical: u8,
    payload: &[u8],
    signer: &SigningKey,
) -> Result<OpenedBlobObject, TestCaseError> {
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
        LogicalGraphId::new([0x17u8; 32]),
        "audit-135613",
        "alice",
        signer,
    )
    .map_err(|e| TestCaseError::fail(e.to_string()))
}

fn make_plan(
    nonce: u8,
    source: &OpenedBlobObject,
    tenant_id: u64,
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
            target_residency: scoped_eu(),
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "audit-135613 codec proptest".to_owned(),
        },
        operator,
    )
    .map_err(|e| TestCaseError::fail(e.to_string()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_persisted_migration_record_and_pins_roundtrip_across_cold_reopen(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        logical in any::<u8>(),
        nonce in 1u8..=u8::MAX,
        tenant_id in 1u64..10_000u64,
        t0 in 1u64..100_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("codec_roundtrip.redb");
        let author = signing_key(21);
        let operator = signing_key(22);
        let exec_key = signing_key(23);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let src = make_plaintext_blob(logical, &payload, &author)?;
        let plan = make_plan(nonce, &src, tenant_id, &operator)?;
        let plan_id = plan.plan_id().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let k_dst = BlobKeyMaterial::keyed_tenant_aead(tenant_id, 1, [0x4Bu8; 32])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let keys = BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k_dst,
        };
        let executor = BlobMigrationExecutor {
            signer_id: "audit-135613-node",
            signing_key: &exec_key,
        };

        let committed_rec = {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let mig = BlobMigrationStore::new(&store);
            mig.plan_migration(&plan, None, &policy_ctx, t0)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            mig.stage_migration(&plan_id, &policy_ctx, &keys, &executor, t0 + 1)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            mig.commit_migration(&plan_id, &policy_ctx, t0 + 2)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            mig.get_migration(&plan_id)
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .ok_or_else(|| TestCaseError::fail("missing committed record"))?
        };

        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mig = BlobMigrationStore::new(&reopened);
        let reloaded = mig
            .get_migration(&plan_id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .ok_or_else(|| TestCaseError::fail("missing record after reopen"))?;
        prop_assert_eq!(reloaded, committed_rec);
        let pins = mig
            .active_migration_pins()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(pins.len(), 1);
        prop_assert_eq!(pins.first().map(|p| p.state), Some(MigrationState::Committed));
        prop_assert_eq!(
            mig.unpin_source(&plan_id, t0 + 3)
                .map_err(|e| TestCaseError::fail(e.to_string()))?,
            UnpinSourceOutcome::Unpinned
        );
    }

    #[test]
    fn prop_closed_cbor_rejects_unknown_field_in_migration_record(
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        extra_key in "extra_[a-z0-9]{1,12}",
        extra_val in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("unknown_field.redb");
        let author = signing_key(31);
        let operator = signing_key(32);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let src = make_plaintext_blob(7, &payload, &author)?;
        let plan = make_plan(9, &src, 42, &operator)?;
        let plan_id = plan.plan_id().map_err(|e| TestCaseError::fail(e.to_string()))?;

        {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            BlobMigrationStore::new(&store)
                .plan_migration(&plan, None, &policy_ctx, 10)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        {
            let db = Database::open(&db_path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut tbl = tx
                    .open_table(BLOB_MIGRATIONS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let raw = tbl
                    .get(plan_id.as_bytes().as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?
                    .ok_or_else(|| TestCaseError::fail("missing row"))?
                    .value()
                    .to_vec();
                let mut val = decode_canonical(&raw)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                if let Value::Map(ref mut pairs) = val {
                    pairs.push((Value::Text(extra_key), Value::UInt(extra_val)));
                }
                let tampered = encode_canonical(&val)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                tbl.insert(plan_id.as_bytes().as_slice(), tampered.as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = BlobMigrationStore::new(&reopened).get_migration(&plan_id);
        prop_assert!(matches!(res, Err(BlobMigrationStoreError::CorruptRecord { .. })), "expected CorruptRecord");
    }

    #[test]
    fn prop_closed_cbor_rejects_wrong_schema_tag_in_migration_record(
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        bad_schema in "id\\.blob-migration-record/v[2-9][0-9]{0,2}",
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("bad_schema.redb");
        let author = signing_key(41);
        let operator = signing_key(42);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let src = make_plaintext_blob(11, &payload, &author)?;
        let plan = make_plan(13, &src, 99, &operator)?;
        let plan_id = plan.plan_id().map_err(|e| TestCaseError::fail(e.to_string()))?;

        {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            BlobMigrationStore::new(&store)
                .plan_migration(&plan, None, &policy_ctx, 20)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        {
            let db = Database::open(&db_path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut tbl = tx
                    .open_table(BLOB_MIGRATIONS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let raw = tbl
                    .get(plan_id.as_bytes().as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?
                    .ok_or_else(|| TestCaseError::fail("missing row"))?
                    .value()
                    .to_vec();
                let mut val = decode_canonical(&raw)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                if let Value::Map(ref mut pairs) = val {
                    for (k, v) in pairs.iter_mut() {
                        if *k == Value::Text("schema".to_owned()) {
                            *v = Value::Text(bad_schema.clone());
                        }
                    }
                }
                let tampered = encode_canonical(&val)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                tbl.insert(plan_id.as_bytes().as_slice(), tampered.as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = BlobMigrationStore::new(&reopened).get_migration(&plan_id);
        prop_assert!(matches!(res, Err(BlobMigrationStoreError::CorruptRecord { .. })), "expected CorruptRecord");
    }

    #[test]
    fn prop_active_pin_codec_rejects_terminal_state_in_pins_table(
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        terminal_tag in prop_oneof![Just("source_unpinned"), Just("aborted")],
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("terminal_pin.redb");
        let author = signing_key(51);
        let operator = signing_key(52);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let src = make_plaintext_blob(15, &payload, &author)?;
        let plan = make_plan(17, &src, 77, &operator)?;
        let plan_id = plan.plan_id().map_err(|e| TestCaseError::fail(e.to_string()))?;

        {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            BlobMigrationStore::new(&store)
                .plan_migration(&plan, None, &policy_ctx, 30)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        {
            let db = Database::open(&db_path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut tbl = tx
                    .open_table(BLOB_MIGRATION_PINS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let raw = tbl
                    .get(plan_id.as_bytes().as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?
                    .ok_or_else(|| TestCaseError::fail("missing pin row"))?
                    .value()
                    .to_vec();
                let mut val = decode_canonical(&raw)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                if let Value::Map(ref mut pairs) = val {
                    for (k, v) in pairs.iter_mut() {
                        if *k == Value::Text("state".to_owned()) {
                            *v = Value::Text(terminal_tag.to_owned());
                        }
                    }
                }
                let tampered = encode_canonical(&val)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                tbl.insert(plan_id.as_bytes().as_slice(), tampered.as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = BlobMigrationStore::new(&reopened).active_migration_pins();
        prop_assert!(matches!(res, Err(BlobMigrationStoreError::CorruptRecord { .. })), "expected CorruptRecord");
    }

    #[test]
    fn prop_abort_reason_persists_through_codec_and_clears_pins_across_reopen(
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        reason in "[A-Za-z0-9][A-Za-z0-9 _.-]{1,48}",
        t0 in 1u64..100_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let db_path = dir.path().join("abort_codec.redb");
        let author = signing_key(61);
        let operator = signing_key(62);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };
        let src = make_plaintext_blob(19, &payload, &author)?;
        let plan = make_plan(21, &src, 55, &operator)?;
        let plan_id = plan.plan_id().map_err(|e| TestCaseError::fail(e.to_string()))?;

        {
            let store = BlobObjectStore::open(&db_path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .put_with_bytes(&src, &payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let mig = BlobMigrationStore::new(&store);
            mig.plan_migration(&plan, None, &policy_ctx, t0)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            mig.abort_migration(&plan_id, &reason, t0 + 1)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let reopened = BlobObjectStore::open(&db_path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mig = BlobMigrationStore::new(&reopened);
        let rec = mig
            .get_migration(&plan_id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .ok_or_else(|| TestCaseError::fail("missing aborted record"))?;
        prop_assert_eq!(rec.state, MigrationState::Aborted);
        prop_assert_eq!(rec.abort_reason.as_deref(), Some(reason.as_str()));
        prop_assert!(
            mig.active_migration_pins()
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .is_empty()
        );
    }
}

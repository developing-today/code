//! Cross-module property-based tests for `blob_migration`, `content_store`,
//! and `dedup_scope` storage invariants, persistence round-trips, boundary
//! lengths/keys, and fail-closed error handling (`Refs #4405`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use futures_lite::StreamExt as _;
use id_core::content_id::raw_content_id;
use id_core::graph::attribute::TenantId;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobMigrationPlan, BlobMigrationPlanPayload,
    BlobMigrationPolicyContext,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::id_shape::ParsePolicy;
use id_core::residency::Jurisdiction;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_migration::{
    BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState,
};
use id_store::blob_object_store::BlobObjectStore;
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, DEFAULT_MAX_OBJECT_BYTES,
};
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use iroh_blobs::Hash;
use proptest::prelude::*;
use tempfile::tempdir;

#[derive(Debug, Default)]
struct MemoryBlobBackend {
    blobs: Mutex<HashMap<Hash, Vec<u8>>>,
}

impl MemoryBlobBackend {
    fn new() -> Self {
        Self::default()
    }

    fn len(&self) -> usize {
        self.blobs.lock().unwrap().len()
    }
}

impl BlobBackend for MemoryBlobBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().get(&hash).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.blobs.lock().unwrap().insert(hash, bytes);
        Ok(hash)
    }
}

fn tenant_from_hex_char(c: char) -> TenantId {
    TenantId::parse(&c.to_string().repeat(32)).unwrap()
}

fn make_plaintext_blob(
    logical_byte: u8,
    bytes: &[u8],
    signer: &SigningKey,
) -> OpenedBlobObject {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical_byte; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
    .sign(
        LogicalGraphId::new([1u8; 32]),
        "xmod-store-proptest",
        "alice",
        signer,
    )
    .unwrap()
}

fn make_tenant_migration_plan(
    nonce: u8,
    source: &OpenedBlobObject,
    tenant_num: u64,
    jurisdiction: &str,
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
                tenant_id: tenant_num,
                jurisdiction: jurisdiction.to_owned(),
            },
            source_residency: source.blob.residency_scope.clone(),
            target_residency: BlobResidencyScope::Scoped {
                jurisdictions: BTreeSet::from([jurisdiction.to_owned()]),
            },
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "xmod boundary proptest".to_owned(),
        },
        operator,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_migration_state_tag_roundtrip_and_unknown_rejection(
        unknown in "[A-Za-z0-9_-]{0,32}",
    ) {
        let all_states = [
            MigrationState::Planned,
            MigrationState::Staged,
            MigrationState::Committed,
            MigrationState::SourceUnpinned,
            MigrationState::Aborted,
        ];
        let mut seen = BTreeSet::new();
        for state in all_states {
            let tag = state.as_str();
            prop_assert!(seen.insert(tag));
            prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        }

        if !seen.contains(unknown.as_str()) {
            prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);
        }
    }

    #[test]
    fn prop_dedup_scope_domain_separation_and_secret_isolation(
        digest in prop::array::uniform32(any::<u8>()),
        secret_a_bytes in prop::array::uniform32(any::<u8>()),
        secret_b_bytes in prop::array::uniform32(any::<u8>()),
        jur_a in "[a-z]{2,8}",
        jur_b in "[a-z]{2,8}",
    ) {
        prop_assume!(secret_a_bytes != secret_b_bytes);
        prop_assume!(jur_a != jur_b);

        let tenant_a = tenant_from_hex_char('a');
        let tenant_b = tenant_from_hex_char('b');
        let j_a = Jurisdiction(jur_a);
        let j_b = Jurisdiction(jur_b);

        let secret_a = ScopeSecret::new(secret_a_bytes);
        let secret_b = ScopeSecret::new(secret_b_bytes);
        prop_assert_eq!(format!("{secret_a:?}"), "ScopeSecret(..)");

        let mut table = SecretTable::default();
        prop_assert!(table.is_empty());
        table.insert(tenant_a.clone(), j_a.clone(), secret_a.clone());
        table.insert(tenant_b.clone(), j_a.clone(), secret_a.clone());
        table.insert(tenant_a.clone(), j_b.clone(), secret_b);
        prop_assert_eq!(table.len(), 3);
        prop_assert!(table.contains(&tenant_a, &j_a));

        let k_local = dedup_key(&DedupScope::Local, &digest, &table).unwrap();
        let k_public = dedup_key(&DedupScope::Public, &digest, &table).unwrap();
        let k_ta_ja = dedup_key(
            &DedupScope::Tenant {
                tenant: tenant_a.clone(),
                jurisdiction: j_a.clone(),
            },
            &digest,
            &table,
        ).unwrap();
        let k_tb_ja = dedup_key(
            &DedupScope::Tenant {
                tenant: tenant_b.clone(),
                jurisdiction: j_a,
            },
            &digest,
            &table,
        ).unwrap();
        let k_ta_jb = dedup_key(
            &DedupScope::Tenant {
                tenant: tenant_a.clone(),
                jurisdiction: j_b.clone(),
            },
            &digest,
            &table,
        ).unwrap();

        prop_assert_ne!(k_local, k_public);
        prop_assert_ne!(k_local, k_ta_ja);
        prop_assert_ne!(k_public, k_ta_ja);
        prop_assert_ne!(k_ta_ja, k_tb_ja);
        prop_assert_ne!(k_ta_ja, k_ta_jb);

        let empty_jur_err = dedup_key(
            &DedupScope::Tenant {
                tenant: tenant_a,
                jurisdiction: Jurisdiction(String::new()),
            },
            &digest,
            &table,
        )
        .unwrap_err();
        prop_assert_eq!(empty_jur_err.class(), "empty_jurisdiction");
        prop_assert_eq!(empty_jur_err, DedupError::EmptyJurisdiction);

        let missing_err = dedup_key(
            &DedupScope::Tenant {
                tenant: tenant_b,
                jurisdiction: j_b,
            },
            &digest,
            &table,
        )
        .unwrap_err();
        prop_assert_eq!(missing_err.class(), "missing_scope_secret");
        prop_assert_eq!(missing_err, DedupError::MissingScopeSecret);
    }

    #[test]
    fn prop_dedup_index_admit_release_and_deletion_eligibility_boundary(
        digest in prop::array::uniform32(any::<u8>()),
        payload_id in prop::array::uniform32(any::<u8>()),
        admit_count in 1u64..=8u64,
        secret_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let tenant_a = tenant_from_hex_char('a');
        let tenant_b = tenant_from_hex_char('b');
        let jur = Jurisdiction("eu-west".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), jur.clone(), ScopeSecret::new(secret_bytes));
        secrets.insert(tenant_b.clone(), jur.clone(), ScopeSecret::new(secret_bytes));

        let scope_a = DedupScope::Tenant {
            tenant: tenant_a,
            jurisdiction: jur.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: jur,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(index.kind(), StoreKind::SharedBucket);
        prop_assert!(index.is_empty());

        let local_err = index.admit(&DedupScope::Local, &digest, &secrets).unwrap_err();
        prop_assert_eq!(local_err, DedupError::LocalScopeInSharedBucket);
        prop_assert_eq!(
            index.release(&DedupScope::Local, &digest, &secrets).unwrap_err(),
            DedupError::LocalScopeInSharedBucket
        );

        let first = index.admit(&scope_a, &digest, &secrets).unwrap();
        prop_assert!(first.is_stored());
        prop_assert!(!first.is_deduplicated());
        let key = first.key();
        for _ in 1..admit_count {
            let dup = index.admit(&scope_a, &digest, &secrets).unwrap();
            prop_assert_eq!(dup, Admitted::Deduplicated(key));
            prop_assert!(dup.is_deduplicated());
        }
        prop_assert_eq!(index.objects(), 1);
        prop_assert_eq!(index.references(&key), admit_count);
        prop_assert_eq!(index.total_references(), admit_count);
        prop_assert!(index.contains(&key));

        // Cross-scope release must fail without mutating tenant A's references.
        prop_assert_eq!(
            index.release(&scope_b, &digest, &secrets).unwrap_err(),
            DedupError::UnknownObject
        );
        prop_assert_eq!(index.references(&key), admit_count);

        let canonical = CanonicalId {
            content_id: digest,
            payload_id,
        };
        let mut authority = GenerationAuthority::new();

        for step in 1..admit_count {
            let expected_remaining = admit_count - step;
            let rel = index.release(&scope_a, &digest, &secrets).unwrap();
            prop_assert_eq!(
                rel,
                Released::StillReferenced {
                    remaining: expected_remaining
                }
            );
            prop_assert!(!rel.is_last_reference());
            prop_assert_eq!(rel.remaining(), expected_remaining);
            let elig = deletion_eligibility(&index, &key, &authority, &canonical);
            prop_assert_eq!(
                elig,
                DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
            );
            prop_assert_eq!(elig.block(), Some(DeletionBlock::StillReferenced));
        }

        let final_rel = index.release(&scope_a, &digest, &secrets).unwrap();
        prop_assert_eq!(final_rel, Released::LastReference { key });
        prop_assert!(final_rel.is_last_reference());
        prop_assert_eq!(final_rel.remaining(), 0);
        prop_assert!(index.is_empty());
        prop_assert_eq!(
            index.release(&scope_a, &digest, &secrets).unwrap_err(),
            DedupError::UnknownObject
        );

        // Unproven authority blocks deletion with DeletionDisabled.
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &authority, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
        );
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();
        // Proven authority with unregistered canonical blocks with NotLive.
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &authority, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::NotLive)
        );
        authority.register(canonical).unwrap();
        let eligible = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert!(eligible.is_eligible());
        prop_assert!(!eligible.is_blocked());
        prop_assert_eq!(eligible.block(), None);
    }

    #[test]
    fn prop_content_store_ingest_roundtrip_dedup_and_range_boundaries(
        payload in prop::collection::vec(any::<u8>(), 0..=2048),
        raw_start in 0u64..=2500u64,
        raw_end in 0u64..=2500u64,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            let store = ContentStore::new(
                MemoryBlobBackend::new(),
                ContentStoreConfig {
                    policy: ParsePolicy::ALL,
                    max_object_bytes: DEFAULT_MAX_OBJECT_BYTES,
                },
            );
            let cid = raw_content_id(&payload);
            let len = payload.len() as u64;

            // Truncated stream fails without committing.
            let trunc_err = store
                .ingest(&cid, len.saturating_add(1), io::Cursor::new(payload.clone()))
                .await
                .unwrap_err();
            assert_eq!(trunc_err.class(), "truncated");
            assert_eq!(store.backend().len(), 0);

            // Overlong stream (for non-empty payload) fails without committing.
            if len > 0 {
                let over_err = store
                    .ingest(&cid, len - 1, io::Cursor::new(payload.clone()))
                    .await
                    .unwrap_err();
                assert_eq!(over_err.class(), "overlong");
                assert_eq!(store.backend().len(), 0);

                // Digest mismatch fails without committing.
                let mut mutated = payload.clone();
                mutated[0] ^= 0x55;
                let bad_cid = raw_content_id(&mutated);
                let mis_err = store
                    .ingest(&bad_cid, len, io::Cursor::new(payload.clone()))
                    .await
                    .unwrap_err();
                assert_eq!(mis_err.class(), "digest_mismatch");
                assert_eq!(store.backend().len(), 0);
            }

            // Resource limit check when cap is below declared length.
            if len > 0 {
                let capped = ContentStore::new(
                    MemoryBlobBackend::new(),
                    ContentStoreConfig {
                        policy: ParsePolicy::ALL,
                        max_object_bytes: len - 1,
                    },
                );
                let lim_err = capped
                    .ingest(&cid, len, io::Cursor::new(payload.clone()))
                    .await
                    .unwrap_err();
                assert_eq!(lim_err.class(), "resource_limit");
                assert_eq!(capped.backend().len(), 0);
            }

            // Valid ingest commits once; repeat ingest deduplicates (`newly_stored == false`).
            let first = store
                .ingest(&cid, len, io::Cursor::new(payload.clone()))
                .await
                .unwrap();
            assert!(first.newly_stored);
            assert_eq!(first.id, cid);
            assert_eq!(first.bytes, len);

            let second = store
                .ingest(&cid, len, io::Cursor::new(payload.clone()))
                .await
                .unwrap();
            assert!(!second.newly_stored);
            assert_eq!(second.id, cid);
            assert_eq!(store.backend().len(), 1);
            assert!(store.contains(&cid).await.unwrap());
            assert_eq!(store.get(&cid).await.unwrap(), Some(payload.clone()));

            // Byte-range read matches exact clamped slice semantics.
            let mut stream = store
                .read_range(&cid, raw_start, raw_end)
                .await
                .unwrap()
                .unwrap();
            let mut gathered = Vec::new();
            while let Some(chunk) = stream.next().await {
                gathered.extend_from_slice(&chunk.unwrap());
            }
            let expected: &[u8] = if raw_start >= raw_end || raw_start >= len {
                &[]
            } else {
                let s = usize::try_from(raw_start).unwrap();
                let e = usize::try_from(raw_end.min(len)).unwrap();
                &payload[s..e]
            };
            assert_eq!(gathered.as_slice(), expected);
        });
    }

    #[test]
    fn prop_xmod_content_store_dedup_and_blob_migration_plan_abort_invariants(
        payload in prop::collection::vec(any::<u8>(), 1..=512),
        logical_byte in 1u8..=250u8,
        nonce in 1u8..=250u8,
        valid_reason in "[A-Za-z0-9 _.-]{1,64}",
    ) {
        prop_assume!(!valid_reason.trim().is_empty());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("xmod_migration.redb");
        let author = SigningKey::from_bytes(&[0x11; 32]);
        let operator = SigningKey::from_bytes(&[0x22; 32]);
        let empty_issuers = BTreeSet::new();
        let policy_ctx = BlobMigrationPolicyContext {
            authorized_policy_issuers: &empty_issuers,
            min_policy_epoch: 1,
        };

        let src = make_plaintext_blob(logical_byte, &payload, &author);
        let plan = make_tenant_migration_plan(nonce, &src, 42, "eu-west", &operator);
        let plan_id = plan.plan_id().unwrap();

        // 1. ContentStore ingest + DedupIndex admission share the same content digest.
        let content_store = ContentStore::new(MemoryBlobBackend::new(), ContentStoreConfig::default());
        rt.block_on(async {
            let ing = content_store
                .ingest(&src.blob.content_id, payload.len() as u64, io::Cursor::new(payload.clone()))
                .await
                .unwrap();
            assert!(ing.newly_stored);
            assert_eq!(ing.id, src.blob.content_id);
        });

        let tenant = tenant_from_hex_char('a');
        let jur = Jurisdiction("eu-west".to_owned());
        let mut secrets = SecretTable::default();
        secrets.insert(tenant.clone(), jur.clone(), ScopeSecret::new([0x77; 32]));
        let mut dedup = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = dedup
            .admit(
                &DedupScope::Tenant {
                    tenant,
                    jurisdiction: jur,
                },
                src.blob.content_id.digest(),
                &secrets,
            )
            .unwrap();
        prop_assert!(admitted.is_stored());

        // 2. Persist source blob and plan migration; verify migration pins are active.
        let blob_store = BlobObjectStore::open(&db_path).unwrap();
        blob_store.put_with_bytes(&src, &payload).unwrap();
        let planned = blob_store
            .migrations()
            .plan_migration(&plan, None, &policy_ctx, 100)
            .unwrap();
        prop_assert_eq!(planned.state, MigrationState::Planned);
        prop_assert!(blob_store.migrations().is_blob_pinned_by_migration(&src.id).unwrap());
        prop_assert!(
            blob_store
                .migrations()
                .is_content_pinned_by_migration(&src.blob.content_id)
                .unwrap()
        );

        // 3. Invalid abort reasons (blank, overlong, control byte) must fail closed.
        let overlong_reason = "x".repeat(MAX_ABORT_REASON_BYTES + 1);
        for bad_reason in ["", "   ", overlong_reason.as_str(), "bad\nreason", "bad\x7freason"] {
            let err = blob_store
                .migrations()
                .abort_migration(&plan_id, bad_reason, 150)
                .unwrap_err();
            prop_assert!(matches!(err, BlobMigrationStoreError::InvalidAbortReason));
        }
        prop_assert!(blob_store.migrations().is_blob_pinned_by_migration(&src.id).unwrap());

        // 4. Valid abort releases migration pins while leaving source blob and dedup intact.
        let aborted = blob_store
            .migrations()
            .abort_migration(&plan_id, &valid_reason, 200)
            .unwrap();
        prop_assert_eq!(aborted.state, MigrationState::Aborted);
        prop_assert_eq!(aborted.abort_reason.as_deref(), Some(valid_reason.as_str()));
        prop_assert!(!blob_store.migrations().is_blob_pinned_by_migration(&src.id).unwrap());
        prop_assert!(
            !blob_store
                .migrations()
                .is_content_pinned_by_migration(&src.blob.content_id)
                .unwrap()
        );
        prop_assert!(blob_store.has_object(&src.id).unwrap());
        prop_assert!(blob_store.has_payload(&src.blob.content_id).unwrap());
        prop_assert_eq!(dedup.references(&admitted.key()), 1);
    }
}

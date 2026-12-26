//! Cross-crate black-box integration suite for `IDEA-0654` / `IDEA-0450`
//! (blob AEAD re-encryption, COAF cross-tenant isolation, dedup-tier promotion,
//! signed residency waivers, ACID migration persistence) and `IDEA-0519`
//! (partition-safe blob GC pins, Cliff 4 multi-peer delayed healing, and
//! deterministic monotonic clock fencing).
//!
//! Exercises 10 end-to-end black-box scenarios combining
//! `id_core::graph::blob_migration`, `id_store::blob_object_store`,
//! `id_store::blob_migration`, and `id_store::graph_gc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobKeyMaterial, BlobMigrationArtifacts, BlobMigrationError,
    BlobMigrationExecutor, BlobMigrationKeyPair, BlobMigrationPayloads, BlobMigrationPlan,
    BlobMigrationPlanPayload, BlobMigrationPolicyContext, BlobMigrationReceipt,
    MIGRATION_PLAN_SIGNING_DOMAIN, ResidencyRelation, ResidencyWaiver, ResidencyWaiverPayload,
    derive_coaf_locator, open_blob_payload, verify_blob_migration_with_payloads,
    verify_migration_public_key,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::graph::term::ObjectRef;
use id_core::graph::version::HeadView;
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_migration::{BlobMigrationStoreError, UnpinSourceOutcome};
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{
    BlobGcBarrierError, BlobGcError, BlobObjectId, PartitionGcBarrier, PeerReplicaId, PinHoldReason,
};
use proptest::prelude::*;
use tempfile::tempdir;

/// All 8 canonical compressed Ed25519 small-order torsion keys (`E[8]`).
const EIGHT_TORSION_KEYS: [[u8; 32]; 8] = [
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x05,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0x7a,
    ],
    [
        0xec, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0xfa,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x80,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x85,
    ],
];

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

fn make_blob(
    logical: u8,
    bytes: &[u8],
    media_type: &str,
    residency_scope: BlobResidencyScope,
    signer: &SigningKey,
) -> OpenedBlobObject {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: media_type.to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope,
        metadata: None,
    }
    .sign(LogicalGraphId::new([3u8; 32]), "e2e", "author", signer)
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
            reason: "e2e migration plan".to_owned(),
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
            reason: "authorized policy residency shift".to_owned(),
        },
        issuer,
    )
    .unwrap()
}

#[test]
fn e2e_01_aead_key_epoch_rotation_chain_and_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("e2e_01.redb");
    let author = key(1);
    let op = key(2);
    let exec_key = key(3);
    let empty = BTreeSet::new();
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "e2e-exec",
        signing_key: &exec_key,
    };

    let plaintext = b"classified graph attachment payload across four epochs";
    let v0 = make_blob(
        1,
        plaintext,
        "application/pdf",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let tier = tenant_tier(100, "eu-west");
    let res = scoped(&["eu-west"]);
    let k_plain = BlobKeyMaterial::plaintext();
    let k_t1 = BlobKeyMaterial::keyed_tenant_aead(100, 1, [0x11; 32]).unwrap();
    let k_t2 = BlobKeyMaterial::keyed_tenant_aead(100, 2, [0x22; 32]).unwrap();
    let grp_key_1 = BlobKeyMaterial::group_e2ee([0x77; 32], 1, [0x33; 32]).unwrap();
    let grp_key_2 = BlobKeyMaterial::group_e2ee([0x77; 32], 2, [0x44; 32]).unwrap();

    let v4_id;
    let v4_payload_cid;
    let p4;
    let r4;
    let v3_id;
    {
        let store = BlobObjectStore::open(&path).unwrap();
        store.put_with_bytes(&v0, plaintext).unwrap();

        let p1 = make_plan(
            1,
            &v0,
            BlobDeduplicationTier::LocalSingleUserPlaintext,
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            tier.clone(),
            res.clone(),
            &op,
        );
        let r1 = store
            .migrations()
            .execute_migration(
                &p1,
                None,
                &ctx,
                &BlobMigrationKeyPair {
                    source_key: &k_plain,
                    target_key: &k_t1,
                },
                &executor,
                10,
            )
            .unwrap();
        let v1 = store
            .get_object(&r1.payload.target_object_id)
            .unwrap()
            .unwrap();

        // Same-epoch rotation k1 -> k1 refused!
        assert_eq!(
            BlobMigrationPlan::sign(
                BlobMigrationPlanPayload {
                    v: BLOB_MIGRATION_WIRE_VERSION,
                    plan_nonce: [99; 16],
                    logical_id: v1.blob.logical_id,
                    source_object_id: v1.id,
                    source_content_id: v1.blob.content_id,
                    source_encryption: v1.blob.encryption,
                    target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
                    source_tier: tier.clone(),
                    target_tier: tier.clone(),
                    source_residency: res.clone(),
                    target_residency: res.clone(),
                    operator_pk: op.verifying_key().to_bytes(),
                    reason: "illegal same epoch".to_owned(),
                },
                &op,
            ),
            Err(BlobMigrationError::EpochNotMonotonic {
                source_epoch: 1,
                target_epoch: 1
            })
        );

        let p2 = make_plan(
            2,
            &v1,
            tier.clone(),
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
            tier.clone(),
            res.clone(),
            &op,
        );
        let r2 = store
            .migrations()
            .execute_migration(
                &p2,
                None,
                &ctx,
                &BlobMigrationKeyPair {
                    source_key: &k_t1,
                    target_key: &k_t2,
                },
                &executor,
                20,
            )
            .unwrap();
        let v2 = store
            .get_object(&r2.payload.target_object_id)
            .unwrap()
            .unwrap();
        assert_ne!(v2.blob.content_id, v1.blob.content_id);

        // Epoch regression k2 -> k1 refused!
        assert_eq!(
            BlobMigrationPlan::sign(
                BlobMigrationPlanPayload {
                    v: BLOB_MIGRATION_WIRE_VERSION,
                    plan_nonce: [98; 16],
                    logical_id: v2.blob.logical_id,
                    source_object_id: v2.id,
                    source_content_id: v2.blob.content_id,
                    source_encryption: v2.blob.encryption,
                    target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
                    source_tier: tier.clone(),
                    target_tier: tier.clone(),
                    source_residency: res.clone(),
                    target_residency: res.clone(),
                    operator_pk: op.verifying_key().to_bytes(),
                    reason: "illegal epoch regression".to_owned(),
                },
                &op,
            ),
            Err(BlobMigrationError::EpochRegression {
                source_epoch: 2,
                target_epoch: 1
            })
        );

        let p3 = make_plan(
            3,
            &v2,
            tier.clone(),
            BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
            tier.clone(),
            res.clone(),
            &op,
        );
        let r3 = store
            .migrations()
            .execute_migration(
                &p3,
                None,
                &ctx,
                &BlobMigrationKeyPair {
                    source_key: &k_t2,
                    target_key: &grp_key_1,
                },
                &executor,
                30,
            )
            .unwrap();
        let v3 = store
            .get_object(&r3.payload.target_object_id)
            .unwrap()
            .unwrap();
        v3_id = v3.id;

        p4 = make_plan(
            4,
            &v3,
            tier.clone(),
            BlobEncryptionProfile::GroupE2ee { group_epoch: 2 },
            tier.clone(),
            res,
            &op,
        );
        r4 = store
            .migrations()
            .execute_migration(
                &p4,
                None,
                &ctx,
                &BlobMigrationKeyPair {
                    source_key: &grp_key_1,
                    target_key: &grp_key_2,
                },
                &executor,
                40,
            )
            .unwrap();
        v4_id = r4.payload.target_object_id;
        v4_payload_cid = r4.payload.target_content_id;
        assert_ne!(v4_payload_cid, v3.blob.content_id);
        assert_eq!(store.succeeds_edges().unwrap().len(), 4);
    }

    // Durable reopen verification: DAG head, full payload decryption, and zero-key/payload audit.
    let reopened = BlobObjectStore::open(&path).unwrap();
    assert_eq!(
        reopened.heads_of(&v0.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(v4_id))
    );
    let v3_obj = reopened.get_object(&v3_id).unwrap().unwrap();
    let v4_obj = reopened.get_object(&v4_id).unwrap().unwrap();
    let v3_bytes = reopened
        .get_verified_bytes(&v3_obj.blob.content_id)
        .unwrap()
        .unwrap();
    let v4_bytes = reopened
        .get_verified_bytes(&v4_payload_cid)
        .unwrap()
        .unwrap();
    let edge4 = reopened
        .succeeds_edges()
        .unwrap()
        .into_iter()
        .find(|e| e.from == v3_id && e.to == v4_id)
        .unwrap();
    verify_blob_migration_with_payloads(
        &p4,
        None,
        &ctx,
        &BlobMigrationArtifacts {
            source: &v3_obj,
            target: &v4_obj,
            succeeds_edge: &edge4,
            receipt: &r4,
        },
        &BlobMigrationPayloads {
            source_payload_bytes: &v3_bytes,
            target_payload_bytes: &v4_bytes,
        },
        &BlobMigrationKeyPair {
            source_key: &grp_key_1,
            target_key: &grp_key_2,
        },
    )
    .unwrap();
    let recovered = open_blob_payload(
        &v4_bytes,
        &grp_key_2,
        &id_core::graph::blob_migration::BlobSealContext {
            logical_id: v4_obj.blob.logical_id,
            media_type: &v4_obj.blob.media_type,
            encryption: v4_obj.blob.encryption,
            tier: &tier,
            residency_scope: &v4_obj.blob.residency_scope,
        },
    )
    .unwrap();
    assert_eq!(recovered, plaintext);
}

#[test]
fn e2e_02_coaf_cross_tenant_group_isolation_and_dedup_tier_promotion() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_02.redb")).unwrap();
    let author = key(10);
    let op = key(11);
    let exec_key = key(12);
    let empty = BTreeSet::new();
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    let bytes = b"identical sensitive payload across tenants and groups";
    let pt_cid = raw_content_id(bytes);
    let s1 = make_blob(
        10,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let s2 = make_blob(
        11,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let s3 = make_blob(
        12,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let s4 = make_blob(
        13,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    for s in [&s1, &s2, &s3, &s4] {
        store.put_with_bytes(s, bytes).unwrap();
    }

    let same_raw_key = [0x99u8; 32];
    let t1 = tenant_tier(1, "eu-west");
    let t2 = tenant_tier(2, "eu-west");
    let res = scoped(&["eu-west"]);
    let kt1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, same_raw_key).unwrap();
    let kt2 = BlobKeyMaterial::keyed_tenant_aead(2, 1, same_raw_key).unwrap();
    let kg1 = BlobKeyMaterial::group_e2ee([0xA1; 32], 1, same_raw_key).unwrap();
    let kg2 = BlobKeyMaterial::group_e2ee([0xA2; 32], 1, same_raw_key).unwrap();

    let r_t1 = store
        .migrations()
        .execute_migration(
            &make_plan(
                1,
                &s1,
                BlobDeduplicationTier::LocalSingleUserPlaintext,
                BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
                t1.clone(),
                res.clone(),
                &op,
            ),
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &kt1,
            },
            &executor,
            10,
        )
        .unwrap();
    let r_t2 = store
        .migrations()
        .execute_migration(
            &make_plan(
                2,
                &s2,
                BlobDeduplicationTier::LocalSingleUserPlaintext,
                BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
                t2.clone(),
                res.clone(),
                &op,
            ),
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &kt2,
            },
            &executor,
            11,
        )
        .unwrap();
    let rcpt_grp1 = store
        .migrations()
        .execute_migration(
            &make_plan(
                3,
                &s3,
                BlobDeduplicationTier::LocalSingleUserPlaintext,
                BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
                t1.clone(),
                res.clone(),
                &op,
            ),
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &kg1,
            },
            &executor,
            12,
        )
        .unwrap();
    let rcpt_grp2 = store
        .migrations()
        .execute_migration(
            &make_plan(
                4,
                &s4,
                BlobDeduplicationTier::LocalSingleUserPlaintext,
                BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
                t1.clone(),
                res,
                &op,
            ),
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &kg2,
            },
            &executor,
            13,
        )
        .unwrap();

    // All 4 encrypted target ContentIds MUST be pairwise distinct (zero cross-tenant/group dedup).
    let cids: BTreeSet<[u8; 32]> = [
        *r_t1.payload.target_content_id.digest(),
        *r_t2.payload.target_content_id.digest(),
        *rcpt_grp1.payload.target_content_id.digest(),
        *rcpt_grp2.payload.target_content_id.digest(),
    ]
    .into_iter()
    .collect();
    assert_eq!(cids.len(), 4);
    assert_ne!(
        t1.dedup_partition_key(&r_t1.payload.target_content_id),
        t2.dedup_partition_key(&r_t2.payload.target_content_id)
    );
    assert_ne!(
        derive_coaf_locator(&kt1, &t1, s1.blob.logical_id, pt_cid).unwrap(),
        derive_coaf_locator(&kt2, &t2, s1.blob.logical_id, pt_cid).unwrap()
    );
    assert_ne!(
        derive_coaf_locator(&kg1, &t1, s1.blob.logical_id, pt_cid).unwrap(),
        derive_coaf_locator(&kg2, &t1, s1.blob.logical_id, pt_cid).unwrap()
    );

    // LocalSingleUserPlaintext -> PublicImmutablePlaintext succeeds for Unscoped, distinct EnvelopeId!
    let pub_src = make_blob(
        14,
        b"public readme",
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    store.put_with_bytes(&pub_src, b"public readme").unwrap();
    let pub_plan = make_plan(
        5,
        &pub_src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::PublicImmutablePlaintext,
        BlobResidencyScope::Unscoped,
        &op,
    );
    let pub_rcpt = store
        .migrations()
        .execute_migration(
            &pub_plan,
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &BlobKeyMaterial::plaintext(),
            },
            &executor,
            14,
        )
        .unwrap();
    assert_ne!(pub_rcpt.payload.target_object_id, pub_src.id);
    assert_eq!(
        store.heads_of(&pub_src.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(pub_rcpt.payload.target_object_id))
    );
}

#[test]
fn e2e_03_residency_tightening_vs_widening_refusal_vs_signed_waiver() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_03.redb")).unwrap();
    let author = key(20);
    let op = key(21);
    let exec_key = key(22);
    let issuer = key(23);
    let rogue = key(24);
    let mut authorized = BTreeSet::new();
    authorized.insert(issuer.verifying_key().to_bytes());
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &authorized,
        min_policy_epoch: 3,
    };
    let plain_keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &BlobKeyMaterial::plaintext(),
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    let bytes = b"regulated sovereignty payload";
    let src = make_blob(
        20,
        bytes,
        "text/plain",
        scoped(&["eu-west", "us-east"]),
        &author,
    );
    store.put_with_bytes(&src, bytes).unwrap();

    // 1. Tightening {"eu-west", "us-east"} -> {"eu-west"} succeeds with waiver = None.
    let tighten_plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west"]),
        &op,
    );
    let r_tight = store
        .migrations()
        .execute_migration(&tighten_plan, None, &ctx, &plain_keys, &executor, 10)
        .unwrap();
    assert_eq!(r_tight.payload.waiver_id, None);
    let eu_only = store
        .get_object(&r_tight.payload.target_object_id)
        .unwrap()
        .unwrap();

    // 2. Disjoint shift {"eu-west"} -> {"us-east"} FAILS CLOSED without waiver, rogue issuer, stale epoch, or mismatched plan.
    let shift_plan = make_plan(
        2,
        &eu_only,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["us-east"]),
        &op,
    );
    assert!(matches!(
        store
            .migrations()
            .execute_migration(&shift_plan, None, &ctx, &plain_keys, &executor, 20),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::ResidencyWideningRequiresWaiver {
                relation: ResidencyRelation::Incomparable
            }
        ))
    ));
    let rogue_w = make_waiver(1, 3, &shift_plan, &rogue);
    assert!(matches!(
        store.migrations().execute_migration(
            &shift_plan,
            Some(&rogue_w),
            &ctx,
            &plain_keys,
            &executor,
            21
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::UnauthorizedWaiverIssuer
        ))
    ));
    let stale_w = make_waiver(2, 2, &shift_plan, &issuer);
    assert!(matches!(
        store.migrations().execute_migration(
            &shift_plan,
            Some(&stale_w),
            &ctx,
            &plain_keys,
            &executor,
            22
        ),
        Err(BlobMigrationStoreError::Migration(
            BlobMigrationError::StalePolicyEpoch {
                waiver_epoch: 2,
                min_policy_epoch: 3
            }
        ))
    ));

    // 3. Exact authorized policy-issuer waiver succeeds and records waiver_id!
    let valid_w = make_waiver(3, 3, &shift_plan, &issuer);
    let r_shift = store
        .migrations()
        .execute_migration(
            &shift_plan,
            Some(&valid_w),
            &ctx,
            &plain_keys,
            &executor,
            30,
        )
        .unwrap();
    assert_eq!(
        r_shift.payload.waiver_id,
        Some(valid_w.waiver_id().unwrap())
    );
    let us_only = store
        .get_object(&r_shift.payload.target_object_id)
        .unwrap()
        .unwrap();
    assert_eq!(us_only.blob.residency_scope, scoped(&["us-east"]));
}

#[test]
fn e2e_04_crash_abort_recovery_and_idempotent_replay() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("e2e_04.redb");
    let author = key(30);
    let op = key(31);
    let exec_key = key(32);
    let empty = BTreeSet::new();
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };
    let bytes = b"crash safe recovery bytes";
    let src = make_blob(
        30,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let tier = tenant_tier(7, "eu-west");
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(7, 1, [0x71; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let plan_abort = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &op,
    );
    let plan_recover = make_plan(
        2,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &op,
    );
    let pid_abort = plan_abort.plan_id().unwrap();
    let pid_recover = plan_recover.plan_id().unwrap();

    // Stage plan_abort, simulate crash/reopen, abort it -> source & explicit pin untouched!
    {
        let store = BlobObjectStore::open(&path).unwrap();
        store.put_with_bytes(&src, bytes).unwrap();
        store.pin_content(&src.blob.content_id, "keep-me").unwrap();
        store
            .migrations()
            .plan_migration(&plan_abort, None, &ctx, 10)
            .unwrap();
        store
            .migrations()
            .stage_migration(&pid_abort, &ctx, &keys, &executor, 15)
            .unwrap();
    }
    {
        let store = BlobObjectStore::open(&path).unwrap();
        assert_eq!(store.list_objects().unwrap().len(), 1);
        store
            .migrations()
            .abort_migration(&pid_abort, "operator rollback", 20)
            .unwrap();
        assert_eq!(
            store.list_pins_for_content(&src.blob.content_id).unwrap(),
            vec!["keep-me".to_owned()]
        );

        // Now plan & stage plan_recover, simulate crash/reopen, then recover via execute_migration.
        store
            .migrations()
            .plan_migration(&plan_recover, None, &ctx, 30)
            .unwrap();
        store
            .migrations()
            .stage_migration(&pid_recover, &ctx, &keys, &executor, 35)
            .unwrap();
    }
    {
        let store = BlobObjectStore::open(&path).unwrap();
        let r1 = store
            .migrations()
            .execute_migration(&plan_recover, None, &ctx, &keys, &executor, 40)
            .unwrap();
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
        assert_eq!(
            store.migrations().unpin_source(&pid_recover, 50).unwrap(),
            UnpinSourceOutcome::Unpinned
        );
        // Replay after SourceUnpinned yields byte-identical receipt and zero duplicate edges.
        let r2 = store
            .migrations()
            .execute_migration(&plan_recover, None, &ctx, &keys, &executor, 60)
            .unwrap();
        assert_eq!(
            r1.to_canonical_cbor().unwrap(),
            r2.to_canonical_cbor().unwrap()
        );
        assert_eq!(store.succeeds_edges().unwrap().len(), 1);
    }
}

#[test]
fn e2e_05_active_migration_gc_pin_lifecycle_all_four_states() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_05.redb")).unwrap();
    let author = key(40);
    let op = key(41);
    let exec_key = key(42);
    let empty = BTreeSet::new();
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };
    let bytes = b"four-state migration pin lifecycle bytes";
    let src = make_blob(
        40,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    store.put_with_bytes(&src, bytes).unwrap();
    let src_gc = BlobObjectId::from_envelope_id(src.id).unwrap();

    let peer = PeerReplicaId::new("peer-replica").unwrap();
    let mut barrier = PartitionGcBarrier::new(1_000, [peer.clone()]);
    barrier.add_live_reference(src_gc, "root:v0").unwrap();

    let tier = tenant_tier(21, "eu-west");
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(21, 1, [0x21; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &op,
    );
    let pid = plan.plan_id().unwrap();

    // State 1: Planned
    store
        .migrations()
        .plan_migration(&plan, None, &ctx, 100)
        .unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&pid, &mut barrier, 10, None, 100)
        .unwrap();
    let rep1 = store.execute_gc_sweep(&mut barrier, 999_999).unwrap();
    assert_eq!(rep1.objects_collected, 0);
    assert!(
        rep1.retained[0]
            .reasons
            .contains(&PinHoldReason::ActiveMigration)
    );
    assert!(
        rep1.retained[0]
            .reasons
            .contains(&PinHoldReason::LineageSuccessorPending)
    );

    // State 2: Staged
    store
        .migrations()
        .stage_migration(&pid, &ctx, &keys, &executor, 200)
        .unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&pid, &mut barrier, 10, None, 200)
        .unwrap();
    let rep2 = store.execute_gc_sweep(&mut barrier, 999_999).unwrap();
    assert_eq!(rep2.objects_collected, 0);
    assert!(
        rep2.retained[0]
            .reasons
            .contains(&PinHoldReason::ActiveMigration)
    );

    // State 3: Committed (BOTH source and target held!)
    let rcpt = store
        .migrations()
        .commit_migration(&pid, &ctx, 300)
        .unwrap();
    let dst_gc = BlobObjectId::from_envelope_id(rcpt.payload.target_object_id).unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&pid, &mut barrier, 10, None, 300)
        .unwrap();
    let rep3 = store.execute_gc_sweep(&mut barrier, 999_999).unwrap();
    assert_eq!(rep3.objects_collected, 0);
    assert_eq!(rep3.retained_count, 2);
    for id in [src_gc, dst_gc] {
        let entry = rep3.retained.iter().find(|r| r.blob_id == id).unwrap();
        assert!(entry.reasons.contains(&PinHoldReason::ActiveMigration));
        assert!(
            entry
                .reasons
                .contains(&PinHoldReason::LineageSuccessorPending)
        );
    }

    // State 4: SourceUnpinned -> held strictly by UnacknowledgedReplicaFrontier + TombstoneGraceWindow!
    store.migrations().unpin_source(&pid, 400).unwrap();
    store
        .migrations()
        .sync_barrier_for_migration(&pid, &mut barrier, 10, Some("root:v0"), 400)
        .unwrap();
    let rep4 = store.execute_gc_sweep(&mut barrier, 500).unwrap();
    assert_eq!(rep4.objects_collected, 0);
    let src_entry = rep4.retained.iter().find(|r| r.blob_id == src_gc).unwrap();
    assert!(!src_entry.reasons.contains(&PinHoldReason::ActiveMigration));
    assert!(
        src_entry
            .reasons
            .contains(&PinHoldReason::TombstoneGraceWindow)
    );
    assert!(
        src_entry
            .reasons
            .contains(&PinHoldReason::UnacknowledgedReplicaFrontier)
    );

    // Peer acks epoch 10 + grace window elapses (400 + 1000 = 1400) -> source collected!
    barrier.record_peer_frontier_ack(&peer, 10).unwrap();
    let rep_final = store.execute_gc_sweep(&mut barrier, 1_400).unwrap();
    assert_eq!(rep_final.collected_blobs, vec![src_gc]);
    assert_eq!(rep_final.payloads_deleted, 1);
    assert_eq!(rep_final.bytes_collected, bytes.len() as u64);
    assert!(!store.has_object(&src.id).unwrap());
    assert!(store.has_object(&rcpt.payload.target_object_id).unwrap());
    assert_eq!(
        store.heads_of(&src.blob.logical_id, None).unwrap(),
        HeadView::Single(ObjectRef::Envelope(rcpt.payload.target_object_id))
    );
}

#[test]
fn e2e_06_cliff4_multi_peer_partition_and_delayed_healing() {
    let dir = tempdir().unwrap();
    let store_a = BlobObjectStore::open(dir.path().join("host_a.redb")).unwrap();
    let store_b = BlobObjectStore::open(dir.path().join("host_b.redb")).unwrap();
    let author = key(50);

    let x_bytes = b"blob X still referenced on partitioned host-b";
    let y_bytes = b"blob Y genuinely orphaned across all hosts";
    let blob_x = make_blob(
        50,
        x_bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let blob_y = make_blob(
        51,
        y_bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let x_gc = BlobObjectId::from_envelope_id(blob_x.id).unwrap();
    let y_gc = BlobObjectId::from_envelope_id(blob_y.id).unwrap();

    for store in [&store_a, &store_b] {
        store.put_with_bytes(&blob_x, x_bytes).unwrap();
        store.put_with_bytes(&blob_y, y_bytes).unwrap();
    }

    let host_b = PeerReplicaId::new("host-b").unwrap();
    let backstop = PeerReplicaId::new("hosted-backstop").unwrap();
    let mut barrier_a = PartitionGcBarrier::new(500, [host_b.clone(), backstop.clone()]);
    barrier_a.add_live_reference(x_gc, "host-a:doc-x").unwrap();
    barrier_a.add_live_reference(y_gc, "host-a:doc-y").unwrap();
    barrier_a.record_peer_frontier_ack(&host_b, 1).unwrap();
    barrier_a.record_peer_frontier_ack(&backstop, 1).unwrap();

    // Network partition begins: host-b goes offline at epoch 1.
    // host-a retracts both X and Y at epoch 2, t = 1_000 (backstop acks epoch 2, host-b does NOT).
    assert!(barrier_a.remove_live_reference(x_gc, "host-a:doc-x"));
    assert!(barrier_a.remove_live_reference(y_gc, "host-a:doc-y"));
    barrier_a.tombstone_blob(x_gc, 1_000, 2).unwrap();
    barrier_a.tombstone_blob(y_gc, 1_000, 2).unwrap();
    barrier_a.record_peer_frontier_ack(&backstop, 2).unwrap();

    // Mid-partition GC sweeps far past tombstone_grace_ms (t = 100_000): ZERO premature collection!
    let mid_report = store_a.execute_gc_sweep(&mut barrier_a, 100_000).unwrap();
    assert_eq!(mid_report.objects_collected, 0);
    assert_eq!(mid_report.retained_count, 2);
    for entry in &mid_report.retained {
        assert!(
            entry
                .reasons
                .contains(&PinHoldReason::UnacknowledgedReplicaFrontier)
        );
        assert!(
            entry
                .pins
                .iter()
                .any(|p| p.reason == PinHoldReason::UnacknowledgedReplicaFrontier
                    && p.holder == "host-b")
        );
    }

    // Partition heals: host-b replicates its live reference to X (resurrecting X and clearing its tombstone!)
    // and acknowledges frontier epoch 2 (confirming Y is unreferenced on host-b too).
    barrier_a
        .add_live_reference(x_gc, "host-b:live-ref")
        .unwrap();
    barrier_a.record_peer_frontier_ack(&host_b, 2).unwrap();

    // Post-heal sweep deletes ONLY Y, leaving X completely intact!
    let post_heal = store_a.execute_gc_sweep(&mut barrier_a, 100_000).unwrap();
    assert_eq!(post_heal.collected_blobs, vec![y_gc]);
    assert_eq!(post_heal.objects_collected, 1);
    assert_eq!(post_heal.payloads_deleted, 1);
    assert_eq!(post_heal.bytes_collected, y_bytes.len() as u64);
    assert!(store_a.get_object(&blob_y.id).unwrap().is_none());
    assert!(
        store_a
            .get_verified_bytes(&blob_y.blob.content_id)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store_a
            .get_verified_bytes(&blob_x.blob.content_id)
            .unwrap()
            .as_deref(),
        Some(x_bytes.as_slice())
    );

    // Mirror GC on host-b (which keeps X live and deletes Y) -> exact content-hash inventory equality!
    let mut barrier_b = PartitionGcBarrier::solo(500);
    barrier_b
        .add_live_reference(x_gc, "host-b:live-ref")
        .unwrap();
    barrier_b.tombstone_blob(y_gc, 1_000, 2).unwrap();
    let rep_b = store_b.execute_gc_sweep(&mut barrier_b, 100_000).unwrap();
    assert_eq!(rep_b.collected_blobs, vec![y_gc]);

    let inv_a: BTreeSet<[u8; 32]> = store_a
        .list_objects()
        .unwrap()
        .into_iter()
        .map(|e| *e.content_id.digest())
        .collect();
    let inv_b: BTreeSet<[u8; 32]> = store_b
        .list_objects()
        .unwrap()
        .into_iter()
        .map(|e| *e.content_id.digest())
        .collect();
    assert_eq!(inv_a, inv_b);
    assert_eq!(inv_a.len(), 1);
    assert!(inv_a.contains(blob_x.blob.content_id.digest()));
}

#[test]
fn e2e_07_deterministic_monotonic_clock_and_fence_edge_cases() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_07.redb")).unwrap();
    let author = key(60);
    let b1 = make_blob(
        60,
        b"clock-test-1",
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let b2 = make_blob(
        61,
        b"clock-test-2",
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    store.put_with_bytes(&b1, b"clock-test-1").unwrap();
    store.put_with_bytes(&b2, b"clock-test-2").unwrap();
    let id1 = BlobObjectId::from_envelope_id(b1.id).unwrap();
    let id2 = BlobObjectId::from_envelope_id(b2.id).unwrap();

    // 1. Clock regression fails closed even when grace == 0.
    let mut zero_grace = PartitionGcBarrier::solo(0);
    zero_grace.tombstone_blob(id1, 1_000, 1).unwrap();
    assert_eq!(
        store
            .plan_gc_sweep(&zero_grace, 999)
            .unwrap()
            .collectible
            .len(),
        0
    );
    assert_eq!(
        store
            .plan_gc_sweep(&zero_grace, 1_000)
            .unwrap()
            .collectible
            .len(),
        1
    );

    // 2. Exact grace - 1 vs grace boundary + overflow near u64::MAX + peer epoch regression.
    let peer = PeerReplicaId::new("peer-1").unwrap();
    let mut barrier = PartitionGcBarrier::new(500, [peer.clone()]);
    barrier.record_peer_frontier_ack(&peer, 5).unwrap();
    assert_eq!(
        barrier.record_peer_frontier_ack(&peer, 4),
        Err(BlobGcBarrierError::PeerEpochRegression {
            peer: peer.clone(),
            current: 5,
            reported: 4
        })
    );
    barrier.tombstone_blob(id1, 1_000, 5).unwrap();
    barrier.tombstone_blob(id2, u64::MAX - 5, 5).unwrap();
    assert_eq!(
        store
            .plan_gc_sweep(&barrier, 1_499)
            .unwrap()
            .collectible
            .len(),
        0
    );
    let plan_1500 = store.plan_gc_sweep(&barrier, 1_500).unwrap();
    assert_eq!(plan_1500.collectible.len(), 1);
    assert_eq!(plan_1500.collectible[0].blob_id, id1);
    assert_eq!(
        store
            .plan_gc_sweep(&barrier, u64::MAX)
            .unwrap()
            .collectible
            .len(),
        1
    );

    // 3. Racing store pin_content fails execute_planned_gc_sweep with ConcurrentStoreChange!
    store
        .pin_content(&b1.blob.content_id, "late-upload-lease")
        .unwrap();
    assert!(matches!(
        store.execute_planned_gc_sweep(&mut barrier, &plan_1500),
        Err(BlobGcError::ConcurrentStoreChange { blob_id }) if blob_id == id1
    ));
    assert!(
        store
            .unpin_content(&b1.blob.content_id, "late-upload-lease")
            .unwrap()
    );

    // 4. Racing barrier mutation fails execute_planned_gc_sweep with StaleSweepPlan!
    let plan_fresh = store.plan_gc_sweep(&barrier, 1_500).unwrap();
    barrier.add_live_reference(id1, "resurrected").unwrap();
    assert!(matches!(
        store.execute_planned_gc_sweep(&mut barrier, &plan_fresh),
        Err(BlobGcError::StaleSweepPlan { .. })
    ));
}

#[test]
fn e2e_08_deduplicated_shared_payload_gc_safety_and_store_pins() {
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_08.redb")).unwrap();
    let author = key(70);
    let shared = b"deduplicated immutable bytes shared by two envelopes";
    let obj_a = make_blob(
        70,
        shared,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let obj_b = make_blob(
        71,
        shared,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let id_a = BlobObjectId::from_envelope_id(obj_a.id).unwrap();
    let id_b = BlobObjectId::from_envelope_id(obj_b.id).unwrap();

    assert!(
        store
            .put_with_bytes(&obj_a, shared)
            .unwrap()
            .newly_stored_bytes
    );
    assert!(
        !store
            .put_with_bytes(&obj_b, shared)
            .unwrap()
            .newly_stored_bytes
    );

    let mut barrier = PartitionGcBarrier::solo(100);
    barrier.add_live_reference(id_b, "sibling-live").unwrap();
    barrier.tombstone_blob(id_a, 100, 1).unwrap();

    // Collecting obj_a removes only its envelope; shared payload bytes MUST survive!
    let rep_a = store.execute_gc_sweep(&mut barrier, 200).unwrap();
    assert_eq!(rep_a.collected_blobs, vec![id_a]);
    assert_eq!(rep_a.payloads_deleted, 0);
    assert_eq!(rep_a.bytes_collected, 0);
    assert!(!store.has_object(&obj_a.id).unwrap());
    assert_eq!(
        store
            .get_verified_bytes(&obj_b.blob.content_id)
            .unwrap()
            .as_deref(),
        Some(shared.as_slice())
    );

    // Store pin_content holds obj_b via ExplicitPin even after live ref removed + tombstoned!
    store
        .pin_content(&obj_b.blob.content_id, "retention-hold")
        .unwrap();
    assert!(barrier.remove_live_reference(id_b, "sibling-live"));
    barrier.tombstone_blob(id_b, 300, 2).unwrap();
    let rep_pinned = store.execute_gc_sweep(&mut barrier, 10_000).unwrap();
    assert_eq!(rep_pinned.objects_collected, 0);
    assert!(
        rep_pinned.retained[0]
            .reasons
            .contains(&PinHoldReason::ExplicitPin)
    );

    // Unpin content -> collecting obj_b frees the shared payload cleanly!
    assert!(
        store
            .unpin_content(&obj_b.blob.content_id, "retention-hold")
            .unwrap()
    );
    let rep_b = store.execute_gc_sweep(&mut barrier, 10_000).unwrap();
    assert_eq!(rep_b.collected_blobs, vec![id_b]);
    assert_eq!(rep_b.payloads_deleted, 1);
    assert_eq!(rep_b.bytes_collected, shared.len() as u64);
    assert!(!store.has_payload(&obj_b.blob.content_id).unwrap());
}

#[test]
fn e2e_09_cryptographic_hardening_matrix() {
    let author = key(80);
    let op = key(81);
    let exec_key = key(82);
    let issuer = key(83);
    let empty = BTreeSet::new();
    let ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    // 1. All 8 canonical Ed25519 small-order torsion keys rejected!
    for weak_pk in &EIGHT_TORSION_KEYS {
        assert_eq!(
            verify_migration_public_key(weak_pk, "operator_pk"),
            Err(BlobMigrationError::WeakKey {
                field: "operator_pk"
            })
        );
    }

    // 2. Cross-domain signature confusion rejected.
    let bytes = b"crypto hardening bytes";
    let src = make_blob(
        80,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let tier = tenant_tier(55, "eu-west");
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &op,
    );
    // The unscoped-to-EU plan below tightens residency and needs no
    // waiver. Use a disjoint transition for the waiver signature check.
    let us_source = make_blob(81, bytes, "text/plain", scoped(&["us-east"]), &author);
    let shift = make_plan(
        2,
        &us_source,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west"]),
        &op,
    );
    let waiver = make_waiver(2, 1, &shift, &issuer);
    waiver.verify().unwrap();
    let mut wrong_domain_preimage = MIGRATION_PLAN_SIGNING_DOMAIN.to_vec();
    wrong_domain_preimage.extend_from_slice(&waiver.payload.to_canonical_cbor().unwrap());
    let confused = ResidencyWaiver {
        payload: waiver.payload,
        signature: issuer.sign(&wrong_domain_preimage).to_bytes(),
    };
    assert_eq!(confused.verify(), Err(BlobMigrationError::InvalidSignature));

    // 3. Explicit CBOR `null` for `waiver_id` rejected & flipped ciphertext / AAD mismatch fails AEAD!
    let dir = tempdir().unwrap();
    let store = BlobObjectStore::open(dir.path().join("e2e_09.redb")).unwrap();
    store.put_with_bytes(&src, bytes).unwrap();
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(55, 1, [0x55; 32]).unwrap();
    let rcpt = store
        .migrations()
        .execute_migration(
            &plan,
            None,
            &ctx,
            &BlobMigrationKeyPair {
                source_key: &BlobKeyMaterial::plaintext(),
                target_key: &k_dst,
            },
            &executor,
            10,
        )
        .unwrap();

    let Value::Map(mut outer) = decode_canonical(&rcpt.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected CBOR map");
    };
    for (k, v) in &mut outer {
        if *k == Value::Text("payload".to_owned())
            && let Value::Map(inner) = v
        {
            inner.push((Value::Text("waiver_id".to_owned()), Value::Null));
        }
    }
    let bad_null = encode_canonical(&Value::Map(outer)).unwrap();
    assert!(BlobMigrationReceipt::decode_canonical(&bad_null).is_err());

    let mut ct = store
        .get_verified_bytes(&rcpt.payload.target_content_id)
        .unwrap()
        .unwrap();
    let target_obj = store
        .get_object(&rcpt.payload.target_object_id)
        .unwrap()
        .unwrap();
    let good_ctx = id_core::graph::blob_migration::BlobSealContext {
        logical_id: target_obj.blob.logical_id,
        media_type: &target_obj.blob.media_type,
        encryption: target_obj.blob.encryption,
        tier: &tier,
        residency_scope: &target_obj.blob.residency_scope,
    };
    let wrong_res = scoped(&["eu-west", "us-east"]);
    let bad_aad_ctx = id_core::graph::blob_migration::BlobSealContext {
        residency_scope: &wrong_res,
        ..good_ctx.clone()
    };
    assert_eq!(
        open_blob_payload(&ct, &k_dst, &bad_aad_ctx),
        Err(BlobMigrationError::AeadDecryptionFailed)
    );
    let last = ct.len() - 1;
    ct[last] ^= 0x01;
    assert_eq!(
        open_blob_payload(&ct, &k_dst, &good_ctx),
        Err(BlobMigrationError::AeadDecryptionFailed)
    );
}

#[derive(Clone, Copy, Debug)]
enum GcOracleOp {
    AddRef(usize),
    RemoveRef(usize),
    Tombstone(usize),
    PinExplicit(usize),
    UnpinExplicit(usize),
    PinMigration(usize),
    ReleaseMigration(usize),
    PeerAck(usize, u64),
    AdvanceClock(u64),
    RegressClock(u64),
    Sweep,
}

fn arb_gc_op() -> impl Strategy<Value = GcOracleOp> {
    prop_oneof![
        (0usize..4).prop_map(GcOracleOp::AddRef),
        (0usize..4).prop_map(GcOracleOp::RemoveRef),
        (0usize..4).prop_map(GcOracleOp::Tombstone),
        (0usize..4).prop_map(GcOracleOp::PinExplicit),
        (0usize..4).prop_map(GcOracleOp::UnpinExplicit),
        (0usize..4).prop_map(GcOracleOp::PinMigration),
        (0usize..4).prop_map(GcOracleOp::ReleaseMigration),
        (0usize..2, 1u64..8).prop_map(|(p, e)| GcOracleOp::PeerAck(p, e)),
        (1u64..400).prop_map(GcOracleOp::AdvanceClock),
        (1u64..200).prop_map(GcOracleOp::RegressClock),
        Just(GcOracleOp::Sweep),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn e2e_10_proptest_partition_migration_clock_gc_safety_oracle(
        ops in proptest::collection::vec(arb_gc_op(), 1..=30),
    ) {
        let dir = tempdir().unwrap();
        let store = BlobObjectStore::open(dir.path().join("prop_gc.redb")).unwrap();
        let author = key(90);

        let peers = [
            PeerReplicaId::new("peer-0").unwrap(),
            PeerReplicaId::new("peer-1").unwrap(),
        ];
        let grace_ms = 250u64;
        let mut barrier = PartitionGcBarrier::new(grace_ms, peers.iter().cloned());

        let mut objs = Vec::new();
        let mut ids = Vec::new();
        for i in 0u8..4 {
            let payload = vec![i.wrapping_add(1); 32 + usize::from(i) * 16];
            let obj = make_blob(i + 1, &payload, "application/octet-stream", BlobResidencyScope::Unscoped, &author);
            store.put_with_bytes(&obj, &payload).unwrap();
            ids.push(BlobObjectId::from_envelope_id(obj.id).unwrap());
            objs.push(obj);
        }

        // Independent reference oracle state.
        let mut alive: BTreeSet<BlobObjectId> = ids.iter().copied().collect();
        let mut live_ref: BTreeSet<BlobObjectId> = BTreeSet::new();
        let mut explicit_pin: BTreeSet<BlobObjectId> = BTreeSet::new();
        let mut mig_pin: BTreeSet<BlobObjectId> = BTreeSet::new();
        let mut tombstones: BTreeMap<BlobObjectId, (u64, u64)> = BTreeMap::new();
        let mut peer_acks: [Option<u64>; 2] = [None, None];
        let mut now_ms: u64 = 1_000;
        let mut epoch: u64 = 1;

        for op in ops {
            match op {
                GcOracleOp::AddRef(i) => {
                    let id = ids[i];
                    if alive.contains(&id) {
                        barrier.add_live_reference(id, "oracle-ref").unwrap();
                        live_ref.insert(id);
                        tombstones.remove(&id);
                    }
                }
                GcOracleOp::RemoveRef(i) => {
                    let id = ids[i];
                    let _ = barrier.remove_live_reference(id, "oracle-ref");
                    live_ref.remove(&id);
                }
                GcOracleOp::Tombstone(i) => {
                    let id = ids[i];
                    epoch += 1;
                    let res = barrier.tombstone_blob(id, now_ms, epoch);
                    if live_ref.contains(&id) {
                        prop_assert_eq!(res, Err(BlobGcBarrierError::BlobStillReferenced(id)));
                    } else {
                        prop_assert!(res.is_ok());
                        let entry = tombstones.entry(id).or_insert((now_ms, epoch));
                        entry.0 = entry.0.max(now_ms);
                        entry.1 = entry.1.max(epoch);
                    }
                }
                GcOracleOp::PinExplicit(i) => {
                    let id = ids[i];
                    barrier.add_explicit_pin(id, "oracle-pin").unwrap();
                    explicit_pin.insert(id);
                }
                GcOracleOp::UnpinExplicit(i) => {
                    let id = ids[i];
                    let _ = barrier.remove_explicit_pin(id, "oracle-pin");
                    explicit_pin.remove(&id);
                }
                GcOracleOp::PinMigration(i) => {
                    let id = ids[i];
                    barrier
                        .pin_active_migration(format!("mig-{i}"), id, None, epoch)
                        .unwrap();
                    mig_pin.insert(id);
                }
                GcOracleOp::ReleaseMigration(i) => {
                    let id = ids[i];
                    let _ = barrier.release_active_migration(&format!("mig-{i}"));
                    mig_pin.remove(&id);
                }
                GcOracleOp::PeerAck(p, delta) => {
                    let next = peer_acks[p].unwrap_or(0).saturating_add(delta);
                    barrier.record_peer_frontier_ack(&peers[p], next).unwrap();
                    peer_acks[p] = Some(next);
                }
                GcOracleOp::AdvanceClock(dt) => {
                    now_ms = now_ms.saturating_add(dt);
                }
                GcOracleOp::RegressClock(dt) => {
                    now_ms = now_ms.saturating_sub(dt);
                }
                GcOracleOp::Sweep => {
                    // Compute exact oracle collectible set.
                    let mut oracle_collectible: BTreeSet<BlobObjectId> = BTreeSet::new();
                    for &id in &alive {
                        if live_ref.contains(&id)
                            || explicit_pin.contains(&id)
                            || mig_pin.contains(&id)
                        {
                            continue;
                        }
                        let Some(&(t_at, req_ep)) = tombstones.get(&id) else {
                            continue;
                        };
                        let grace_ok = now_ms
                            .checked_sub(t_at)
                            .is_some_and(|elapsed| elapsed >= grace_ms);
                        let peers_ok = peer_acks.iter().all(|a| a.is_some_and(|ep| ep >= req_ep));
                        if grace_ok && peers_ok {
                            oracle_collectible.insert(id);
                        }
                    }

                    let plan = store.plan_gc_sweep(&barrier, now_ms).unwrap();
                    let plan_set: BTreeSet<BlobObjectId> =
                        plan.collectible.iter().map(|e| e.blob_id).collect();
                    prop_assert_eq!(&plan_set, &oracle_collectible);

                    let report = store.execute_planned_gc_sweep(&mut barrier, &plan).unwrap();
                    let exec_set: BTreeSet<BlobObjectId> =
                        report.collected_blobs.iter().copied().collect();
                    prop_assert_eq!(&exec_set, &oracle_collectible);
                    prop_assert_eq!(report.bytes_collected, plan.estimated_bytes_reclaimable);

                    for id in &exec_set {
                        alive.remove(id);
                        tombstones.remove(id);
                    }
                    // Every remaining alive blob MUST still exist and verify in redb!
                    for (idx, &id) in ids.iter().enumerate() {
                        prop_assert_eq!(
                            store.has_object(&objs[idx].id).unwrap(),
                            alive.contains(&id)
                        );
                    }
                }
            }
        }
    }
}

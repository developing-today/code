//! Unit, adversarial, mutation-killer, and `proptest!` suites for
//! `id-core::graph::blob_migration` (`IDEA-0654`, `IDEA-0450`).

use std::collections::BTreeSet;

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{Key, KeyInit, XChaCha20Poly1305, XNonce};
use curve25519_dalek::constants::EIGHT_TORSION;
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::content_id::raw_content_id;
use crate::graph::blob_object::{
    BLOB_OBJECT_DOMAIN, BlobDeduplicationTier, BlobEncryptionProfile, BlobLineageEdge,
    BlobLineageGraph, BlobLineageKind, BlobObjectV1, BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG,
    LogicalBlobId, MAX_BLOB_BYTE_LEN, OpenedBlobObject, open_blob_object,
};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

use super::*;

fn signing_key(seed: u8) -> SigningKey {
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

fn make_plaintext_source(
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
    .sign(LogicalGraphId::new([7u8; 32]), "origin", "alice", signer)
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
    let payload = BlobMigrationPlanPayload {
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
        reason: "planned blob migration".to_owned(),
    };
    BlobMigrationPlan::sign(payload, operator).unwrap()
}

fn make_waiver(
    nonce: u8,
    policy_epoch: u64,
    plan: &BlobMigrationPlan,
    issuer: &SigningKey,
) -> ResidencyWaiver {
    let payload = ResidencyWaiverPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        waiver_nonce: [nonce; 16],
        policy_epoch,
        plan_id: plan.plan_id().unwrap(),
        logical_id: plan.payload.logical_id,
        source_object_id: plan.payload.source_object_id,
        source_residency: plan.payload.source_residency.clone(),
        target_residency: plan.payload.target_residency.clone(),
        policy_issuer_pk: issuer.verifying_key().to_bytes(),
        reason: "authorized cross-region compliance move".to_owned(),
    };
    ResidencyWaiver::sign(payload, issuer).unwrap()
}

#[test]
fn multi_hop_aead_rotation_chain_and_lineage_graph() {
    let author = signing_key(1);
    let operator = signing_key(2);
    let executor_key = signing_key(3);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "migrator-1",
        signing_key: &executor_key,
    };

    // Test both empty payload and >32 KiB multi-chunk payload.
    let mut big_payload = vec![0u8; 36_864];
    for (i, b) in big_payload.iter_mut().enumerate() {
        *b = u8::try_from(i % 251).unwrap();
    }

    for plaintext in [b"".as_slice(), big_payload.as_slice()] {
        let v0 = make_plaintext_source(
            11,
            plaintext,
            "application/octet-stream",
            scoped(&["eu-west", "us-east"]),
            &author,
        );
        let t_tier = tenant_tier(42, "eu-west");
        let k_plain = BlobKeyMaterial::plaintext();
        let k_t1 = BlobKeyMaterial::keyed_tenant_aead(42, 1, [0x11; 32]).unwrap();
        let k_t2 = BlobKeyMaterial::keyed_tenant_aead(42, 2, [0x22; 32]).unwrap();
        let grp_key_1 = BlobKeyMaterial::group_e2ee([0xAA; 32], 1, [0x33; 32]).unwrap();
        let grp_key_2 = BlobKeyMaterial::group_e2ee([0xAA; 32], 2, [0x44; 32]).unwrap();

        // Redacted Debug never prints key material.
        assert!(format!("{k_t1:?}").contains("<redacted>"));
        assert!(format!("{grp_key_1:?}").contains("<redacted>"));

        // Hop 1: Plaintext -> KeyedTenantAead(1) + residency tightening to {"eu-west"}
        let p1 = make_plan(
            1,
            &v0,
            BlobDeduplicationTier::LocalSingleUserPlaintext,
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            t_tier.clone(),
            scoped(&["eu-west"]),
            &operator,
        );
        let o1 = execute_blob_migration(
            &p1,
            None,
            &policy_ctx,
            &v0,
            plaintext,
            &BlobMigrationKeyPair {
                source_key: &k_plain,
                target_key: &k_t1,
            },
            &executor,
        )
        .unwrap();
        assert_ne!(o1.target_object.blob.content_id, v0.blob.content_id);
        assert_eq!(o1.target_payload_bytes.len(), plaintext.len() + 56);

        // Hop 2: KeyedTenantAead(1) -> KeyedTenantAead(2)
        let p2 = make_plan(
            2,
            &o1.target_object,
            t_tier.clone(),
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
            t_tier.clone(),
            scoped(&["eu-west"]),
            &operator,
        );
        let o2 = execute_blob_migration(
            &p2,
            None,
            &policy_ctx,
            &o1.target_object,
            &o1.target_payload_bytes,
            &BlobMigrationKeyPair {
                source_key: &k_t1,
                target_key: &k_t2,
            },
            &executor,
        )
        .unwrap();
        assert_ne!(
            o2.target_object.blob.content_id,
            o1.target_object.blob.content_id
        );
        assert_ne!(o2.target_payload_bytes, o1.target_payload_bytes);

        // Old epoch key fails to open new ciphertext.
        let ctx2 = BlobSealContext {
            logical_id: o2.target_object.blob.logical_id,
            media_type: &o2.target_object.blob.media_type,
            encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
            tier: &t_tier,
            residency_scope: &o2.target_object.blob.residency_scope,
        };
        let wrong_epoch_same_bytes = BlobKeyMaterial::keyed_tenant_aead(42, 2, [0x11; 32]).unwrap();
        assert_eq!(
            open_blob_payload(&o2.target_payload_bytes, &wrong_epoch_same_bytes, &ctx2),
            Err(BlobMigrationError::AeadDecryptionFailed)
        );
        assert!(matches!(
            open_blob_payload(&o2.target_payload_bytes, &k_t1, &ctx2),
            Err(BlobMigrationError::KeyMaterialMismatch { .. })
        ));

        // Hop 3: KeyedTenantAead(2) -> GroupE2ee(1) (confidentiality upgrade)
        let p3 = make_plan(
            3,
            &o2.target_object,
            t_tier.clone(),
            BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
            t_tier.clone(),
            scoped(&["eu-west"]),
            &operator,
        );
        let o3 = execute_blob_migration(
            &p3,
            None,
            &policy_ctx,
            &o2.target_object,
            &o2.target_payload_bytes,
            &BlobMigrationKeyPair {
                source_key: &k_t2,
                target_key: &grp_key_1,
            },
            &executor,
        )
        .unwrap();

        // Hop 4: GroupE2ee(1) -> GroupE2ee(2)
        let p4 = make_plan(
            4,
            &o3.target_object,
            t_tier.clone(),
            BlobEncryptionProfile::GroupE2ee { group_epoch: 2 },
            t_tier.clone(),
            scoped(&["eu-west"]),
            &operator,
        );
        let o4 = execute_blob_migration(
            &p4,
            None,
            &policy_ctx,
            &o3.target_object,
            &o3.target_payload_bytes,
            &BlobMigrationKeyPair {
                source_key: &grp_key_1,
                target_key: &grp_key_2,
            },
            &executor,
        )
        .unwrap();

        // Verify full payload round-trip and plaintext hash preservation.
        verify_blob_migration_with_payloads(
            &p4,
            None,
            &policy_ctx,
            &BlobMigrationArtifacts {
                source: &o3.target_object,
                target: &o4.target_object,
                succeeds_edge: &o4.succeeds_edge,
                receipt: &o4.receipt,
            },
            &BlobMigrationPayloads {
                source_payload_bytes: &o3.target_payload_bytes,
                target_payload_bytes: &o4.target_payload_bytes,
            },
            &BlobMigrationKeyPair {
                source_key: &grp_key_1,
                target_key: &grp_key_2,
            },
        )
        .unwrap();
        assert_eq!(
            o4.receipt.payload.plaintext_content_id,
            raw_content_id(plaintext)
        );
        assert_eq!(
            o4.receipt.payload.plaintext_byte_len,
            plaintext.len() as u64
        );

        // Full 5-version lineage chain in BlobLineageGraph.
        let mut graph = BlobLineageGraph::new();
        for obj in [
            &v0,
            &o1.target_object,
            &o2.target_object,
            &o3.target_object,
            &o4.target_object,
        ] {
            graph.register(obj).unwrap();
        }
        for edge in [
            o1.succeeds_edge.clone(),
            o2.succeeds_edge.clone(),
            o3.succeeds_edge.clone(),
            o4.succeeds_edge.clone(),
        ] {
            graph.add_edge(edge).unwrap();
        }
        assert_eq!(graph.heads(v0.blob.logical_id), vec![o4.target_object.id]);
        let mut ancestors = graph.ancestors(&o4.target_object.id);
        ancestors.sort_by_key(|id| *id.content_id().digest());
        let mut expected = vec![
            v0.id,
            o1.target_object.id,
            o2.target_object.id,
            o3.target_object.id,
        ];
        expected.sort_by_key(|id| *id.content_id().digest());
        assert_eq!(ancestors, expected);
    }
}

#[test]
fn aead_tamper_aad_mismatch_and_zero_key_rejected() {
    assert_eq!(
        BlobKeyMaterial::keyed_tenant_aead(1, 1, [0u8; 32]).unwrap_err(),
        BlobMigrationError::ZeroKeyMaterial
    );
    assert_eq!(
        BlobKeyMaterial::group_e2ee([1u8; 32], 1, [0u8; 32]).unwrap_err(),
        BlobMigrationError::ZeroKeyMaterial
    );

    let logical = LogicalBlobId::new([9u8; 32]);
    let tier = tenant_tier(7, "eu-west");
    let res = scoped(&["eu-west"]);
    let key = BlobKeyMaterial::keyed_tenant_aead(7, 1, [0x5A; 32]).unwrap();
    let ctx = BlobSealContext {
        logical_id: logical,
        media_type: "text/plain",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier: &tier,
        residency_scope: &res,
    };
    let sealed = seal_blob_payload(b"sensitive tenant data", &key, &ctx, &[0x99; 16]).unwrap();
    assert_eq!(
        open_blob_payload(&sealed, &key, &ctx).unwrap(),
        b"sensitive tenant data"
    );

    // M1 mutant killer: residency_scope mismatch in AAD fails decryption!
    let widened_res = scoped(&["eu-west", "us-east"]);
    let bad_res_ctx = BlobSealContext {
        residency_scope: &widened_res,
        ..ctx.clone()
    };
    assert_eq!(
        open_blob_payload(&sealed, &key, &bad_res_ctx),
        Err(BlobMigrationError::AeadDecryptionFailed)
    );

    // Media type / logical_id / jurisdiction mismatch in AAD fails decryption!
    let bad_mime_ctx = BlobSealContext {
        media_type: "image/png",
        ..ctx.clone()
    };
    assert_eq!(
        open_blob_payload(&sealed, &key, &bad_mime_ctx),
        Err(BlobMigrationError::AeadDecryptionFailed)
    );
    let bad_logical_ctx = BlobSealContext {
        logical_id: LogicalBlobId::new([10u8; 32]),
        ..ctx.clone()
    };
    assert_eq!(
        open_blob_payload(&sealed, &key, &bad_logical_ctx),
        Err(BlobMigrationError::AeadDecryptionFailed)
    );

    // Every header / nonce / ciphertext / tag byte flip fails decryption or header check.
    for idx in [0, 4, 5, 6, 7, 15, 20, 40, sealed.len() - 1] {
        let mut tampered = sealed.clone();
        tampered[idx] ^= 0x01;
        assert!(
            open_blob_payload(&tampered, &key, &ctx).is_err(),
            "byte flip at index {idx} must fail"
        );
    }

    // Zero plan_nonce rejected.
    assert_eq!(
        seal_blob_payload(b"abc", &key, &ctx, &[0u8; 16]),
        Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce"
        })
    );
}

#[test]
fn coaf_cross_tenant_group_jurisdiction_isolation_and_full_tier_matrix() {
    let plaintext = b"shared confidential document";
    let logical = LogicalBlobId::new([5u8; 32]);
    let same_raw_key = [0x77u8; 32];
    let nonce = [0x33u8; 16];
    let pt_cid = raw_content_id(plaintext);

    // M2 mutant killer: two distinct tenants with IDENTICAL raw key bytes!
    let t1_tier = tenant_tier(1, "eu-west");
    let t2_tier = tenant_tier(2, "eu-west");
    let t1_us_tier = tenant_tier(1, "us-east");
    let res_eu = scoped(&["eu-west"]);
    let res_us = scoped(&["us-east"]);
    let k_t1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, same_raw_key).unwrap();
    let k_t2 = BlobKeyMaterial::keyed_tenant_aead(2, 1, same_raw_key).unwrap();
    let enc1 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };

    let ctx_t1 = BlobSealContext {
        logical_id: logical,
        media_type: "text/plain",
        encryption: enc1,
        tier: &t1_tier,
        residency_scope: &res_eu,
    };
    let ctx_t2 = BlobSealContext {
        logical_id: logical,
        media_type: "text/plain",
        encryption: enc1,
        tier: &t2_tier,
        residency_scope: &res_eu,
    };
    let ctx_t1_us = BlobSealContext {
        logical_id: logical,
        media_type: "text/plain",
        encryption: enc1,
        tier: &t1_us_tier,
        residency_scope: &res_us,
    };

    assert_ne!(
        derive_aead_subkey(&k_t1, &ctx_t1).unwrap(),
        derive_aead_subkey(&k_t2, &ctx_t2).unwrap()
    );
    assert_ne!(
        derive_synthetic_xnonce(&k_t1, &ctx_t1, plaintext, &nonce).unwrap(),
        derive_synthetic_xnonce(&k_t2, &ctx_t2, plaintext, &nonce).unwrap()
    );

    let ct1 = seal_blob_payload(plaintext, &k_t1, &ctx_t1, &nonce).unwrap();
    let ct2 = seal_blob_payload(plaintext, &k_t2, &ctx_t2, &nonce).unwrap();
    let ct1_us = seal_blob_payload(plaintext, &k_t1, &ctx_t1_us, &nonce).unwrap();
    let cid1 = raw_content_id(&ct1);
    let cid2 = raw_content_id(&ct2);
    let cid1_us = raw_content_id(&ct1_us);

    assert_ne!(ct1, ct2);
    assert_ne!(cid1, cid2);
    assert_ne!(
        t1_tier.dedup_partition_key(&cid1),
        t2_tier.dedup_partition_key(&cid2)
    );
    assert_ne!(ct1, ct1_us);
    assert_ne!(cid1, cid1_us);

    let loc1 = derive_coaf_locator(&k_t1, &t1_tier, logical, pt_cid).unwrap();
    let loc2 = derive_coaf_locator(&k_t2, &t2_tier, logical, pt_cid).unwrap();
    let loc1_us = derive_coaf_locator(&k_t1, &t1_us_tier, logical, pt_cid).unwrap();
    assert_ne!(loc1, loc2);
    assert_ne!(loc1, loc1_us);

    // M3 mutant killer: two distinct groups under same tenant & identical raw key bytes!
    let grp_key_a = BlobKeyMaterial::group_e2ee([0x01; 32], 1, same_raw_key).unwrap();
    let grp_key_b = BlobKeyMaterial::group_e2ee([0x02; 32], 1, same_raw_key).unwrap();
    let grp_ctx = BlobSealContext {
        encryption: BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
        ..ctx_t1
    };
    let ct_g1 = seal_blob_payload(plaintext, &grp_key_a, &grp_ctx, &nonce).unwrap();
    let ct_g2 = seal_blob_payload(plaintext, &grp_key_b, &grp_ctx, &nonce).unwrap();
    assert_ne!(ct_g1, ct_g2);
    assert_ne!(raw_content_id(&ct_g1), raw_content_id(&ct_g2));
    assert_ne!(
        derive_coaf_locator(&grp_key_a, &t1_tier, logical, pt_cid).unwrap(),
        derive_coaf_locator(&grp_key_b, &t1_tier, logical, pt_cid).unwrap()
    );

    // Full 3x3 transition policy checks (including M4 & M8 mutant killers).
    let local = BlobDeduplicationTier::LocalSingleUserPlaintext;
    let public = BlobDeduplicationTier::PublicImmutablePlaintext;
    let plain = BlobEncryptionProfile::Plaintext;
    let t_e1 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    let t_e2 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    let g_e1 = BlobEncryptionProfile::GroupE2ee { group_epoch: 1 };

    // 1. Local -> Local: same residency = NoOp, changed residency = Ok
    assert_eq!(
        validate_transition_policy(plain, plain, &local, &local, &res_eu, &res_eu),
        Err(BlobMigrationError::NoOpMigration)
    );
    assert_eq!(
        validate_transition_policy(
            plain,
            plain,
            &local,
            &local,
            &BlobResidencyScope::Unscoped,
            &res_eu
        ),
        Ok(ResidencyRelation::StrictlyTighter)
    );
    // 2. Local -> MultiTenant
    assert_eq!(
        validate_transition_policy(plain, t_e1, &local, &t1_tier, &res_eu, &res_eu),
        Ok(ResidencyRelation::Equal)
    );
    // 3. Local -> Public (Unscoped OK; Scoped -> Unscoped requires waiver)
    assert_eq!(
        validate_transition_policy(
            plain,
            plain,
            &local,
            &public,
            &BlobResidencyScope::Unscoped,
            &BlobResidencyScope::Unscoped
        ),
        Ok(ResidencyRelation::Equal)
    );
    assert_eq!(
        validate_transition_policy(
            plain,
            plain,
            &local,
            &public,
            &res_eu,
            &BlobResidencyScope::Unscoped
        ),
        Ok(ResidencyRelation::Widening)
    );
    // 4. MultiTenant -> MultiTenant: M4 (k -> k pure rotation refused), regression refused, M8 (Group -> Tenant refused)
    assert_eq!(
        validate_transition_policy(t_e1, t_e1, &t1_tier, &t1_tier, &res_eu, &res_eu),
        Err(BlobMigrationError::EpochNotMonotonic {
            source_epoch: 1,
            target_epoch: 1
        })
    );
    assert_eq!(
        validate_transition_policy(t_e2, t_e1, &t1_tier, &t1_tier, &res_eu, &res_eu),
        Err(BlobMigrationError::EpochRegression {
            source_epoch: 2,
            target_epoch: 1
        })
    );
    assert_eq!(
        validate_transition_policy(
            t_e1,
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: 0 },
            &t1_tier,
            &t1_tier,
            &res_eu,
            &res_eu
        ),
        Err(BlobMigrationError::ZeroEncryptionEpoch)
    );
    assert_eq!(
        validate_transition_policy(g_e1, t_e2, &t1_tier, &t1_tier, &res_eu, &res_eu),
        Err(BlobMigrationError::ConfidentialityDowngrade {
            from: g_e1,
            to: t_e2
        })
    );
    // 5 & 6. MultiTenant -> Local / Public ALWAYS refused (M8)
    assert_eq!(
        validate_transition_policy(t_e1, plain, &t1_tier, &local, &res_eu, &res_eu),
        Err(BlobMigrationError::ConfidentialityDowngrade {
            from: t_e1,
            to: plain
        })
    );
    assert_eq!(
        validate_transition_policy(
            g_e1,
            plain,
            &t1_tier,
            &public,
            &res_eu,
            &BlobResidencyScope::Unscoped
        ),
        Err(BlobMigrationError::ConfidentialityDowngrade {
            from: g_e1,
            to: plain
        })
    );
    // 7. Public -> Local
    assert_eq!(
        validate_transition_policy(
            plain,
            plain,
            &public,
            &local,
            &BlobResidencyScope::Unscoped,
            &res_eu
        ),
        Ok(ResidencyRelation::StrictlyTighter)
    );
    // 8. Public -> MultiTenant
    assert_eq!(
        validate_transition_policy(
            plain,
            t_e1,
            &public,
            &t1_tier,
            &BlobResidencyScope::Unscoped,
            &res_eu
        ),
        Ok(ResidencyRelation::StrictlyTighter)
    );
    // 9. Public -> Public = NoOp
    assert_eq!(
        validate_transition_policy(
            plain,
            plain,
            &public,
            &public,
            &BlobResidencyScope::Unscoped,
            &BlobResidencyScope::Unscoped
        ),
        Err(BlobMigrationError::NoOpMigration)
    );

    // M9 + M10 mutant killer: LocalSingleUserPlaintext -> PublicImmutablePlaintext
    // produces distinct EnvelopeId via body.predecessor and valid source -> target edge.
    let author = signing_key(20);
    let op = signing_key(21);
    let exec_key = signing_key(22);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let src = make_plaintext_source(
        30,
        b"public asset",
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let promo_plan = make_plan(
        9,
        &src,
        local,
        plain,
        public,
        BlobResidencyScope::Unscoped,
        &op,
    );
    let out = execute_blob_migration(
        &promo_plan,
        None,
        &policy_ctx,
        &src,
        b"public asset",
        &BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &BlobKeyMaterial::plaintext(),
        },
        &BlobMigrationExecutor {
            signer_id: "exec",
            signing_key: &exec_key,
        },
    )
    .unwrap();
    assert_ne!(out.target_object.id, src.id);
    assert_eq!(out.target_object.envelope.body.predecessor, Some(src.id));
    assert_eq!(out.succeeds_edge.from, src.id);
    assert_eq!(out.succeeds_edge.to, out.target_object.id);

    // M10: reversed edge direction rejected by verify_blob_migration.
    let reversed = BlobLineageEdge {
        from: out.target_object.id,
        to: src.id,
        kind: BlobLineageKind::Succeeds,
    };
    assert!(matches!(
        verify_blob_migration(
            &promo_plan,
            None,
            &policy_ctx,
            &src,
            &out.target_object,
            &reversed,
            &out.receipt
        ),
        Err(BlobMigrationError::LineageVerificationFailed { .. })
    ));
}

#[test]
fn residency_lattice_and_signed_waiver_authorization() {
    assert_eq!(
        compare_residency_scope(&BlobResidencyScope::Unscoped, &BlobResidencyScope::Unscoped),
        Ok(ResidencyRelation::Equal)
    );
    assert_eq!(
        compare_residency_scope(&BlobResidencyScope::Unscoped, &scoped(&["eu-west"])),
        Ok(ResidencyRelation::StrictlyTighter)
    );
    assert_eq!(
        compare_residency_scope(&scoped(&["eu-west", "us-east"]), &scoped(&["eu-west"])),
        Ok(ResidencyRelation::StrictlyTighter)
    );
    assert_eq!(
        compare_residency_scope(&scoped(&["eu-west"]), &BlobResidencyScope::Unscoped),
        Ok(ResidencyRelation::Widening)
    );
    assert_eq!(
        compare_residency_scope(&scoped(&["eu-west"]), &scoped(&["eu-west", "us-east"])),
        Ok(ResidencyRelation::Widening)
    );
    // M5 mutant killer: disjoint & partial-overlap shifts are Incomparable and require waiver!
    assert_eq!(
        compare_residency_scope(&scoped(&["eu-west"]), &scoped(&["us-east"])),
        Ok(ResidencyRelation::Incomparable)
    );
    assert_eq!(
        compare_residency_scope(
            &scoped(&["eu-west", "de"]),
            &scoped(&["eu-west", "us-east"])
        ),
        Ok(ResidencyRelation::Incomparable)
    );
    assert!(ResidencyRelation::Incomparable.requires_waiver());
    assert!(ResidencyRelation::Widening.requires_waiver());
    assert!(!ResidencyRelation::Equal.requires_waiver());
    assert!(!ResidencyRelation::StrictlyTighter.requires_waiver());

    let author = signing_key(31);
    let op = signing_key(32);
    let exec_key = signing_key(33);
    let issuer = signing_key(34);
    let rogue_issuer = signing_key(35);

    let mut authorized = BTreeSet::new();
    authorized.insert(issuer.verifying_key().to_bytes());
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &authorized,
        min_policy_epoch: 5,
    };
    let empty_issuers = BTreeSet::new();
    let empty_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 5,
    };

    let bytes = b"eu-only regulated record";
    let src = make_plaintext_source(40, bytes, "application/json", scoped(&["eu-west"]), &author);
    let plan = make_plan(
        10,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["us-east"]),
        &op,
    );
    assert!(plan.requires_residency_waiver().unwrap());

    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &BlobKeyMaterial::plaintext(),
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec",
        signing_key: &exec_key,
    };

    // Missing waiver fails closed.
    assert_eq!(
        execute_blob_migration(&plan, None, &policy_ctx, &src, bytes, &keys, &executor),
        Err(BlobMigrationError::ResidencyWideningRequiresWaiver {
            relation: ResidencyRelation::Incomparable
        })
    );

    let valid_waiver = make_waiver(1, 5, &plan, &issuer);

    // Empty issuer set fails closed.
    assert_eq!(
        execute_blob_migration(
            &plan,
            Some(&valid_waiver),
            &empty_ctx,
            &src,
            bytes,
            &keys,
            &executor
        ),
        Err(BlobMigrationError::UnauthorizedWaiverIssuer)
    );

    // M7 mutant killer: rogue issuer with valid signature fails closed.
    let rogue_waiver = make_waiver(2, 5, &plan, &rogue_issuer);
    assert_eq!(
        execute_blob_migration(
            &plan,
            Some(&rogue_waiver),
            &policy_ctx,
            &src,
            bytes,
            &keys,
            &executor
        ),
        Err(BlobMigrationError::UnauthorizedWaiverIssuer)
    );

    // Stale policy epoch fails closed.
    let stale_waiver = make_waiver(3, 4, &plan, &issuer);
    assert_eq!(
        execute_blob_migration(
            &plan,
            Some(&stale_waiver),
            &policy_ctx,
            &src,
            bytes,
            &keys,
            &executor
        ),
        Err(BlobMigrationError::StalePolicyEpoch {
            waiver_epoch: 4,
            min_policy_epoch: 5
        })
    );

    // M6 mutant killer: replay waiver signed for plan_a against plan_b (same blob, different nonce).
    let plan_b = make_plan(
        11,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["us-east"]),
        &op,
    );
    assert_eq!(
        execute_blob_migration(
            &plan_b,
            Some(&valid_waiver),
            &policy_ctx,
            &src,
            bytes,
            &keys,
            &executor
        ),
        Err(BlobMigrationError::WaiverBindingMismatch { field: "plan_id" })
    );

    // Valid authorized waiver succeeds and records exact waiver_id.
    let out = execute_blob_migration(
        &plan,
        Some(&valid_waiver),
        &policy_ctx,
        &src,
        bytes,
        &keys,
        &executor,
    )
    .unwrap();
    assert_eq!(
        out.receipt.payload.waiver_id,
        Some(valid_waiver.waiver_id().unwrap())
    );

    // Bogus waiver attached to a StrictlyTighter plan STILL fails closed!
    let tighten_src = make_plaintext_source(
        41,
        bytes,
        "application/json",
        scoped(&["eu-west", "us-east"]),
        &author,
    );
    let tighten_plan = make_plan(
        12,
        &tighten_src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west"]),
        &op,
    );
    assert!(!tighten_plan.requires_residency_waiver().unwrap());
    assert!(
        execute_blob_migration(
            &tighten_plan,
            Some(&valid_waiver),
            &policy_ctx,
            &tighten_src,
            bytes,
            &keys,
            &executor
        )
        .is_err()
    );
}

#[test]
fn canonical_cbor_closed_schema_strict_ed25519_and_idempotency() {
    let author = signing_key(41);
    let op = signing_key(42);
    let exec_key = signing_key(43);
    let issuer = signing_key(44);
    let mut authorized = BTreeSet::new();
    authorized.insert(issuer.verifying_key().to_bytes());
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &authorized,
        min_policy_epoch: 1,
    };

    let bytes = b"deterministic idempotent blob";
    let src = make_plaintext_source(
        50,
        bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let tier = tenant_tier(99, "eu-west");
    let plan = make_plan(
        77,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier,
        scoped(&["eu-west"]),
        &op,
    );
    // The waiver round-trip needs a transition that requires a waiver
    // (widening); the execution plan above tightens Unscoped -> eu-west,
    // for which a waiver is not issuable (waiver-necessity rule).
    let waiver_src = make_plaintext_source(
        51,
        bytes,
        "text/plain",
        scoped(&["eu-west"]),
        &author,
    );
    let waiver_plan = make_plan(
        78,
        &waiver_src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west", "us-east"]),
        &op,
    );
    let waiver = make_waiver(88, 1, &waiver_plan, &issuer);
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(99, 1, [0x66; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-1",
        signing_key: &exec_key,
    };

    // Determinism & Idempotency: executing twice produces byte-identical outputs.
    let run1 =
        execute_blob_migration(&plan, None, &policy_ctx, &src, bytes, &keys, &executor).unwrap();
    let run2 =
        execute_blob_migration(&plan, None, &policy_ctx, &src, bytes, &keys, &executor).unwrap();
    assert_eq!(run1, run2);

    // Canonical CBOR round-trip for Plan, Waiver, Receipt.
    let plan_cbor = plan.to_canonical_cbor().unwrap();
    assert_eq!(
        BlobMigrationPlan::decode_and_verify(&plan_cbor).unwrap(),
        plan
    );
    let waiver_cbor = waiver.to_canonical_cbor().unwrap();
    assert_eq!(
        ResidencyWaiver::decode_and_verify(&waiver_cbor).unwrap(),
        waiver
    );
    let receipt_cbor = run1.receipt.to_canonical_cbor().unwrap();
    assert_eq!(
        BlobMigrationReceipt::decode_and_verify(&receipt_cbor).unwrap(),
        run1.receipt
    );

    // Trailing byte rejected.
    let mut with_trailing = plan_cbor.clone();
    with_trailing.push(0x00);
    assert!(BlobMigrationPlan::decode_canonical(&with_trailing).is_err());

    // Unknown field rejected.
    let Value::Map(mut plan_map) = decode_canonical(&plan_cbor).unwrap() else {
        panic!("expected CBOR map");
    };
    plan_map.push((Value::Text("timestamp_ms".to_owned()), Value::UInt(12345)));
    let bad_unknown = encode_canonical(&Value::Map(plan_map)).unwrap();
    assert!(matches!(
        BlobMigrationPlan::decode_canonical(&bad_unknown),
        Err(BlobMigrationError::UnknownField { .. })
    ));

    // M11 mutant killer: explicit CBOR `null` for optional `waiver_id` MUST fail closed!
    let Value::Map(mut rcpt_outer) = decode_canonical(&receipt_cbor).unwrap() else {
        panic!("expected receipt outer map");
    };
    for (k, v) in &mut rcpt_outer {
        if *k == Value::Text("payload".to_owned())
            && let Value::Map(inner) = v
        {
            inner.push((Value::Text("waiver_id".to_owned()), Value::Null));
        }
    }
    let bad_null_waiver = encode_canonical(&Value::Map(rcpt_outer)).unwrap();
    assert!(matches!(
        BlobMigrationReceipt::decode_canonical(&bad_null_waiver),
        Err(BlobMigrationError::InvalidField {
            field: "waiver_id",
            ..
        })
    ));

    // Non-shortest integer (major 0, ai 24, value 1 -> 0x18 0x01) rejected by canonical_cbor.
    assert!(BlobMigrationPlan::decode_canonical(&[0xa1, 0x61, b'v', 0x18, 0x01]).is_err());

    // Indefinite-length map (0xbf ... 0xff) rejected.
    assert!(BlobMigrationPlan::decode_canonical(&[0xbf, 0xff]).is_err());

    // Cross-domain signature confusion: sign waiver payload bytes with plan domain -> rejected.
    let bad_domain_preimage = signing_preimage(
        MIGRATION_PLAN_SIGNING_DOMAIN,
        &waiver.payload.to_canonical_cbor().unwrap(),
    );
    let confused_waiver = ResidencyWaiver {
        payload: waiver.payload,
        signature: issuer.sign(&bad_domain_preimage).to_bytes(),
    };
    assert_eq!(
        confused_waiver.verify(),
        Err(BlobMigrationError::InvalidSignature)
    );

    // M12 mutant killer: all 8 EIGHT_TORSION weak keys AND mixed-order A + T_2 rejected!
    for torsion_point in &EIGHT_TORSION {
        let weak_bytes = torsion_point.compress().to_bytes();
        assert_eq!(
            verify_migration_public_key(&weak_bytes, "operator_pk").unwrap_err(),
            BlobMigrationError::WeakKey {
                field: "operator_pk"
            }
        );
    }
    let valid_point = CompressedEdwardsY(op.verifying_key().to_bytes())
        .decompress()
        .unwrap();
    let mixed_order = (valid_point + EIGHT_TORSION[4]).compress().to_bytes();
    assert_eq!(
        verify_migration_public_key(&mixed_order, "policy_issuer_pk").unwrap_err(),
        BlobMigrationError::WeakKey {
            field: "policy_issuer_pk"
        }
    );

    // Non-canonical `s >= L` rejected.
    let mut bad_s_sig = plan.signature;
    bad_s_sig[32..].copy_from_slice(&[0xff; 32]);
    let bad_s_plan = BlobMigrationPlan {
        payload: plan.payload.clone(),
        signature: bad_s_sig,
    };
    assert_eq!(
        bad_s_plan.verify(),
        Err(BlobMigrationError::InvalidSignature)
    );

    // Small-order `R` point rejected.
    let mut small_r_sig = plan.signature;
    small_r_sig[..32].copy_from_slice(&EIGHT_TORSION[0].compress().to_bytes());
    let small_r_plan = BlobMigrationPlan {
        payload: plan.payload,
        signature: small_r_sig,
    };
    assert_eq!(
        small_r_plan.verify(),
        Err(BlobMigrationError::InvalidSignature)
    );
}

fn arb_non_zero_32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("non-zero 32-byte key", |k| *k != [0u8; 32])
}

fn arb_non_zero_16() -> impl Strategy<Value = [u8; 16]> {
    any::<[u8; 16]>().prop_filter("non-zero 16-byte nonce", |n| *n != [0u8; 16])
}

fn arb_jurisdiction() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("eu-west".to_owned()),
        Just("eu-central".to_owned()),
        Just("us-east".to_owned()),
        Just("us-west".to_owned()),
        Just("ap-south".to_owned()),
    ]
}

fn arb_residency_scope() -> impl Strategy<Value = BlobResidencyScope> {
    prop_oneof![
        Just(BlobResidencyScope::Unscoped),
        proptest::collection::btree_set(arb_jurisdiction(), 1..=4)
            .prop_map(|jurisdictions| BlobResidencyScope::Scoped { jurisdictions }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    // P1: AEAD round-trip and arbitrary single-byte flip tamper rejection.
    #[test]
    fn prop_p1_aead_roundtrip_and_tamper_rejection(
        plaintext in proptest::collection::vec(any::<u8>(), 0..=1024),
        raw_key in arb_non_zero_32(),
        nonce in arb_non_zero_16(),
        tenant_id in 1u64..10_000,
        epoch in 1u64..100,
        jurisdiction in arb_jurisdiction(),
        flip_pos in any::<usize>(),
    ) {
        let tier = tenant_tier(tenant_id, &jurisdiction);
        let res = scoped(&[&jurisdiction]);
        let key = BlobKeyMaterial::keyed_tenant_aead(tenant_id, epoch, raw_key).unwrap();
        let ctx = BlobSealContext {
            logical_id: LogicalBlobId::new([0x42; 32]),
            media_type: "application/octet-stream",
            encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: epoch },
            tier: &tier,
            residency_scope: &res,
        };
        let sealed = seal_blob_payload(&plaintext, &key, &ctx, &nonce).unwrap();
        prop_assert_eq!(open_blob_payload(&sealed, &key, &ctx).unwrap(), plaintext);

        let idx = flip_pos % sealed.len();
        let mut tampered = sealed;
        tampered[idx] ^= 0x80;
        prop_assert!(open_blob_payload(&tampered, &key, &ctx).is_err());
    }

    // P2: COAF non-convergence even when raw key bytes and plaintext are equal.
    #[test]
    fn prop_p2_coaf_non_convergence(
        plaintext in proptest::collection::vec(any::<u8>(), 0..=256),
        raw_key in arb_non_zero_32(),
        nonce in arb_non_zero_16(),
        t1 in 1u64..1_000,
        delta in 1u64..1_000,
    ) {
        let t2 = t1 + delta;
        let logical = LogicalBlobId::new([0x55; 32]);
        let tier1 = tenant_tier(t1, "eu-west");
        let tier2 = tenant_tier(t2, "eu-west");
        let res = scoped(&["eu-west"]);
        let k1 = BlobKeyMaterial::keyed_tenant_aead(t1, 1, raw_key).unwrap();
        let k2 = BlobKeyMaterial::keyed_tenant_aead(t2, 1, raw_key).unwrap();
        let enc = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
        let ctx1 = BlobSealContext {
            logical_id: logical,
            media_type: "text/plain",
            encryption: enc,
            tier: &tier1,
            residency_scope: &res,
        };
        let ctx2 = BlobSealContext {
            logical_id: logical,
            media_type: "text/plain",
            encryption: enc,
            tier: &tier2,
            residency_scope: &res,
        };
        let c1 = seal_blob_payload(&plaintext, &k1, &ctx1, &nonce).unwrap();
        let c2 = seal_blob_payload(&plaintext, &k2, &ctx2, &nonce).unwrap();
        prop_assert_ne!(&c1, &c2);
        prop_assert_ne!(raw_content_id(&c1), raw_content_id(&c2));
        let pt_cid = raw_content_id(&plaintext);
        prop_assert_ne!(
            derive_coaf_locator(&k1, &tier1, logical, pt_cid).unwrap(),
            derive_coaf_locator(&k2, &tier2, logical, pt_cid).unwrap()
        );
    }

    // P3: Residency lattice soundness matches `BlobResidencyScope::respects_source`.
    #[test]
    fn prop_p3_residency_lattice_soundness(
        source in arb_residency_scope(),
        target in arb_residency_scope(),
    ) {
        let rel = compare_residency_scope(&source, &target).unwrap();
        let non_widening = matches!(rel, ResidencyRelation::Equal | ResidencyRelation::StrictlyTighter);
        prop_assert_eq!(non_widening, target.respects_source(&source));
        prop_assert_eq!(rel.requires_waiver(), !non_widening);
    }

    // P4: Canonical CBOR determinism and trailing-byte rejection.
    #[test]
    fn prop_p4_canonical_cbor_determinism(
        nonce in arb_non_zero_16(),
        policy_epoch in 1u64..1000,
        target_res in arb_residency_scope(),
        trailing_byte in any::<u8>(),
    ) {
        let author = signing_key(61);
        let op = signing_key(62);
        let issuer = signing_key(63);
        let src = make_plaintext_source(
            70,
            b"cbor-prop",
            "text/plain",
            BlobResidencyScope::Unscoped,
            &author,
        );
        let target_tier = match &target_res {
            BlobResidencyScope::Unscoped => BlobDeduplicationTier::PublicImmutablePlaintext,
            BlobResidencyScope::Scoped { .. } => BlobDeduplicationTier::LocalSingleUserPlaintext,
        };
        let plan_payload = BlobMigrationPlanPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            plan_nonce: nonce,
            logical_id: src.blob.logical_id,
            source_object_id: src.id,
            source_content_id: src.blob.content_id,
            source_encryption: BlobEncryptionProfile::Plaintext,
            target_encryption: BlobEncryptionProfile::Plaintext,
            source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
            target_tier,
            source_residency: BlobResidencyScope::Unscoped,
            target_residency: target_res,
            operator_pk: op.verifying_key().to_bytes(),
            reason: "prop-test".to_owned(),
        };
        let plan = BlobMigrationPlan::sign(plan_payload, &op).unwrap();
        let bytes = plan.to_canonical_cbor().unwrap();
        let decoded = BlobMigrationPlan::decode_and_verify(&bytes).unwrap();
        prop_assert_eq!(&decoded.to_canonical_cbor().unwrap(), &bytes);

        let mut bad = bytes;
        bad.push(trailing_byte);
        prop_assert!(BlobMigrationPlan::decode_canonical(&bad).is_err());

        // Waiver round-trip over a dedicated widening transition: the
        // generated plan starts Unscoped, from which no transition
        // requires (or permits) a waiver.
        let waiver_src = make_plaintext_source(
            71,
            b"cbor-prop",
            "text/plain",
            scoped(&["eu-west"]),
            &author,
        );
        let waiver_plan = make_plan(
            nonce[0].max(1),
            &waiver_src,
            BlobDeduplicationTier::LocalSingleUserPlaintext,
            BlobEncryptionProfile::Plaintext,
            BlobDeduplicationTier::LocalSingleUserPlaintext,
            scoped(&["eu-west", "us-east"]),
            &op,
        );
        let waiver = make_waiver(nonce[0].max(1), policy_epoch, &waiver_plan, &issuer);
        let w_bytes = waiver.to_canonical_cbor().unwrap();
        let w_dec = ResidencyWaiver::decode_and_verify(&w_bytes).unwrap();
        prop_assert_eq!(w_dec.to_canonical_cbor().unwrap(), w_bytes);
    }
}

fn sign_target_envelope_for_test(
    source: &OpenedBlobObject,
    plan_id: MigrationPlanId,
    target_blob: &BlobObjectV1,
    executor_key: &SigningKey,
) -> OpenedBlobObject {
    let target_blob_cbor = target_blob.payload_bytes().unwrap();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &target_blob_cbor).unwrap();
    let body = Body {
        domain: BLOB_OBJECT_DOMAIN.to_owned(),
        context: format!("{MIGRATION_TARGET_CONTEXT_PREFIX}{}", plan_id.to_hex()),
        subject: Some(target_blob.content_id),
        graph: source.envelope.body.graph,
        predecessor: Some(source.id),
        signer_id: "forged-exec".to_owned(),
        key: executor_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: target_blob_cbor.len() as u64,
    };
    let env = Envelope::sign(body, target_blob_cbor, executor_key).unwrap();
    open_blob_object(env, &ProfileDispatch::default()).unwrap()
}

#[test]
fn zero_key_receipt_and_verify_reject_plaintext_substitution_and_framing_violations() {
    let author = signing_key(81);
    let operator = signing_key(82);
    let exec_key = signing_key(83);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-prod2",
        signing_key: &exec_key,
    };

    // (a) Plaintext -> Plaintext substituted payload bytes rejected in sign, verify, AND verify_blob_migration.
    let orig_bytes = b"authentic plaintext bytes";
    let evil_bytes = b"attacker substituted payload!!";
    let src_plain = make_plaintext_source(
        81,
        orig_bytes,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let pt_plan = make_plan(
        1,
        &src_plain,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::PublicImmutablePlaintext,
        BlobResidencyScope::Unscoped,
        &operator,
    );
    let pt_plan_id = pt_plan.plan_id().unwrap();
    let evil_blob = BlobObjectV1 {
        logical_id: src_plain.blob.logical_id,
        content_id: raw_content_id(evil_bytes),
        bao_chunk_log: src_plain.blob.bao_chunk_log,
        byte_len: evil_bytes.len() as u64,
        media_type: src_plain.blob.media_type.clone(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    };
    let forged_target =
        sign_target_envelope_for_test(&src_plain, pt_plan_id, &evil_blob, &exec_key);
    let forged_edge = BlobLineageEdge {
        from: src_plain.id,
        to: forged_target.id,
        kind: BlobLineageKind::Succeeds,
    };
    let forged_edge_digest = *blake3::hash(&forged_edge.to_cbor_bytes().unwrap()).as_bytes();
    let forged_pt_payload = BlobMigrationReceiptPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_id: pt_plan_id,
        logical_id: src_plain.blob.logical_id,
        source_object_id: src_plain.id,
        target_object_id: forged_target.id,
        source_content_id: src_plain.blob.content_id,
        target_content_id: forged_target.blob.content_id,
        plaintext_content_id: forged_target.blob.content_id,
        plaintext_byte_len: evil_bytes.len() as u64,
        target_byte_len: evil_bytes.len() as u64,
        source_encryption: BlobEncryptionProfile::Plaintext,
        target_encryption: BlobEncryptionProfile::Plaintext,
        source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
        target_tier: BlobDeduplicationTier::PublicImmutablePlaintext,
        source_residency: BlobResidencyScope::Unscoped,
        target_residency: BlobResidencyScope::Unscoped,
        waiver_id: None,
        succeeds_edge_digest: forged_edge_digest,
        executor_pk: exec_key.verifying_key().to_bytes(),
    };
    assert_eq!(
        BlobMigrationReceipt::sign(forged_pt_payload.clone(), &exec_key),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    let raw_forged_receipt = BlobMigrationReceipt {
        payload: forged_pt_payload.clone(),
        signature: [0x11; 64],
    };
    assert_eq!(
        raw_forged_receipt.verify(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    assert_eq!(
        verify_blob_migration(
            &pt_plan,
            None,
            &policy_ctx,
            &src_plain,
            &forged_target,
            &forged_edge,
            &raw_forged_receipt,
        ),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    // Even if plaintext_content_id matches source, target_content_id != source_content_id fails.
    let mut bad_target_cid = forged_pt_payload.clone();
    bad_target_cid.plaintext_content_id = src_plain.blob.content_id;
    assert_eq!(
        bad_target_cid.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    // And mismatched target_byte_len != plaintext_byte_len on Plaintext -> Plaintext fails.
    let mut bad_pt_len = forged_pt_payload;
    bad_pt_len.plaintext_content_id = src_plain.blob.content_id;
    bad_pt_len.target_content_id = src_plain.blob.content_id;
    bad_pt_len.plaintext_byte_len = orig_bytes.len() as u64;
    bad_pt_len.target_byte_len = (orig_bytes.len() + 1) as u64;
    assert_eq!(
        bad_pt_len.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );

    // (b) Plaintext -> Encrypted: mismatched plaintext_content_id or plaintext_byte_len rejected.
    let tier = tenant_tier(77, "eu-west");
    let k1 = BlobKeyMaterial::keyed_tenant_aead(77, 1, [0x41; 32]).unwrap();
    let k2 = BlobKeyMaterial::keyed_tenant_aead(77, 2, [0x42; 32]).unwrap();
    let enc_plan = make_plan(
        2,
        &src_plain,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let enc_out = execute_blob_migration(
        &enc_plan,
        None,
        &policy_ctx,
        &src_plain,
        orig_bytes,
        &BlobMigrationKeyPair {
            source_key: &BlobKeyMaterial::plaintext(),
            target_key: &k1,
        },
        &executor,
    )
    .unwrap();
    let mut bad_pt_cid = enc_out.receipt.payload.clone();
    bad_pt_cid.plaintext_content_id = raw_content_id(b"unrelated plaintext");
    assert_eq!(
        bad_pt_cid.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );

    // Forged Plaintext -> Encrypted target with wrong plaintext_byte_len (even when target_byte_len == pt + 56).
    let wrong_pt = b"short";
    let wrong_sealed = seal_blob_payload(
        wrong_pt,
        &k1,
        &BlobSealContext {
            logical_id: src_plain.blob.logical_id,
            media_type: &src_plain.blob.media_type,
            encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            tier: &tier,
            residency_scope: &scoped(&["eu-west"]),
        },
        &[0x22; 16],
    )
    .unwrap();
    let wrong_len_blob = BlobObjectV1 {
        logical_id: src_plain.blob.logical_id,
        content_id: raw_content_id(&wrong_sealed),
        bao_chunk_log: src_plain.blob.bao_chunk_log,
        byte_len: wrong_sealed.len() as u64,
        media_type: src_plain.blob.media_type.clone(),
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        residency_scope: scoped(&["eu-west"]),
        metadata: None,
    };
    let wrong_len_target = sign_target_envelope_for_test(
        &src_plain,
        enc_plan.plan_id().unwrap(),
        &wrong_len_blob,
        &exec_key,
    );
    let wrong_len_edge = BlobLineageEdge {
        from: src_plain.id,
        to: wrong_len_target.id,
        kind: BlobLineageKind::Succeeds,
    };
    let mut wrong_len_rp = enc_out.receipt.payload.clone();
    wrong_len_rp.target_object_id = wrong_len_target.id;
    wrong_len_rp.target_content_id = wrong_len_target.blob.content_id;
    wrong_len_rp.plaintext_byte_len = wrong_pt.len() as u64;
    wrong_len_rp.target_byte_len = wrong_sealed.len() as u64;
    wrong_len_rp.succeeds_edge_digest =
        *blake3::hash(&wrong_len_edge.to_cbor_bytes().unwrap()).as_bytes();
    let wrong_len_receipt = BlobMigrationReceipt::sign(wrong_len_rp, &exec_key).unwrap();
    assert_eq!(
        verify_blob_migration(
            &enc_plan,
            None,
            &policy_ctx,
            &src_plain,
            &wrong_len_target,
            &wrong_len_edge,
            &wrong_len_receipt,
        ),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );

    // (c) Encrypted framing overhead != +56, > MAX_BLOB_BYTE_LEN, and Encrypted -> Encrypted source.byte_len != target.byte_len.
    let mut bad_frame_short = enc_out.receipt.payload.clone();
    bad_frame_short.target_byte_len = bad_frame_short.plaintext_byte_len + 55;
    assert_eq!(
        bad_frame_short.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    let mut bad_frame_long = enc_out.receipt.payload.clone();
    bad_frame_long.target_byte_len = bad_frame_long.plaintext_byte_len + 57;
    assert_eq!(
        bad_frame_long.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
    let mut huge_pt = enc_out.receipt.payload.clone();
    huge_pt.plaintext_byte_len = MAX_BLOB_BYTE_LEN + 1;
    assert_eq!(
        huge_pt.validate(),
        Err(BlobMigrationError::PayloadTooLarge {
            byte_len: MAX_BLOB_BYTE_LEN + 1
        })
    );
    let mut huge_target = enc_out.receipt.payload.clone();
    huge_target.target_byte_len = MAX_BLOB_BYTE_LEN + 1;
    assert_eq!(
        huge_target.validate(),
        Err(BlobMigrationError::PayloadTooLarge {
            byte_len: MAX_BLOB_BYTE_LEN + 1
        })
    );

    // Encrypted -> Encrypted where forged target has a different length than source fails closed.
    let rot_plan = make_plan(
        3,
        &enc_out.target_object,
        tier.clone(),
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let rot_plan_id = rot_plan.plan_id().unwrap();
    let alt_pt = b"different size plaintext";
    assert_ne!(alt_pt.len(), orig_bytes.len());
    let alt_sealed = seal_blob_payload(
        alt_pt,
        &k2,
        &BlobSealContext {
            logical_id: enc_out.target_object.blob.logical_id,
            media_type: &enc_out.target_object.blob.media_type,
            encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
            tier: &tier,
            residency_scope: &scoped(&["eu-west"]),
        },
        &[0x33; 16],
    )
    .unwrap();
    let alt_blob = BlobObjectV1 {
        logical_id: enc_out.target_object.blob.logical_id,
        content_id: raw_content_id(&alt_sealed),
        bao_chunk_log: enc_out.target_object.blob.bao_chunk_log,
        byte_len: alt_sealed.len() as u64,
        media_type: enc_out.target_object.blob.media_type.clone(),
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        residency_scope: scoped(&["eu-west"]),
        metadata: None,
    };
    let alt_target =
        sign_target_envelope_for_test(&enc_out.target_object, rot_plan_id, &alt_blob, &exec_key);
    let alt_edge = BlobLineageEdge {
        from: enc_out.target_object.id,
        to: alt_target.id,
        kind: BlobLineageKind::Succeeds,
    };
    let alt_rp = BlobMigrationReceiptPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_id: rot_plan_id,
        logical_id: enc_out.target_object.blob.logical_id,
        source_object_id: enc_out.target_object.id,
        target_object_id: alt_target.id,
        source_content_id: enc_out.target_object.blob.content_id,
        target_content_id: alt_target.blob.content_id,
        plaintext_content_id: raw_content_id(alt_pt),
        plaintext_byte_len: alt_pt.len() as u64,
        target_byte_len: alt_sealed.len() as u64,
        source_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        source_tier: tier.clone(),
        target_tier: tier,
        source_residency: scoped(&["eu-west"]),
        target_residency: scoped(&["eu-west"]),
        waiver_id: None,
        succeeds_edge_digest: *blake3::hash(&alt_edge.to_cbor_bytes().unwrap()).as_bytes(),
        executor_pk: exec_key.verifying_key().to_bytes(),
    };
    let alt_receipt = BlobMigrationReceipt::sign(alt_rp, &exec_key).unwrap();
    assert_eq!(
        verify_blob_migration(
            &rot_plan,
            None,
            &policy_ctx,
            &enc_out.target_object,
            &alt_target,
            &alt_edge,
            &alt_receipt,
        ),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );
}

#[test]
fn verify_migration_rejects_tampered_opened_blob_object_fields() {
    let author = signing_key(84);
    let operator = signing_key(85);
    let exec_key = signing_key(86);
    let empty_issuers = BTreeSet::new();
    let policy_ctx = BlobMigrationPolicyContext {
        authorized_policy_issuers: &empty_issuers,
        min_policy_epoch: 1,
    };
    let plaintext = b"trust boundary payload";
    let source = make_plaintext_source(
        84,
        plaintext,
        "text/plain",
        BlobResidencyScope::Unscoped,
        &author,
    );
    let tier = tenant_tier(84, "eu-west");
    let k_dst = BlobKeyMaterial::keyed_tenant_aead(84, 1, [0x77; 32]).unwrap();
    let keys = BlobMigrationKeyPair {
        source_key: &BlobKeyMaterial::plaintext(),
        target_key: &k_dst,
    };
    let executor = BlobMigrationExecutor {
        signer_id: "exec-prod3",
        signing_key: &exec_key,
    };
    let plan = make_plan(
        4,
        &source,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier.clone(),
        scoped(&["eu-west"]),
        &operator,
    );
    let out = execute_blob_migration(
        &plan,
        None,
        &policy_ctx,
        &source,
        plaintext,
        &keys,
        &executor,
    )
    .unwrap();

    // Seal the same plaintext with a different nonce to get distinct bogus_target_bytes.
    let bogus_target_bytes = seal_blob_payload(
        plaintext,
        &k_dst,
        &BlobSealContext {
            logical_id: source.blob.logical_id,
            media_type: &source.blob.media_type,
            encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
            tier: &tier,
            residency_scope: &scoped(&["eu-west"]),
        },
        &[0xEE; 16],
    )
    .unwrap();
    let bogus_cid = raw_content_id(&bogus_target_bytes);
    assert_ne!(bogus_cid, out.target_object.blob.content_id);

    // Mutate OpenedBlobObject.blob on target while keeping id and envelope untouched.
    let mut forged_target = out.target_object.clone();
    forged_target.blob.content_id = bogus_cid;
    assert_eq!(
        verify_blob_migration(
            &plan,
            None,
            &policy_ctx,
            &source,
            &forged_target,
            &out.succeeds_edge,
            &out.receipt,
        ),
        Err(BlobMigrationError::ReceiptMismatch {
            field: "target.blob"
        })
    );
    assert_eq!(
        verify_blob_migration_with_payloads(
            &plan,
            None,
            &policy_ctx,
            &BlobMigrationArtifacts {
                source: &source,
                target: &forged_target,
                succeeds_edge: &out.succeeds_edge,
                receipt: &out.receipt,
            },
            &BlobMigrationPayloads {
                source_payload_bytes: plaintext,
                target_payload_bytes: &bogus_target_bytes,
            },
            &keys,
        ),
        Err(BlobMigrationError::ReceiptMismatch {
            field: "target.blob"
        })
    );

    // Mutate OpenedBlobObject.blob on source while keeping id and envelope untouched.
    let mut forged_source = source;
    forged_source.blob.content_id = raw_content_id(b"spoofed source");
    assert!(matches!(
        verify_blob_migration(
            &plan,
            None,
            &policy_ctx,
            &forged_source,
            &out.target_object,
            &out.succeeds_edge,
            &out.receipt,
        ),
        Err(BlobMigrationError::SourceObjectMismatch { .. })
    ));
    assert!(matches!(
        verify_blob_migration_with_payloads(
            &plan,
            None,
            &policy_ctx,
            &BlobMigrationArtifacts {
                source: &forged_source,
                target: &out.target_object,
                succeeds_edge: &out.succeeds_edge,
                receipt: &out.receipt,
            },
            &BlobMigrationPayloads {
                source_payload_bytes: plaintext,
                target_payload_bytes: &out.target_payload_bytes,
            },
            &keys,
        ),
        Err(BlobMigrationError::SourceObjectMismatch { .. })
    ));
}

#[test]
fn direct_build_aead_aad_binds_every_component_and_matches_independent_xchacha20poly1305() {
    let base_header = [0x5Au8; SEALED_HEADER_LEN];
    let logical_a = LogicalBlobId::new([0x11; 32]);
    let logical_b = LogicalBlobId::new([0x22; 32]);
    let tier_eu = tenant_tier(10, "eu-west");
    let tier_us = tenant_tier(10, "us-east");
    let tier_t2 = tenant_tier(20, "eu-west");
    let res_eu = scoped(&["eu-west"]);
    let res_eu_us = scoped(&["eu-west", "us-east"]);

    let key_t1 = BlobKeyMaterial::keyed_tenant_aead(10, 1, [0xA1; 32]).unwrap();
    let key_t2 = BlobKeyMaterial::keyed_tenant_aead(20, 1, [0xA1; 32]).unwrap();
    let key_grp = BlobKeyMaterial::group_e2ee([0xB2; 32], 1, [0xA1; 32]).unwrap();
    let enc_tenant = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    let enc_group = BlobEncryptionProfile::GroupE2ee { group_epoch: 1 };

    let base_ctx = BlobSealContext {
        logical_id: logical_a,
        media_type: "text/plain",
        encryption: enc_tenant,
        tier: &tier_eu,
        residency_scope: &res_eu,
    };
    let base_aad = build_aead_aad(&base_header, &key_t1, &base_ctx).unwrap();

    // 1. Header flip changes AAD.
    let mut alt_header = base_header;
    alt_header[0] ^= 0x01;
    assert_ne!(
        build_aead_aad(&alt_header, &key_t1, &base_ctx).unwrap(),
        base_aad
    );
    // 2. logical_id change changes AAD.
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                logical_id: logical_b,
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );
    // 3. media_type change changes AAD.
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                media_type: "application/octet-stream",
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );
    // 4. principal change (tenant 10 vs tenant 20, and tenant vs group) changes AAD.
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t2,
            &BlobSealContext {
                tier: &tier_t2,
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_grp,
            &BlobSealContext {
                encryption: enc_group,
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );
    // 5. tier change (jurisdiction "eu-west" vs "us-east") changes AAD.
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                tier: &tier_us,
                residency_scope: &res_eu_us,
                ..base_ctx
            },
        )
        .unwrap(),
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                tier: &tier_eu,
                residency_scope: &res_eu_us,
                ..base_ctx
            },
        )
        .unwrap()
    );
    // 6. residency_scope change Scoped(["eu-west"]) vs Scoped(["eu-west", "us-east"]) changes AAD (kills M1).
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                residency_scope: &res_eu_us,
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );
    assert_ne!(
        build_aead_aad(
            &base_header,
            &key_t1,
            &BlobSealContext {
                residency_scope: &BlobResidencyScope::Unscoped,
                ..base_ctx
            },
        )
        .unwrap(),
        base_aad
    );

    // Independent XChaCha20Poly1305 encryption matches seal_blob_payload byte-for-byte.
    let plaintext = b"independent xchacha20poly1305 cross-check payload";
    let plan_nonce = [0x9Cu8; 16];
    let sealed = seal_blob_payload(plaintext, &key_t1, &base_ctx, &plan_nonce).unwrap();
    let mut wire_header = [0u8; SEALED_HEADER_LEN];
    wire_header.copy_from_slice(&sealed[..SEALED_HEADER_LEN]);

    let subkey = derive_aead_subkey(&key_t1, &base_ctx).unwrap();
    let nonce = derive_synthetic_xnonce(&key_t1, &base_ctx, plaintext, &plan_nonce).unwrap();
    assert_eq!(&wire_header[16..40], &nonce);
    let aad = build_aead_aad(&wire_header, &key_t1, &base_ctx).unwrap();

    let cipher = XChaCha20Poly1305::new(&Key::from(*subkey.as_bytes()));
    let ct = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .unwrap();
    let mut expected = Vec::with_capacity(SEALED_HEADER_LEN + ct.len());
    expected.extend_from_slice(&wire_header);
    expected.extend_from_slice(&ct);
    assert_eq!(sealed, expected);
}

#[test]
fn waiver_binding_mismatch_rejected_individually_for_all_four_fields_with_matching_plan_id() {
    let author = signing_key(91);
    let operator = signing_key(92);
    let issuer = signing_key(93);
    let mut issuers = BTreeSet::new();
    issuers.insert(issuer.verifying_key().to_bytes());

    let src = make_plaintext_source(
        91,
        b"waiver binding source",
        "text/plain",
        scoped(&["eu-west"]),
        &author,
    );
    let other_src = make_plaintext_source(
        92,
        b"other source",
        "text/plain",
        scoped(&["eu-west"]),
        &author,
    );
    let plan = make_plan(
        1,
        &src,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        BlobEncryptionProfile::Plaintext,
        BlobDeduplicationTier::LocalSingleUserPlaintext,
        scoped(&["eu-west", "us-east"]),
        &operator,
    );
    let matching_plan_id = plan.plan_id().unwrap();
    let base = ResidencyWaiverPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        waiver_nonce: [0x11; 16],
        policy_epoch: 5,
        plan_id: matching_plan_id,
        logical_id: plan.payload.logical_id,
        source_object_id: plan.payload.source_object_id,
        source_residency: plan.payload.source_residency.clone(),
        target_residency: plan.payload.target_residency.clone(),
        policy_issuer_pk: issuer.verifying_key().to_bytes(),
        reason: "exact match".to_owned(),
    };
    // Sanity check: exact binding passes.
    let good = ResidencyWaiver::sign(base.clone(), &issuer).unwrap();
    assert!(good.verify_for_plan(&plan, &issuers, 5).is_ok());

    // 1. Mismatched logical_id with matching plan_id.
    let mut w_logical = base.clone();
    w_logical.logical_id = LogicalBlobId::new([0xFF; 32]);
    let w_logical = ResidencyWaiver::sign(w_logical, &issuer).unwrap();
    assert_eq!(
        w_logical.verify_for_plan(&plan, &issuers, 5),
        Err(BlobMigrationError::WaiverBindingMismatch {
            field: "logical_id"
        })
    );

    // 2. Mismatched source_object_id with matching plan_id.
    let mut w_src_id = base.clone();
    w_src_id.source_object_id = other_src.id;
    let w_src_id = ResidencyWaiver::sign(w_src_id, &issuer).unwrap();
    assert_eq!(
        w_src_id.verify_for_plan(&plan, &issuers, 5),
        Err(BlobMigrationError::WaiverBindingMismatch {
            field: "source_object_id"
        })
    );

    // 3. Mismatched source_residency with matching plan_id.
    let mut w_src_res = base.clone();
    w_src_res.source_residency = scoped(&["ap-south"]);
    let w_src_res = ResidencyWaiver::sign(w_src_res, &issuer).unwrap();
    assert_eq!(
        w_src_res.verify_for_plan(&plan, &issuers, 5),
        Err(BlobMigrationError::WaiverBindingMismatch {
            field: "source_residency"
        })
    );

    // 4. Mismatched target_residency with matching plan_id (kills M17).
    let mut w_dst_res = base;
    w_dst_res.target_residency = scoped(&["eu-west", "ap-south"]);
    let w_dst_res = ResidencyWaiver::sign(w_dst_res, &issuer).unwrap();
    assert_eq!(
        w_dst_res.verify_for_plan(&plan, &issuers, 5),
        Err(BlobMigrationError::WaiverBindingMismatch {
            field: "target_residency"
        })
    );
}

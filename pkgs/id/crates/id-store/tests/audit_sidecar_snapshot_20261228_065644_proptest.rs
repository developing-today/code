//! Property-based audit tests for `id_store::sidecar_snapshot`.
//!
//! Strictly additive, file-disjoint integration suite produced during the
//! `id-store-audit-sidecar-snapshot-20261228-065644-v1` audit pass.
//!
//! Refs: #10242, #9114, #10226, #9083, #4405

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};
use id_core::signed_envelope::{EnvelopeId, SUITE_ED25519};
use id_store::sidecar_snapshot::{
    HEAD_FILE_NAME, MAX_LABEL_BYTES, RECORD_VERSION, SidecarBodyV1, SidecarEnvelopeV1,
    SidecarError, SidecarHeadV1, SnapshotId, decode_view, encode_view, snapshot_file_name,
};
use proptest::prelude::*;

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

fn cbor_leaf_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        "[a-zA-Z0-9 _.-]{0,20}".prop_map(Value::Text),
        any::<u64>().prop_map(Value::UInt),
        prop::collection::vec(any::<u8>(), 0..=24).prop_map(Value::Bytes),
        any::<bool>().prop_map(Value::Bool),
    ]
}

fn view_strategy() -> impl Strategy<Value = BTreeMap<String, Value>> {
    prop::collection::btree_map("[a-z][a-z0-9_-]{0,10}", cbor_leaf_strategy(), 0..=5)
}

fn build_signed_envelope(
    subject_id: ContentId,
    namespace: &str,
    tenant: &str,
    generation: u64,
    parent: Option<SnapshotId>,
    created_at: u64,
    view: &BTreeMap<String, Value>,
    key: &SigningKey,
) -> Result<SidecarEnvelopeV1, TestCaseError> {
    let Ok(payload) = encode_view(view) else {
        return Err(TestCaseError::fail("encode_view failed"));
    };
    let Ok(body) = SidecarBodyV1::for_payload(
        subject_id,
        namespace.to_owned(),
        tenant.to_owned(),
        generation,
        parent,
        created_at,
        "id.sidecar/v1".to_owned(),
        "audit-signer".to_owned(),
        key.verifying_key().to_bytes(),
        HashProfile::RawBlake3_256,
        &payload,
    ) else {
        return Err(TestCaseError::fail("SidecarBodyV1::for_payload failed"));
    };
    SidecarEnvelopeV1::sign(body, payload, key)
        .map_err(|err| TestCaseError::fail(format!("SidecarEnvelopeV1::sign failed: {err}")))
}

#[test]
fn sidecar_error_classes_and_display_messages_are_stable() {
    let cases: [(SidecarError, &str); 13] = [
        (
            SidecarError::Id(IdShapeError::UnsupportedProfile {
                profile: "unknown".to_owned(),
            }),
            "unsupported_profile",
        ),
        (
            SidecarError::Id(IdShapeError::DigestMismatch),
            "digest_mismatch",
        ),
        (
            SidecarError::Field {
                field: "signer_id",
                problem: "must not be empty",
            },
            "malformed",
        ),
        (SidecarError::UnsupportedVersion(99), "unsupported"),
        (
            SidecarError::UnsupportedSuite("rsa".to_owned()),
            "unsupported",
        ),
        (
            SidecarError::PayloadLength {
                declared: 10,
                actual: 5,
            },
            "payload_length",
        ),
        (SidecarError::BadKey, "bad_key"),
        (SidecarError::KeyMismatch, "bad_key"),
        (SidecarError::BadSignature, "bad_signature"),
        (SidecarError::StaleHead, "stale_head"),
        (
            SidecarError::GenerationMismatch {
                expected: 1,
                actual: 2,
            },
            "generation_mismatch",
        ),
        (SidecarError::ParentMismatch, "parent_mismatch"),
        (SidecarError::ScopeMismatch, "scope_mismatch"),
    ];

    for (err, expected_class) in cases {
        assert_eq!(err.class(), expected_class);
        assert!(!format!("{err}").is_empty());
    }
    assert_eq!(SidecarError::SubjectMismatch.class(), "subject_mismatch");
    assert!(!format!("{}", SidecarError::SubjectMismatch).is_empty());
}

#[test]
fn decode_view_rejects_non_text_cbor_map_keys() {
    let bad_map = Value::Map(vec![(Value::UInt(7), Value::Text("v".to_owned()))]);
    let Ok(bytes) = encode_canonical(&bad_map) else {
        assert!(false, "encode_canonical should succeed for valid CBOR map");
        return;
    };
    let res = decode_view(&bytes);
    assert!(matches!(
        res,
        Err(SidecarError::Field {
            field: "payload",
            problem: "view keys must be text",
        })
    ));
}

proptest! {
    #[test]
    fn snapshot_file_name_is_well_formed_and_injective(
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
    ) {
        let id_a = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest_a));
        let id_b = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest_b));

        let name_a = snapshot_file_name(&id_a);
        let name_b = snapshot_file_name(&id_b);

        let prefix = format!("{HEAD_FILE_NAME}.");
        prop_assert!(name_a.starts_with(&prefix));
        prop_assert_eq!(name_a.len(), prefix.len() + 64);
        prop_assert!(
            name_a[prefix.len()..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );

        if digest_a != digest_b {
            prop_assert_ne!(name_a, name_b);
        } else {
            prop_assert_eq!(name_a, name_b);
        }
    }

    #[test]
    fn unknown_critical_fields_and_unsupported_versions_are_rejected(
        seed in any::<[u8; 32]>(),
        subject_digest in any::<[u8; 32]>(),
        view in view_strategy(),
        extra_key in "zzz_[a-z0-9]{1,8}",
        bad_version in prop_oneof![Just(0u64), 2u64..=1000u64],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let subject_id = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let env = build_signed_envelope(subject_id, "ns", "tenant", 0, None, 100, &view, &key)?;
        let Ok(head) = SidecarHeadV1::genesis(&env, &key) else {
            return Err(TestCaseError::fail("genesis head failed"));
        };

        // 1. Unknown critical field in SidecarBodyV1.
        let Ok(Value::Map(mut body_entries)) = env.body.to_value() else {
            return Err(TestCaseError::fail("body.to_value should be a map"));
        };
        body_entries.push((Value::Text(extra_key.clone()), Value::UInt(1)));
        let body_res = SidecarBodyV1::from_value(&Value::Map(body_entries));
        prop_assert!(matches!(
            body_res,
            Err(SidecarError::Cbor(CborError::UnknownCriticalField { ref field })) if field == &extra_key
        ), "expected Err");

        // 2. Unknown critical field in SidecarEnvelopeV1.
        let Ok(Value::Map(mut env_entries)) = env.to_value() else {
            return Err(TestCaseError::fail("env.to_value should be a map"));
        };
        env_entries.push((Value::Text(extra_key.clone()), Value::Bool(true)));
        let Ok(bad_env_bytes) = encode_canonical(&Value::Map(env_entries)) else {
            return Err(TestCaseError::fail("encode_canonical failed for bad env"));
        };
        let env_res = SidecarEnvelopeV1::decode(&bad_env_bytes);
        prop_assert!(matches!(
            env_res,
            Err(SidecarError::Cbor(CborError::UnknownCriticalField { ref field })) if field == &extra_key
        ), "expected Err");

        // 3. Unknown critical field in SidecarHeadV1.
        let Ok(Value::Map(mut head_entries)) = head.to_value() else {
            return Err(TestCaseError::fail("head.to_value should be a map"));
        };
        head_entries.push((Value::Text(extra_key.clone()), Value::UInt(0)));
        let Ok(bad_head_bytes) = encode_canonical(&Value::Map(head_entries)) else {
            return Err(TestCaseError::fail("encode_canonical failed for bad head"));
        };
        let head_res = SidecarHeadV1::decode(&bad_head_bytes);
        prop_assert!(matches!(
            head_res,
            Err(SidecarError::Cbor(CborError::UnknownCriticalField { ref field })) if field == &extra_key
        ), "expected Err");

        // 4. Unsupported version in SidecarBodyV1 and SidecarHeadV1.
        let Ok(Value::Map(mut ver_body)) = env.body.to_value() else {
            return Err(TestCaseError::fail("body.to_value should be a map"));
        };
        for (k, v) in &mut ver_body {
            if matches!(k, Value::Text(s) if s == "v") {
                *v = Value::UInt(bad_version);
            }
        }
        prop_assert_ne!(bad_version, RECORD_VERSION);
        prop_assert!(matches!(
            SidecarBodyV1::from_value(&Value::Map(ver_body)),
            Err(SidecarError::UnsupportedVersion(v)) if v == bad_version
        ));

        let Ok(Value::Map(mut ver_head)) = head.to_value() else {
            return Err(TestCaseError::fail("head.to_value should be a map"));
        };
        for (k, v) in &mut ver_head {
            if matches!(k, Value::Text(s) if s == "v") {
                *v = Value::UInt(bad_version);
            }
        }
        let Ok(ver_head_bytes) = encode_canonical(&Value::Map(ver_head)) else {
            return Err(TestCaseError::fail("encode_canonical failed for bad version head"));
        };
        prop_assert!(matches!(
            SidecarHeadV1::decode(&ver_head_bytes),
            Err(SidecarError::UnsupportedVersion(v)) if v == bad_version
        ));
    }

    #[test]
    fn sign_and_verify_reject_key_suite_length_and_digest_mismatches(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        subject_digest in any::<[u8; 32]>(),
        view in view_strategy(),
        bad_suite in "[a-z0-9_-]{1,16}",
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(bad_suite != SUITE_ED25519);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let subject_id = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let Ok(payload) = encode_view(&view) else {
            return Err(TestCaseError::fail("encode_view failed"));
        };
        let Ok(body) = SidecarBodyV1::for_payload(
            subject_id,
            "ns".to_owned(),
            "tenant".to_owned(),
            0,
            None,
            42,
            "id.sidecar/v1".to_owned(),
            "signer-a".to_owned(),
            key_a.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        ) else {
            return Err(TestCaseError::fail("for_payload failed"));
        };

        // 1. Key mismatch at sign time.
        prop_assert!(matches!(
            SidecarEnvelopeV1::sign(body.clone(), payload.clone(), &key_b),
            Err(SidecarError::KeyMismatch)
        ));

        // 2. Unsupported suite at sign time.
        let mut suite_body = body.clone();
        suite_body.suite = bad_suite.clone();
        prop_assert!(matches!(
            SidecarEnvelopeV1::sign(suite_body, payload.clone(), &key_a),
            Err(SidecarError::UnsupportedSuite(ref s)) if s == &bad_suite
        ));

        // 3. Payload length mismatch at sign time.
        let mut extended = payload.clone();
        extended.push(0x00);
        prop_assert!(matches!(
            SidecarEnvelopeV1::sign(body.clone(), extended, &key_a),
            Err(SidecarError::PayloadLength { .. })
        ), "expected extended");

        // 4. Same-length digest mismatch at sign time.
        let mut flipped = payload.clone();
        if let Some(first) = flipped.first_mut() {
            *first ^= 0xFF;
            prop_assert!(matches!(
                SidecarEnvelopeV1::sign(body.clone(), flipped, &key_a),
                Err(SidecarError::Id(IdShapeError::DigestMismatch))
            ));
        }

        // 5. Unsupported suite rejected at verify time.
        let Ok(mut signed) = SidecarEnvelopeV1::sign(body, payload, &key_a) else {
            return Err(TestCaseError::fail("valid sign should succeed"));
        };
        signed.body.suite = bad_suite.clone();
        prop_assert!(matches!(
            signed.verify(&ProfileDispatch::default()),
            Err(SidecarError::UnsupportedSuite(ref s)) if s == &bad_suite
        ));
    }

    #[test]
    fn label_empty_and_overlong_values_fail_body_serialization(
        seed in any::<[u8; 32]>(),
        subject_digest in any::<[u8; 32]>(),
        field_idx in 0u8..4u8,
        use_empty in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let subject_id = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let empty_view = BTreeMap::new();
        let Ok(payload) = encode_view(&empty_view) else {
            return Err(TestCaseError::fail("encode_view failed"));
        };
        let bad_val = if use_empty {
            String::new()
        } else {
            "x".repeat(MAX_LABEL_BYTES + 1)
        };
        let (ns, tenant, domain, signer, expected_field) = match field_idx {
            0 => (bad_val, "t".to_owned(), "d".to_owned(), "s".to_owned(), "namespace_id"),
            1 => ("n".to_owned(), bad_val, "d".to_owned(), "s".to_owned(), "tenant_scope"),
            2 => ("n".to_owned(), "t".to_owned(), bad_val, "s".to_owned(), "domain_context"),
            _ => ("n".to_owned(), "t".to_owned(), "d".to_owned(), bad_val, "signer_id"),
        };

        let Ok(body) = SidecarBodyV1::for_payload(
            subject_id,
            ns,
            tenant,
            0,
            None,
            1,
            domain,
            signer,
            key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        ) else {
            return Err(TestCaseError::fail("for_payload should construct struct"));
        };
        prop_assert!(matches!(
            body.canonical_bytes(),
            Err(SidecarError::Field { field, .. }) if field == expected_field
        ), "expected Err");
    }

    #[test]
    fn multi_step_chain_with_key_rotation_enforces_cas_and_rejects_aba_or_forks(
        seed0 in any::<[u8; 32]>(),
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        subject_digest in any::<[u8; 32]>(),
        other_subject_digest in any::<[u8; 32]>(),
        ns in label_strategy(),
        tenant in label_strategy(),
        v0 in view_strategy(),
        v1 in view_strategy(),
        v2 in view_strategy(),
    ) {
        prop_assume!(subject_digest != other_subject_digest);

        let k0 = SigningKey::from_bytes(&seed0);
        let k1 = SigningKey::from_bytes(&seed1);
        let k2 = SigningKey::from_bytes(&seed2);
        let subj = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let other_subj = ContentId::new(HashProfile::RawBlake3_256, other_subject_digest);

        // Genesis (gen 0) signed with k0.
        let env0 = build_signed_envelope(subj, &ns, &tenant, 0, None, 1000, &v0, &k0)?;
        let Ok(id0) = env0.snapshot_id() else {
            return Err(TestCaseError::fail("env0 snapshot_id failed"));
        };
        let Ok(head0) = SidecarHeadV1::genesis(&env0, &k0) else {
            return Err(TestCaseError::fail("genesis failed"));
        };
        prop_assert!(head0.verify().is_ok());
        prop_assert_eq!(head0.generation, 0);
        prop_assert_eq!(head0.snapshot_id, id0);

        // Step 1 (gen 1) rotates signer key to k1.
        let env1 = build_signed_envelope(subj, &ns, &tenant, 1, Some(id0), 2000, &v1, &k1)?;
        let Ok(id1) = env1.snapshot_id() else {
            return Err(TestCaseError::fail("env1 snapshot_id failed"));
        };
        let Ok(head1) = head0.advance(&env0, &env1, &k1) else {
            return Err(TestCaseError::fail("advance 0->1 failed"));
        };
        prop_assert!(head1.verify().is_ok());
        prop_assert_eq!(head1.generation, 1);
        prop_assert_eq!(head1.snapshot_id, id1);
        prop_assert_ne!(id0, id1);

        // Step 2 (gen 2) rotates signer key to k2.
        let env2 = build_signed_envelope(subj, &ns, &tenant, 2, Some(id1), 3000, &v2, &k2)?;
        let Ok(id2) = env2.snapshot_id() else {
            return Err(TestCaseError::fail("env2 snapshot_id failed"));
        };
        let Ok(head2) = head1.advance(&env1, &env2, &k2) else {
            return Err(TestCaseError::fail("advance 1->2 failed"));
        };
        prop_assert!(head2.verify().is_ok());
        prop_assert_eq!(head2.generation, 2);
        prop_assert_eq!(head2.snapshot_id, id2);
        prop_assert_ne!(id1, id2);

        // Canonical CBOR round-trip for head2.
        let Ok(head2_bytes) = head2.canonical_bytes() else {
            return Err(TestCaseError::fail("head2.canonical_bytes failed"));
        };
        let Ok(decoded_head2) = SidecarHeadV1::decode(&head2_bytes) else {
            return Err(TestCaseError::fail("head2 decode failed"));
        };
        prop_assert_eq!(&decoded_head2, &head2);
        prop_assert!(decoded_head2.verify().is_ok());

        // ABA / stale-head rejection: advancing head2 while offering env0 or env1 as current fails.
        let env3_valid = build_signed_envelope(subj, &ns, &tenant, 3, Some(id2), 4000, &v0, &k2)?;
        prop_assert!(matches!(
            head2.advance(&env0, &env3_valid, &k2),
            Err(SidecarError::StaleHead)
        ));
        prop_assert!(matches!(
            head2.advance(&env1, &env3_valid, &k2),
            Err(SidecarError::StaleHead)
        ));

        // Skip-generation rejection (gen 4 from gen 2).
        let env4_skip = build_signed_envelope(subj, &ns, &tenant, 4, Some(id2), 4001, &v0, &k2)?;
        prop_assert!(matches!(
            head2.advance(&env2, &env4_skip, &k2),
            Err(SidecarError::GenerationMismatch { expected: 3, actual: 4 })
        ), "expected the asserted condition to hold");

        // Fork / wrong-parent rejection (parent = id0 instead of id2).
        let env3_fork = build_signed_envelope(subj, &ns, &tenant, 3, Some(id0), 4002, &v0, &k2)?;
        prop_assert!(matches!(
            head2.advance(&env2, &env3_fork, &k2),
            Err(SidecarError::ParentMismatch)
        ));

        // Subject mismatch rejection.
        let env3_other_subj =
            build_signed_envelope(other_subj, &ns, &tenant, 3, Some(id2), 4003, &v0, &k2)?;
        prop_assert!(matches!(
            head2.advance(&env2, &env3_other_subj, &k2),
            Err(SidecarError::SubjectMismatch)
        ));

        // Scope mismatch rejection (mutated tenant_scope).
        let alt_tenant = format!("{tenant}-alt");
        let env3_alt_scope =
            build_signed_envelope(subj, &ns, &alt_tenant, 3, Some(id2), 4004, &v0, &k2)?;
        prop_assert!(matches!(
            head2.advance(&env2, &env3_alt_scope, &k2),
            Err(SidecarError::ScopeMismatch)
        ));
    }
}

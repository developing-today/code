#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::sidecar_snapshot` covering canonical
//! view encode/decode round-trips, `SidecarEnvelopeV1` signing/verification
//! tamper detection, `snapshot_file_name` determinism, and `SidecarHeadV1`
//! compare-and-swap advancement invariants.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_snapshot::{
    HEAD_FILE_NAME, MAX_LABEL_BYTES, SidecarBodyV1, SidecarEnvelopeV1, SidecarError,
    SidecarHeadV1, decode_view, encode_view, snapshot_file_name,
};
use proptest::prelude::*;

fn view_strategy() -> impl Strategy<Value = BTreeMap<String, Value>> {
    prop::collection::btree_map(
        "[a-z0-9._-]{1,20}",
        prop_oneof![
            any::<u64>().prop_map(Value::UInt),
            "[a-zA-Z0-9 _-]{0,32}".prop_map(Value::Text),
            prop::collection::vec(any::<u8>(), 0..32).prop_map(Value::Bytes),
        ],
        0..10,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn encode_decode_view_roundtrips_and_rejects_non_map(
        view in view_strategy(),
        scalar in any::<u64>(),
    ) {
        let encoded = encode_view(&view).unwrap();
        let decoded = decode_view(&encoded).unwrap();
        prop_assert_eq!(decoded, view);

        let non_map = id_core::canonical_cbor::encode_canonical(&Value::UInt(scalar)).unwrap();
        prop_assert!(matches!(decode_view(&non_map), Err(SidecarError::Field { field: "payload", .. })), "expected Field payload error");
    }

    #[test]
    fn signed_envelope_roundtrips_verifies_and_detects_tampering(
        seed in prop::array::uniform32(any::<u8>()),
        wrong_seed in prop::array::uniform32(any::<u8>()),
        subject_digest in prop::array::uniform32(any::<u8>()),
        namespace_id in "[a-z0-9_-]{1,24}",
        tenant_scope in "[a-z0-9_-]{1,24}",
        signer_id in "[a-z0-9._-]{1,24}",
        created_at in any::<u64>(),
        view in view_strategy(),
    ) {
        prop_assume!(seed != wrong_seed);
        let key = SigningKey::from_bytes(&seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let subject = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let payload = encode_view(&view).unwrap();

        let body = SidecarBodyV1::for_payload(
            subject,
            namespace_id,
            tenant_scope,
            0,
            None,
            created_at,
            "id.sidecar/v1".to_owned(),
            signer_id,
            key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .unwrap();

        // Signing with a mismatched key must fail with KeyMismatch.
        prop_assert_eq!(
            SidecarEnvelopeV1::sign(body.clone(), payload.clone(), &wrong_key).unwrap_err(),
            SidecarError::KeyMismatch
        );

        let env = SidecarEnvelopeV1::sign(body, payload, &key).unwrap();
        let dispatch = ProfileDispatch::default();
        prop_assert!(env.verify(&dispatch).is_ok());

        // Canonical bytes decode back identically and yield deterministic snapshot_id & filename.
        let bytes = env.canonical_bytes().unwrap();
        let decoded = SidecarEnvelopeV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.view().unwrap(), view);

        let sid = env.snapshot_id().unwrap();
        let fname = snapshot_file_name(&sid);
        let head_prefix = format!("{}.", HEAD_FILE_NAME);
        prop_assert!(fname.starts_with(&head_prefix));
        prop_assert_eq!(fname.len(), HEAD_FILE_NAME.len() + 1 + 64);

        // Flipping a signature bit must fail with BadSignature.
        let mut bad_sig = env;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(&dispatch).unwrap_err(), SidecarError::BadSignature);
    }

    #[test]
    fn head_genesis_advance_cas_and_scope_invariants(
        seed in prop::array::uniform32(any::<u8>()),
        subject_digest in prop::array::uniform32(any::<u8>()),
        other_subject in prop::array::uniform32(any::<u8>()),
        namespace_id in "[a-z0-9_-]{1,16}",
        tenant_scope in "[a-z0-9_-]{1,16}",
        v0 in view_strategy(),
        v1 in view_strategy(),
    ) {
        prop_assume!(subject_digest != other_subject);
        let key = SigningKey::from_bytes(&seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let subject = ContentId::new(HashProfile::RawBlake3_256, subject_digest);
        let p0 = encode_view(&v0).unwrap();
        let p1 = encode_view(&v1).unwrap();

        let b0 = SidecarBodyV1::for_payload(
            subject,
            namespace_id.clone(),
            tenant_scope.clone(),
            0,
            None,
            100,
            "id.sidecar/v1".to_owned(),
            "signer-1".to_owned(),
            pub_bytes,
            HashProfile::RawBlake3_256,
            &p0,
        )
        .unwrap();
        let s0 = SidecarEnvelopeV1::sign(b0, p0, &key).unwrap();
        let head0 = SidecarHeadV1::genesis(&s0, &key).unwrap();
        prop_assert!(head0.verify().is_ok());

        // Round-trip head0 through canonical CBOR.
        let head0_rt = SidecarHeadV1::decode(&head0.canonical_bytes().unwrap()).unwrap();
        prop_assert_eq!(&head0_rt, &head0);

        // Advance to generation 1 with correct parent succeeds.
        let b1 = SidecarBodyV1::for_payload(
            subject,
            namespace_id.clone(),
            tenant_scope,
            1,
            Some(s0.snapshot_id().unwrap()),
            200,
            "id.sidecar/v1".to_owned(),
            "signer-1".to_owned(),
            pub_bytes,
            HashProfile::RawBlake3_256,
            &p1,
        )
        .unwrap();
        let s1 = SidecarEnvelopeV1::sign(b1, p1.clone(), &key).unwrap();
        let head1 = head0.advance(&s0, &s1, &key).unwrap();
        prop_assert_eq!(head1.generation, 1);
        prop_assert_eq!(head1.snapshot_id, s1.snapshot_id().unwrap());
        prop_assert!(head1.verify().is_ok());

        // Advancing head1 while presenting stale s0 must fail with StaleHead.
        prop_assert_eq!(head1.advance(&s0, &s1, &key).unwrap_err(), SidecarError::StaleHead);

        // Mid-chain scope change must fail with ScopeMismatch.
        let b_scope = SidecarBodyV1::for_payload(
            subject,
            format!("{namespace_id}-other"),
            "other-tenant".to_owned(),
            2,
            Some(s1.snapshot_id().unwrap()),
            300,
            "id.sidecar/v1".to_owned(),
            "signer-1".to_owned(),
            pub_bytes,
            HashProfile::RawBlake3_256,
            &p1,
        )
        .unwrap();
        let s_scope = SidecarEnvelopeV1::sign(b_scope, p1, &key).unwrap();
        prop_assert_eq!(head1.advance(&s1, &s_scope, &key).unwrap_err(), SidecarError::ScopeMismatch);

        // Over-length label (> MAX_LABEL_BYTES) is rejected on to_value.
        let mut bad_body = s0.body;
        bad_body.namespace_id = "x".repeat(MAX_LABEL_BYTES + 1);
        prop_assert!(matches!(bad_body.to_value(), Err(SidecarError::Field { field: "namespace_id", .. })), "expected Field namespace_id error");
    }
}

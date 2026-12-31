//! Pass 4 property-based audit suite for `id_store::sidecar_snapshot` (run `123015`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T12:30:15Z
//! - Local timestamp: 2026-12-30T06:30:15-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T12:30:15Z|2026-12-30T06:30:15-06:00`
//! - Refs: #10226, #10242, #9083, #9114
//!
//! Invariants covered:
//! 1. `encode_view` / `decode_view` canonical CBOR map round-trip and non-map rejection.
//! 2. `SidecarBodyV1::for_payload` + `SidecarEnvelopeV1::sign` / `decode` / `verify` round-trip,
//!    deterministic `snapshot_id`, and `snapshot_file_name` distinctness from `HEAD_FILE_NAME`.
//! 3. Tamper detection across payload byte flips, signature byte flips, and wrong signing keys.
//! 4. `SidecarHeadV1::genesis` and `SidecarHeadV1::advance` CAS invariants: generation-0 genesis
//!    requirement, monotonic `+1` advancement, stale-head rejection, scope continuity, and
//!    `MAX_LABEL_BYTES` boundary enforcement.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_snapshot::{
    HEAD_DOMAIN, HEAD_FILE_NAME, MAX_LABEL_BYTES, RECORD_VERSION, SidecarBodyV1, SidecarEnvelopeV1,
    SidecarError, SidecarHeadV1, decode_view, encode_view, snapshot_file_name,
};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._:/-]{0,23}"
}

fn leaf_value_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        "[a-zA-Z0-9 _.-]{0,24}".prop_map(Value::Text),
        any::<u64>().prop_map(Value::UInt),
        prop::collection::vec(any::<u8>(), 0..=24).prop_map(Value::Bytes),
        any::<bool>().prop_map(Value::Bool),
    ]
}

fn view_strategy() -> impl Strategy<Value = BTreeMap<String, Value>> {
    prop::collection::btree_map("[a-z][a-z0-9_-]{0,12}", leaf_value_strategy(), 0..=6)
}

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_view_canonical_roundtrip_and_non_map_rejection(
        view in view_strategy(),
        scalar in any::<u64>(),
    ) {
        prop_assert_eq!(RECORD_VERSION, 1);
        prop_assert_eq!(HEAD_FILE_NAME, "hash.metadata");
        prop_assert!(!HEAD_DOMAIN.is_empty());

        let encoded = encode_view(&view).map_err(err_case)?;
        let decoded = decode_view(&encoded).map_err(err_case)?;
        prop_assert_eq!(decoded, view);

        let non_map = encode_canonical(&Value::UInt(scalar)).map_err(err_case)?;
        prop_assert!(decode_view(&non_map).is_err());
    }

    #[test]
    fn prop_signed_envelope_roundtrip_tamper_and_filename_invariants(
        subject_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        ns_id in label_strategy(),
        tenant in label_strategy(),
        domain in label_strategy(),
        signer in label_strategy(),
        created_at in any::<u64>(),
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        view in view_strategy(),
        sig_flip_idx in 0usize..64usize,
    ) {
        prop_assume!(key_seed != wrong_seed);

        let key = signing_key_from_seed(key_seed);
        let wrong_key = signing_key_from_seed(wrong_seed);
        let subject_id = ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_bytes)
            .map_err(err_case)?;
        let payload = encode_view(&view).map_err(err_case)?;

        let body = SidecarBodyV1::for_payload(
            subject_id,
            ns_id,
            tenant,
            0,
            None,
            created_at,
            domain,
            signer,
            key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .map_err(err_case)?;

        // Signing with a mismatched key must fail with KeyMismatch.
        let wrong_res = SidecarEnvelopeV1::sign(body.clone(), payload.clone(), &wrong_key);
        prop_assert!(matches!(wrong_res, Err(SidecarError::KeyMismatch)), "expected the asserted refusal");;

        let envelope = SidecarEnvelopeV1::sign(body, payload, &key).map_err(err_case)?;
        let dispatch = ProfileDispatch::default();
        envelope.verify(&dispatch).map_err(err_case)?;

        let wire = envelope.canonical_bytes().map_err(err_case)?;
        let decoded = SidecarEnvelopeV1::decode(&wire).map_err(err_case)?;
        decoded.verify(&dispatch).map_err(err_case)?;
        prop_assert_eq!(&decoded, &envelope);
        prop_assert_eq!(decoded.view().map_err(err_case)?, view);

        let snap_id = envelope.snapshot_id().map_err(err_case)?;
        let fname = snapshot_file_name(&snap_id);
        prop_assert!(fname.starts_with("hash.metadata."));
        prop_assert_ne!(fname.as_str(), HEAD_FILE_NAME);
        prop_assert!(!fname.contains('/'));

        // Flipping any byte in the detached signature must fail verification.
        let mut bad_sig = envelope.clone();
        if let Some(byte) = bad_sig.signature.get_mut(sig_flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert!(matches!(bad_sig.verify(&dispatch), Err(SidecarError::BadSignature)), "expected the asserted refusal");;

        // Mutating payload bytes without re-committing must fail verification.
        let mut bad_payload = envelope;
        bad_payload.raw_payload_bytes.push(0xff);
        prop_assert!(matches!(
            bad_payload.verify(&dispatch),
            Err(SidecarError::PayloadLength { .. })
        ), "expected the asserted refusal");;
    }

    #[test]
    fn prop_head_cas_advancement_and_scope_continuity(
        subject_a in prop::collection::vec(any::<u8>(), 1..=32),
        subject_b in prop::collection::vec(any::<u8>(), 1..=32),
        ns_a in label_strategy(),
        ns_b in label_strategy(),
        tenant_a in label_strategy(),
        view_0 in view_strategy(),
        view_1 in view_strategy(),
        key_seed in any::<[u8; 32]>(),
        created_0 in any::<u64>(),
        created_1 in any::<u64>(),
    ) {
        prop_assume!(subject_a != subject_b);
        prop_assume!(ns_a != ns_b);

        let key = signing_key_from_seed(key_seed);
        let pub_key = key.verifying_key().to_bytes();
        let cid_a = ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_a).map_err(err_case)?;
        let cid_b = ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_b).map_err(err_case)?;

        let p0 = encode_view(&view_0).map_err(err_case)?;
        let body_0 = SidecarBodyV1::for_payload(
            cid_a,
            ns_a.clone(),
            tenant_a.clone(),
            0,
            None,
            created_0,
            "id.sidecar/v1".to_owned(),
            "writer-0".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &p0,
        )
        .map_err(err_case)?;
        let env_0 = SidecarEnvelopeV1::sign(body_0, p0, &key).map_err(err_case)?;
        let id_0 = env_0.snapshot_id().map_err(err_case)?;

        let head_0 = SidecarHeadV1::genesis(&env_0, &key).map_err(err_case)?;
        head_0.verify().map_err(err_case)?;
        prop_assert_eq!(head_0.generation, 0);
        prop_assert_eq!(head_0.snapshot_id, id_0);

        let head_0_wire = head_0.canonical_bytes().map_err(err_case)?;
        let head_0_dec = SidecarHeadV1::decode(&head_0_wire).map_err(err_case)?;
        prop_assert_eq!(&head_0_dec, &head_0);

        // Advancing with a valid generation-1 successor succeeds.
        let p1 = encode_view(&view_1).map_err(err_case)?;
        let body_1 = SidecarBodyV1::for_payload(
            cid_a,
            ns_a.clone(),
            tenant_a.clone(),
            1,
            Some(id_0),
            created_1,
            "id.sidecar/v1".to_owned(),
            "writer-1".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &p1,
        )
        .map_err(err_case)?;
        let env_1 = SidecarEnvelopeV1::sign(body_1, p1.clone(), &key).map_err(err_case)?;
        let head_1 = head_0.advance(&env_0, &env_1, &key).map_err(err_case)?;
        head_1.verify().map_err(err_case)?;
        prop_assert_eq!(head_1.generation, 1);

        // Stale-head replay (advancing head_1 using env_0 as current) must fail with StaleHead.
        let stale = head_1.advance(&env_0, &env_1, &key);
        prop_assert!(matches!(stale, Err(SidecarError::StaleHead)), "expected the asserted refusal");;

        // Cross-namespace splice must fail with ScopeMismatch.
        let bad_ns_body = SidecarBodyV1::for_payload(
            cid_a,
            ns_b,
            tenant_a.clone(),
            1,
            Some(id_0),
            created_1,
            "id.sidecar/v1".to_owned(),
            "writer-1".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &p1,
        )
        .map_err(err_case)?;
        let bad_ns_env = SidecarEnvelopeV1::sign(bad_ns_body, p1.clone(), &key).map_err(err_case)?;
        prop_assert!(matches!(
            head_0.advance(&env_0, &bad_ns_env, &key),
            Err(SidecarError::ScopeMismatch)
        ), "expected the asserted refusal");;

        // Cross-subject splice must fail with SubjectMismatch.
        let bad_sub_body = SidecarBodyV1::for_payload(
            cid_b,
            ns_a,
            tenant_a,
            1,
            Some(id_0),
            created_1,
            "id.sidecar/v1".to_owned(),
            "writer-1".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &p1,
        )
        .map_err(err_case)?;
        let bad_sub_env = SidecarEnvelopeV1::sign(bad_sub_body, p1, &key).map_err(err_case)?;
        prop_assert!(matches!(
            head_0.advance(&env_0, &bad_sub_env, &key),
            Err(SidecarError::SubjectMismatch)
        ), "expected the asserted refusal");;
    }

    #[test]
    fn prop_label_length_bounds_reject_empty_and_oversize(
        subject_bytes in prop::collection::vec(any::<u8>(), 1..=16),
        extra in 1usize..=16usize,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = signing_key_from_seed(key_seed);
        let pub_key = key.verifying_key().to_bytes();
        let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_bytes).map_err(err_case)?;
        let payload = encode_view(&BTreeMap::new()).map_err(err_case)?;

        let too_long = "a".repeat(MAX_LABEL_BYTES + extra);
        let body_long = SidecarBodyV1::for_payload(
            cid,
            too_long,
            "tenant".to_owned(),
            0,
            None,
            0,
            "domain".to_owned(),
            "signer".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &payload,
        )
        .map_err(err_case)?;
        prop_assert!(matches!(
            body_long.canonical_bytes(),
            Err(SidecarError::Field { field: "namespace_id", .. })
        ), "expected the asserted refusal");;

        let body_empty = SidecarBodyV1::for_payload(
            cid,
            "ns".to_owned(),
            String::new(),
            0,
            None,
            0,
            "domain".to_owned(),
            "signer".to_owned(),
            pub_key,
            HashProfile::RawBlake3_256,
            &payload,
        )
        .map_err(err_case)?;
        prop_assert!(matches!(
            body_empty.canonical_bytes(),
            Err(SidecarError::Field { field: "tenant_scope", .. })
        ), "expected the asserted refusal");;
    }
}

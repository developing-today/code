//! Pass-5 property-based audit tests for `id_store::sidecar_snapshot` (Refs #10226).
//!
//! Validates:
//! - Canonical CBOR `encode_view` / `decode_view` round-trip and deterministic encoding.
//! - `SidecarEnvelopeV1` sign/decode/verify round-trip, post-signing `SnapshotId` and
//!   `snapshot_file_name` formatting, and fail-closed tamper detection.
//! - `SidecarHeadV1::genesis` and compare-and-swap `advance` across multi-generation
//!   chains, plus fail-closed rejection of stale heads, subject/scope/generation/parent
//!   mismatches, empty/oversized labels, and mismatched signing keys.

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

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9._/-]{1,24}"
}

fn arb_cbor_leaf() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<u64>().prop_map(Value::UInt),
        any::<bool>().prop_map(Value::Bool),
        "[a-zA-Z0-9 _.-]{0,32}".prop_map(Value::Text),
        prop::collection::vec(any::<u8>(), 0..32).prop_map(Value::Bytes),
    ]
}

fn arb_view() -> impl Strategy<Value = BTreeMap<String, Value>> {
    prop::collection::btree_map(arb_label(), arb_cbor_leaf(), 0..8)
}

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn build_envelope(
    subject_bytes: &[u8],
    namespace_id: &str,
    tenant_scope: &str,
    generation: u64,
    parent: Option<id_store::sidecar_snapshot::SnapshotId>,
    created_at: u64,
    signer_id: &str,
    key: &SigningKey,
    view: &BTreeMap<String, Value>,
) -> Result<SidecarEnvelopeV1, TestCaseError> {
    let subject = ContentId::of_bytes(HashProfile::RawBlake3_256, subject_bytes)
        .map_err(|err| TestCaseError::fail(format!("subject content id failed: {err:?}")))?;
    let payload = encode_view(view)
        .map_err(|err| TestCaseError::fail(format!("encode_view failed: {err:?}")))?;
    let body = SidecarBodyV1::for_payload(
        subject,
        namespace_id.to_owned(),
        tenant_scope.to_owned(),
        generation,
        parent,
        created_at,
        "id.sidecar/v1".to_owned(),
        signer_id.to_owned(),
        key.verifying_key().to_bytes(),
        HashProfile::RawBlake3_256,
        &payload,
    )
    .map_err(|err| TestCaseError::fail(format!("for_payload failed: {err:?}")))?;
    SidecarEnvelopeV1::sign(body, payload, key)
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err:?}")))
}

proptest! {
    #[test]
    fn view_and_envelope_roundtrip_and_tamper_rejection(
        subject_seed in any::<[u8; 16]>(),
        key_seed in any::<[u8; 32]>(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        created_at in any::<u64>(),
        view in arb_view(),
        flip_idx in any::<usize>(),
    ) {
        let encoded_a = encode_view(&view)
            .map_err(|err| TestCaseError::fail(format!("encode_view a failed: {err:?}")))?;
        let encoded_b = encode_view(&view)
            .map_err(|err| TestCaseError::fail(format!("encode_view b failed: {err:?}")))?;
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded_view = decode_view(&encoded_a)
            .map_err(|err| TestCaseError::fail(format!("decode_view failed: {err:?}")))?;
        prop_assert_eq!(&decoded_view, &view);

        let key = signing_key(key_seed);
        let env = build_envelope(
            &subject_seed,
            &ns,
            &tenant,
            0,
            None,
            created_at,
            &signer,
            &key,
            &view,
        )?;

        let wire = env.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err:?}")))?;
        let decoded = SidecarEnvelopeV1::decode(&wire)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err:?}")))?;
        prop_assert_eq!(&decoded, &env);

        let dispatch = ProfileDispatch::default();
        prop_assert!(decoded.verify(&dispatch).is_ok());

        let roundtrip_view = decoded.view()
            .map_err(|err| TestCaseError::fail(format!("view failed: {err:?}")))?;
        prop_assert_eq!(&roundtrip_view, &view);

        let snap_id = decoded.snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("snapshot_id failed: {err:?}")))?;
        let fname = snapshot_file_name(&snap_id);
        let prefix = format!("{HEAD_FILE_NAME}.");
        prop_assert!(fname.starts_with(&prefix));
        prop_assert_eq!(fname.len(), prefix.len() + 64);

        // Flip one signature bit -> BadSignature.
        let mut bad_sig = decoded.clone();
        bad_sig.signature[flip_idx % 64] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(&dispatch), Err(SidecarError::BadSignature));

        // Flip one payload byte -> digest mismatch (non-empty CBOR map is always >= 1 byte).
        let mut bad_payload = decoded;
        let idx = flip_idx % bad_payload.raw_payload_bytes.len();
        bad_payload.raw_payload_bytes[idx] ^= 0xff;
        prop_assert!(bad_payload.verify(&dispatch).is_err());
    }

    #[test]
    fn head_genesis_and_cas_advance_invariants(
        subject_a in any::<[u8; 16]>(),
        subject_b in any::<[u8; 16]>(),
        key_seed in any::<[u8; 32]>(),
        ns in arb_label(),
        tenant in arb_label(),
        signer in arb_label(),
        view0 in arb_view(),
        view1 in arb_view(),
        view2 in arb_view(),
    ) {
        prop_assume!(subject_a != subject_b);
        let key = signing_key(key_seed);

        let env0 = build_envelope(&subject_a, &ns, &tenant, 0, None, 100, &signer, &key, &view0)?;
        let id0 = env0.snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("id0 failed: {err:?}")))?;

        let head0 = SidecarHeadV1::genesis(&env0, &key)
            .map_err(|err| TestCaseError::fail(format!("genesis failed: {err:?}")))?;
        prop_assert_eq!(head0.generation, 0);
        prop_assert_eq!(head0.snapshot_id, id0);
        prop_assert!(head0.verify().is_ok());

        // Canonical CBOR round-trip for head.
        let head0_bytes = head0.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("head0 canonical_bytes failed: {err:?}")))?;
        let head0_decoded = SidecarHeadV1::decode(&head0_bytes)
            .map_err(|err| TestCaseError::fail(format!("head0 decode failed: {err:?}")))?;
        prop_assert_eq!(&head0_decoded, &head0);
        prop_assert!(head0_decoded.verify().is_ok());

        // Valid advance 0 -> 1.
        let env1 = build_envelope(&subject_a, &ns, &tenant, 1, Some(id0), 200, &signer, &key, &view1)?;
        let id1 = env1.snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("id1 failed: {err:?}")))?;
        let head1 = head0.advance(&env0, &env1, &key)
            .map_err(|err| TestCaseError::fail(format!("advance 0->1 failed: {err:?}")))?;
        prop_assert_eq!(head1.generation, 1);
        prop_assert_eq!(head1.snapshot_id, id1);
        prop_assert!(head1.verify().is_ok());

        // Valid advance 1 -> 2.
        let env2 = build_envelope(&subject_a, &ns, &tenant, 2, Some(id1), 300, &signer, &key, &view2)?;
        let id2 = env2.snapshot_id()
            .map_err(|err| TestCaseError::fail(format!("id2 failed: {err:?}")))?;
        let head2 = head1.advance(&env1, &env2, &key)
            .map_err(|err| TestCaseError::fail(format!("advance 1->2 failed: {err:?}")))?;
        prop_assert_eq!(head2.generation, 2);
        prop_assert_eq!(head2.snapshot_id, id2);

        // Stale head: offering env0 against head1 fails with StaleHead.
        prop_assert_eq!(head1.advance(&env0, &env2, &key), Err(SidecarError::StaleHead));

        // Subject mismatch fails with SubjectMismatch.
        let wrong_subject = build_envelope(&subject_b, &ns, &tenant, 2, Some(id1), 301, &signer, &key, &view2)?;
        prop_assert_eq!(head1.advance(&env1, &wrong_subject, &key), Err(SidecarError::SubjectMismatch));

        // Scope mismatch fails with ScopeMismatch.
        let wrong_ns = format!("{ns}-other");
        let wrong_scope = build_envelope(&subject_a, &wrong_ns, &tenant, 2, Some(id1), 302, &signer, &key, &view2)?;
        prop_assert_eq!(head1.advance(&env1, &wrong_scope, &key), Err(SidecarError::ScopeMismatch));

        // Generation jump fails with GenerationMismatch.
        let wrong_generation = build_envelope(&subject_a, &ns, &tenant, 3, Some(id1), 303, &signer, &key, &view2)?;
        prop_assert_eq!(
            head1.advance(&env1, &wrong_generation, &key),
            Err(SidecarError::GenerationMismatch { expected: 2, actual: 3 })
        );

        // Wrong parent fails with ParentMismatch.
        let wrong_parent = build_envelope(&subject_a, &ns, &tenant, 2, Some(id0), 304, &signer, &key, &view2)?;
        prop_assert_eq!(head1.advance(&env1, &wrong_parent, &key), Err(SidecarError::ParentMismatch));
    }

    #[test]
    fn label_bounds_and_key_mismatch_rejected(
        subject_seed in any::<[u8; 16]>(),
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        extra in 1_usize..32,
    ) {
        prop_assume!(key_seed_a != key_seed_b);
        let key_a = signing_key(key_seed_a);
        let key_b = signing_key(key_seed_b);
        let subject = ContentId::of_bytes(HashProfile::RawBlake3_256, &subject_seed)
            .map_err(|err| TestCaseError::fail(format!("subject id failed: {err:?}")))?;
        let payload = encode_view(&BTreeMap::new())
            .map_err(|err| TestCaseError::fail(format!("encode empty view failed: {err:?}")))?;

        // Wrong signing key -> KeyMismatch.
        let body = SidecarBodyV1::for_payload(
            subject,
            "ns".to_owned(),
            "tenant".to_owned(),
            0,
            None,
            1,
            "id.sidecar/v1".to_owned(),
            "signer".to_owned(),
            key_a.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .map_err(|err| TestCaseError::fail(format!("for_payload failed: {err:?}")))?;
        prop_assert_eq!(
            SidecarEnvelopeV1::sign(body.clone(), payload, &key_b),
            Err(SidecarError::KeyMismatch)
        );

        // Empty namespace_id -> Field error.
        let mut empty_ns = body.clone();
        empty_ns.namespace_id = String::new();
        let empty_ns_rejected = matches!(
            empty_ns.to_value(),
            Err(SidecarError::Field {
                field: "namespace_id",
                ..
            })
        );
        prop_assert!(empty_ns_rejected);

        // Oversized tenant_scope -> Field error.
        let mut oversized_scope = body;
        oversized_scope.tenant_scope = "a".repeat(MAX_LABEL_BYTES + extra);
        let oversized_scope_rejected = matches!(
            oversized_scope.to_value(),
            Err(SidecarError::Field {
                field: "tenant_scope",
                ..
            })
        );
        prop_assert!(oversized_scope_rejected);
    }
}

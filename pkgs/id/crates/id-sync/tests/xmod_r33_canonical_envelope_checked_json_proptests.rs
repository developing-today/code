//! Property-based tests for `canonical_envelope` and `checked_json` invariants
//! (Run 33, Rank 2 `43ae5bfa05609b48`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1,
};
use proptest::prelude::*;

fn make_signed_envelope(
    key: &SigningKey,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    body_kind: BodyKindV1,
    journal_link: Option<JournalLinkV1>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let issuer = key.verifying_key().to_bytes();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience,
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world:write".to_owned()],
            root_expires_at_ms: expires_at_ms,
            links: Vec::new(),
        },
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(key).expect("canonical envelope signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn canonical_envelope_encode_decode_verify_round_trip(
        key_seed in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in 1u64..1_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let env = make_signed_envelope(
            &key,
            env_id,
            AudienceV1::World(world_id),
            BodyKindV1::WorldAction,
            None,
            1_000,
            10_000,
            nonce,
            payload,
        );

        let encoded = env.encode().expect("envelope encodes");
        let decoded = CanonicalEnvelopeV1::decode(&encoded).expect("envelope decodes");
        prop_assert_eq!(decoded.clone(), env.clone());
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Tampering signature breaks verify().
        let mut tampered = decoded;
        tampered.signature.0[0] ^= 0xff;
        prop_assert_eq!(tampered.verify(), Err(EnvelopeError::BadSignature));
    }

    #[test]
    fn reply_route_round_trip_and_hash_determinism(
        adapter in "[a-z0-9-]{1,24}",
        address in prop::collection::vec(any::<u8>(), 0..48),
        min_security_tier in 0u8..4u8,
        correlation in proptest::option::of(prop::collection::vec(any::<u8>(), 0..16)),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let bytes = route.encode().expect("reply route encodes");
        let decoded = ReplyRouteV1::decode(&bytes).expect("reply route decodes");
        prop_assert_eq!(decoded.clone(), route.clone());
        prop_assert_eq!(decoded.hash().unwrap(), route.hash().unwrap());
    }

    #[test]
    fn admission_enforces_time_window_duplicates_and_monotonic_nonces(
        key_seed in any::<[u8; 32]>(),
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce1 in 2u64..1000u64,
    ) {
        prop_assume!(id1 != id2);
        let key = SigningKey::from_bytes(&key_seed);
        let env1 = make_signed_envelope(
            &key,
            id1,
            AudienceV1::World(world_id),
            BodyKindV1::WorldAction,
            None,
            1_000,
            5_000,
            nonce1,
            b"hello".to_vec(),
        );

        let mut admission = Admission::new();
        // Before not_before_ms -> NotYetValid.
        prop_assert_eq!(
            admission.admit(&env1, 999, |_| false),
            Err(AdmissionError::NotYetValid(1_000))
        );
        // After expires_at_ms -> Expired.
        prop_assert_eq!(
            admission.admit(&env1, 5_001, |_| false),
            Err(AdmissionError::Expired(5_000))
        );
        // Within window -> Fresh, then identical delivery -> Duplicate.
        prop_assert_eq!(admission.admit(&env1, 2_000, |_| false), Ok(Admitted::Fresh));
        prop_assert_eq!(admission.admit(&env1, 2_000, |_| false), Ok(Admitted::Duplicate));

        // Lower or equal nonce with a different envelope_id -> StaleNonce.
        let stale = make_signed_envelope(
            &key,
            id2,
            AudienceV1::World(world_id),
            BodyKindV1::WorldAction,
            None,
            1_000,
            5_000,
            nonce1 - 1,
            b"older".to_vec(),
        );
        prop_assert_eq!(
            admission.admit(&stale, 2_000, |_| false),
            Err(AdmissionError::StaleNonce {
                nonce: nonce1 - 1,
                last: nonce1,
            })
        );
    }

    #[test]
    fn journal_buffer_reorders_out_of_order_chain_and_enforces_limit(
        key_seed in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let e0 = make_signed_envelope(
            &key,
            [0u8; 16],
            AudienceV1::World(world_id),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            0,
            10_000,
            0,
            b"entry-0".to_vec(),
        );
        let h0 = e0.content_hash().unwrap();
        let e1 = make_signed_envelope(
            &key,
            [1u8; 16],
            AudienceV1::World(world_id),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h0,
                seq: 1,
            }),
            0,
            10_000,
            0,
            b"entry-1".to_vec(),
        );

        let mut buf = JournalBuffer::new(1);
        // Out-of-order seq 1 buffers cleanly.
        let out_first = buf.push(e1.clone()).expect("seq 1 buffers");
        prop_assert!(out_first.is_empty());
        prop_assert_eq!(buf.buffered_len(), 1);

        // Buffer limit = 1 refuses another future seq.
        let e2 = make_signed_envelope(
            &key,
            [2u8; 16],
            AudienceV1::World(world_id),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: e1.content_hash().unwrap(),
                seq: 2,
            }),
            0,
            10_000,
            0,
            b"entry-2".to_vec(),
        );
        prop_assert_eq!(buf.push(e2), Err(JournalBufferError::Full { limit: 1 }));

        // Arriving seq 0 drains both seq 0 and buffered seq 1 in order.
        let drained = buf.push(e0).expect("seq 0 drains contiguous prefix");
        prop_assert_eq!(drained.len(), 2);
        prop_assert_eq!(buf.buffered_len(), 0);
    }

    #[test]
    fn checked_json_unique_key_contract_refuses_duplicates(
        key in "[a-z]{1,12}",
        v1 in 0u64..1000u64,
        v2 in 0u64..1000u64,
    ) {
        let dup_json = format!("{{\"{key}\":{v1},\"{key}\":{v2}}}");
        let dup_res: Result<serde_json::Value, _> =
            from_slice_without_duplicate_keys(dup_json.as_bytes());
        prop_assert!(dup_res.is_err());

        let clean_json = format!("{{\"{key}\":{v1}}}");
        let ok_res: Result<serde_json::Value, _> =
            from_slice_without_duplicate_keys(clean_json.as_bytes());
        prop_assert!(ok_res.is_ok());
    }
}

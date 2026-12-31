//! Property-based tests for `id_sync::canonical_envelope` (Crate Audit 1A, run 20261228-050116).
//!
//! Covers `ReplyRouteV1` canonical postcard round-trips and deterministic hashing,
//! `check_carrier_floor` / `check_reply_route_floor` tier enforcement,
//! `CapabilityChainV1` delegation attenuation and holder checks,
//! `CanonicalEnvelopeV1` sign/encode/decode/verify/tamper detection,
//! `to_frame` / `open_frame` / `bind_reply_route` binding, and `Admission`
//! validity windows, revocation, replay deduplication, and journal ordering.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EXT_REPLY_ROUTE, EnvelopeError, EnvelopeFieldsV1,
    JournalLinkV1, PayloadV1, ReplyRouteV1, bind_reply_route, check_carrier_floor,
    check_reply_route_floor, open_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_adapter() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("https-sse".to_owned()),
        Just("wss".to_owned()),
        Just("mqtt".to_owned()),
        Just("rest".to_owned()),
    ]
}

fn arb_body_kind() -> impl Strategy<Value = BodyKindV1> {
    prop_oneof![
        Just(BodyKindV1::WorldAction),
        Just(BodyKindV1::JournalAppend),
        Just(BodyKindV1::CapDelegate),
        Just(BodyKindV1::CapRevoke),
        Just(BodyKindV1::SyncRange),
        Just(BodyKindV1::ReceiptAck),
    ]
}

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z][a-z0-9._-]{0,20}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_sorted_scope(min: usize, max: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{2,8}:[a-z]{2,8}", min..=max)
        .prop_map(|s| s.into_iter().collect())
}

fn make_root_chain(
    root_key: &SigningKey,
    scope: Vec<String>,
    expires_at_ms: u64,
) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: root_key.verifying_key().to_bytes(),
        root_scope: scope,
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

fn data_frame_kind() -> FrameKind {
    FrameKind::from_wire(1).expect("wire kind 1 is valid")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn reply_route_canonical_roundtrip_deterministic_hash_and_trailing_bytes_rejected(
        adapter in arb_adapter(),
        address in prop::collection::vec(any::<u8>(), 0..=48),
        min_security_tier in 0u8..=2,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().expect("encode ReplyRouteV1");
        let decoded = ReplyRouteV1::decode(&encoded).expect("decode ReplyRouteV1");
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().expect("hash1"), decoded.hash().expect("hash2"));
        prop_assert!(check_reply_route_floor(&route).is_ok());

        let mut bad = encoded;
        bad.extend_from_slice(&trailing);
        prop_assert!(matches!(ReplyRouteV1::decode(&bad), Err(EnvelopeError::Malformed(_))), "expected Err");
    }

    #[test]
    fn check_carrier_floor_enforces_tier_and_encryption_elevation(
        adapter in arb_adapter(),
        unknown in "unknown_[a-z]{3,10}",
    ) {
        for floor in 0u8..=2 {
            prop_assert_eq!(check_carrier_floor(&adapter, floor, false).expect("floor ok"), 2);
        }
        prop_assert!(matches!(
            check_carrier_floor(&adapter, 3, false),
            Err(EnvelopeError::CarrierDowngrade { tier: 2, required: 3, .. })
        ), "expected Err(EnvelopeError::ReplyRoute)");
        prop_assert_eq!(check_carrier_floor(&adapter, 3, true).expect("encrypted floor 3"), 3);

        prop_assert!(matches!(
            check_carrier_floor(&unknown, 0, true),
            Err(EnvelopeError::UnknownCarrier(_))
        ), "expected Err(EnvelopeError::UnknownCarrier)");
    }

    #[test]
    fn capability_chain_delegation_attenuates_scope_and_rejects_wrong_holder(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        root_scope in arb_sorted_scope(2, 5),
        root_exp in 2_000u64..100_000,
    ) {
        prop_assume!(root_seed != mid_seed && mid_seed != leaf_seed && root_seed != leaf_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let mut chain = make_root_chain(&root_key, root_scope.clone(), root_exp);
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.cap_ids().expect("root cap_ids").len(), 1);

        prop_assert!(matches!(
            chain.delegate(&mid_key, leaf_key.verifying_key().to_bytes(), root_scope[..1].to_vec(), root_exp),
            Err(EnvelopeError::Chain(_))
        ), "expected Err(EnvelopeError::Chain)");

        let sub_scope = root_scope[..1].to_vec();
        let sub_exp = root_exp - 100;
        chain
            .delegate(&root_key, mid_key.verifying_key().to_bytes(), sub_scope.clone(), sub_exp)
            .expect("delegate root -> mid");
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), mid_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), sub_scope.as_slice());
        prop_assert_eq!(chain.cap_ids().expect("2 cap_ids").len(), 2);

        let mut widened = chain;
        widened
            .delegate(&mid_key, leaf_key.verifying_key().to_bytes(), root_scope, sub_exp)
            .expect("sign widened link");
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))), "expected Err");
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        scope in arb_sorted_scope(1, 3),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        replay_nonce in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer: key.verifying_key().to_bytes(),
            audience,
            reply_route_hash: None,
            capability_proof: make_root_chain(&key, scope, 0),
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };
        let env = fields.sign(&key).expect("sign envelope");
        prop_assert!(env.verify().is_ok());

        let encoded = env.encode().expect("encode envelope");
        let decoded = CanonicalEnvelopeV1::decode(&encoded).expect("decode envelope");
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(env.content_hash().expect("hash1"), decoded.content_hash().expect("hash2"));

        let mut tampered_sig = env.clone();
        tampered_sig.signature.0[0] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify(), Err(EnvelopeError::BadSignature));

        let mut bad_ver = env;
        bad_ver.fields.env_version = ENV_VERSION + 1;
        prop_assert_eq!(bad_ver.verify(), Err(EnvelopeError::UnsupportedVersion(ENV_VERSION + 1)));
    }

    #[test]
    fn frame_reply_route_binding_roundtrips_and_rejects_mismatch_or_omission(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        adapter in arb_adapter(),
        address in prop::collection::vec(any::<u8>(), 1..=24),
        scope in arb_sorted_scope(1, 2),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier: 2,
            correlation: None,
        };
        let route_hash = route.hash().expect("route hash");
        let env = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer: key.verifying_key().to_bytes(),
            audience: AudienceV1::World([7u8; 32]),
            reply_route_hash: Some(route_hash),
            capability_proof: make_root_chain(&key, scope, 0),
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: 1,
            payload: PayloadV1::Inline(vec![42]),
        }
        .sign(&key)
        .expect("sign with route");

        let base_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: data_frame_kind().wire(),
            flags: 0,
            sender: key.verifying_key().to_bytes(),
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 1000,
            extensions: Vec::new(),
            payload: Vec::new(),
        };

        prop_assert!(matches!(
            env.to_frame(base_frame.clone(), None),
            Err(EnvelopeError::ReplyRoute(_))
        ), "expected None");

        let frame_bytes = env.to_frame(base_frame, Some(&route)).expect("to_frame");
        let (opened_env, opened_route) = open_frame(&frame_bytes).expect("open_frame");
        prop_assert_eq!(&opened_env, &env);
        prop_assert_eq!(opened_route, Some(route));

        let mut stripped = FrameV1::decode(&frame_bytes).expect("decode frame");
        stripped.extensions.retain(|(k, _)| *k != EXT_REPLY_ROUTE);
        prop_assert!(matches!(
            bind_reply_route(&opened_env, &stripped),
            Err(EnvelopeError::ReplyRoute(_))
        ), "expected Err(EnvelopeError::ReplyRoute)");
    }

    #[test]
    fn admission_enforces_validity_window_revocation_and_replay_dedup(
        seed in any::<[u8; 32]>(),
        env_id1 in any::<[u8; 16]>(),
        env_id2 in any::<[u8; 16]>(),
        scope in arb_sorted_scope(1, 2),
        not_before in 1_000u64..10_000,
        window in 100u64..5_000,
    ) {
        prop_assume!(env_id1 != env_id2);
        let key = SigningKey::from_bytes(&seed);
        let expires = not_before + window;

        let make_env = |id: [u8; 16], nonce: u64, payload: Vec<u8>| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: id,
                issuer: key.verifying_key().to_bytes(),
                audience: AudienceV1::Node([9u8; 32]),
                reply_route_hash: None,
                capability_proof: make_root_chain(&key, scope.clone(), expires),
                body_kind: BodyKindV1::WorldAction,
                journal_link: None,
                not_before_ms: not_before,
                expires_at_ms: expires,
                replay_nonce: nonce,
                payload: PayloadV1::Inline(payload),
            }
            .sign(&key)
            .expect("sign env")
        };

        let env1 = make_env(env_id1, 10, vec![1, 2]);
        let mut admission = Admission::new();

        prop_assert_eq!(
            admission.admit(&env1, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        prop_assert_eq!(
            admission.admit(&env1, expires + 1, |_| false),
            Err(AdmissionError::Expired(expires))
        );
        let root_cap = env1.fields.capability_proof.root_cap_id().expect("root_cap_id");
        prop_assert_eq!(
            admission.admit(&env1, not_before, |cap| *cap == root_cap),
            Err(AdmissionError::Revoked(root_cap))
        );
        let zero_nonce_env = make_env(env_id2, 0, vec![9]);
        prop_assert_eq!(
            admission.admit(&zero_nonce_env, not_before, |_| false),
            Err(AdmissionError::UnorderedZeroNonce)
        );

        prop_assert_eq!(admission.admit(&env1, not_before, |_| false), Ok(Admitted::Fresh));
        prop_assert_eq!(admission.admit(&env1, not_before, |_| false), Ok(Admitted::Duplicate));

        let conflicting = make_env(env_id1, 11, vec![3, 4]);
        prop_assert_eq!(
            admission.admit(&conflicting, not_before, |_| false),
            Err(AdmissionError::Conflict)
        );

        let stale = make_env(env_id2, 10, vec![5]);
        prop_assert_eq!(
            admission.admit(&stale, not_before, |_| false),
            Err(AdmissionError::StaleNonce { nonce: 10, last: 10 })
        );
    }

    #[test]
    fn admission_enforces_journal_sequence_order_and_predecessor_hash(
        seed in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        id0 in any::<[u8; 16]>(),
        id1 in any::<[u8; 16]>(),
        id_bad in any::<[u8; 16]>(),
        scope in arb_sorted_scope(1, 2),
    ) {
        prop_assume!(id0 != id1 && id1 != id_bad && id0 != id_bad);
        let key = SigningKey::from_bytes(&seed);

        let make_journal_env = |id: [u8; 16], seq: u64, prev_hash: [u8; 32], byte: u8| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: id,
                issuer: key.verifying_key().to_bytes(),
                audience: AudienceV1::GraphNamespace("world.main".to_owned()),
                reply_route_hash: None,
                capability_proof: make_root_chain(&key, scope.clone(), 0),
                body_kind: BodyKindV1::JournalAppend,
                journal_link: Some(JournalLinkV1 {
                    start_id,
                    prev_hash,
                    seq,
                }),
                not_before_ms: 0,
                expires_at_ms: 0,
                replay_nonce: 0,
                payload: PayloadV1::Inline(vec![byte]),
            }
            .sign(&key)
            .expect("sign journal env")
        };

        let mut admission = Admission::new();

        let early_seq1 = make_journal_env(id1, 1, [0u8; 32], 2);
        prop_assert_eq!(
            admission.admit(&early_seq1, 100, |_| false),
            Err(AdmissionError::JournalGap { expected: 0, received: 1 })
        );

        let bad_genesis = make_journal_env(id_bad, 0, [1u8; 32], 0);
        prop_assert_eq!(
            admission.admit(&bad_genesis, 100, |_| false),
            Err(AdmissionError::JournalFork(0))
        );

        let genesis = make_journal_env(id0, 0, [0u8; 32], 1);
        let genesis_hash = genesis.content_hash().expect("genesis hash");
        prop_assert_eq!(admission.admit(&genesis, 100, |_| false), Ok(Admitted::Fresh));

        let mut wrong_prev = genesis_hash;
        wrong_prev[0] ^= 0xFF;
        let forked = make_journal_env(id_bad, 1, wrong_prev, 3);
        prop_assert_eq!(
            admission.admit(&forked, 101, |_| false),
            Err(AdmissionError::JournalFork(1))
        );

        let seq1 = make_journal_env(id1, 1, genesis_hash, 2);
        prop_assert_eq!(admission.admit(&seq1, 102, |_| false), Ok(Admitted::Fresh));
    }
}

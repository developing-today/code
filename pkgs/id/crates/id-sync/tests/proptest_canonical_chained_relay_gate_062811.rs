#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `canonical_envelope`, `chained_message`, and `relay_gate`.
//! Refs #4406, #20785.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CapabilityChainV1, CanonicalEnvelopeV1, ENV_VERSION,
    EnvelopeFieldsV1, JournalBuffer, JournalLinkV1, PayloadV1, ReplyRouteV1,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayedMessage,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn make_signed_canonical(
    key: &SigningKey,
    env_id: [u8; 16],
    world_id: [u8; 32],
    body_kind: BodyKindV1,
    journal_link: Option<JournalLinkV1>,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let issuer = key.verifying_key().to_bytes();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id: env_id,
        issuer,
        audience: AudienceV1::World(world_id),
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.write".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        },
        body_kind,
        journal_link,
        not_before_ms: 0,
        expires_at_ms: 0,
        replay_nonce: if journal_link.is_some() { 0 } else { 1 },
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(key).unwrap()
}

proptest! {
    #[test]
    fn canonical_envelope_and_reply_route_roundtrip_and_tamper_detection(
        key_bytes in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..128),
        addr in proptest::collection::vec(any::<u8>(), 1..64),
        min_tier in 0u8..=4,
    ) {
        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: addr,
            min_security_tier: min_tier,
            correlation: Some(vec![1, 2, 3]),
        };
        let route_bytes = route.encode().unwrap();
        let decoded_route = ReplyRouteV1::decode(&route_bytes).unwrap();
        prop_assert_eq!(&decoded_route, &route);
        prop_assert_eq!(decoded_route.hash().unwrap(), route.hash().unwrap());

        let key = SigningKey::from_bytes(&key_bytes);
        let env = make_signed_canonical(
            &key,
            env_id,
            world_id,
            BodyKindV1::WorldAction,
            None,
            payload,
        );
        prop_assert!(env.verify().is_ok());

        let encoded = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Flipping a payload byte breaks signature verification.
        let mut tampered = env;
        if let PayloadV1::Inline(ref mut bytes) = tampered.fields.payload {
            bytes[0] ^= 0xff;
        }
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn journal_buffer_releases_out_of_order_chain_contiguously_when_genesis_arrives(
        key_bytes in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let e0 = make_signed_canonical(
            &key,
            [0u8; 16],
            world_id,
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            b"entry-0".to_vec(),
        );
        let h0 = e0.content_hash().unwrap();
        let e1 = make_signed_canonical(
            &key,
            [1u8; 16],
            world_id,
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h0,
                seq: 1,
            }),
            b"entry-1".to_vec(),
        );
        let h1 = e1.content_hash().unwrap();
        let e2 = make_signed_canonical(
            &key,
            [2u8; 16],
            world_id,
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h1,
                seq: 2,
            }),
            b"entry-2".to_vec(),
        );

        let mut buf = JournalBuffer::new(8);
        // Push seq 2 and seq 1 before seq 0: both must buffer without releasing.
        prop_assert!(buf.push(e2.clone()).unwrap().is_empty());
        prop_assert!(buf.push(e1.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Pushing genesis seq 0 flushes all three in exact order.
        let released = buf.push(e0.clone()).unwrap();
        prop_assert_eq!(released, vec![e0, e1, e2]);
        prop_assert_eq!(buf.buffered_len(), 0);
    }

    #[test]
    fn relay_gate_forwards_authorized_once_dedupes_repeat_and_rejects_unauthorized(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        seq in any::<u64>(),
        at in 1u64..1_000_000,
        bytes in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-alpha",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes },
            at,
        )
        .unwrap();
        let msg_id = env.message_id().unwrap();
        let relayed = RelayedMessage::new(env.clone());

        // Unauthorized frontier refuses with NotAuthorized.
        let mut empty_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert!(matches!(
            empty_gate.decide(&relayed, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected Refuse");

        // Authorized frontier forwards once, preserving message_id and appending 1 hop.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-alpha", &env.origin);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let first = gate.decide(&relayed, at + 1);
        let GateDecision::Forward(forwarded) = first else {
            prop_assert!(false, "unexpected refusal: {first:?}");
            unreachable!();
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), msg_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate.forwarded(), 1);

        // Second submission of the same message is refused as Duplicate.
        prop_assert_eq!(
            gate.decide(&relayed, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // DedupeSet respects bounded capacity and records evictions.
        let mut dedupe = DedupeSet::with_capacity(1);
        prop_assert!(dedupe.observe(&env).unwrap());
        prop_assert!(!dedupe.observe(&env).unwrap());
        prop_assert_eq!(dedupe.len(), 1);
    }
}

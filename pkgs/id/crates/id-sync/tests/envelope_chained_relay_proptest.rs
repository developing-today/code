#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering canonical envelopes (`ID-ENV/1`),
//! capability delegation chains, reply-route binding, and chained-message relay
//! hop-chain & deduplication invariants.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1, open_frame,
};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_HOPS, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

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
        "[a-z][a-z0-9/._-]{0,24}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_scope_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9.:_-]{0,16}".prop_map(String::from)
}

fn outer_frame(sender: [u8; 32], stream_id: u64, seq: u64, ts_ms: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id,
        sequence: seq,
        timestamp_ms: ts_ms,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

proptest! {
    #[test]
    fn canonical_envelope_sign_frame_open_round_trips_with_optional_reply_route(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..512),
        use_route in any::<bool>(),
        route_addr in prop::collection::vec(any::<u8>(), 1..32),
        replay_nonce in 1u64..100_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();
        let route = use_route.then(|| ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: route_addr,
            min_security_tier: 1,
            correlation: Some(vec![1, 2, 3]),
        });
        let reply_route_hash = route.as_ref().map(|r| r.hash().unwrap());

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["world.act".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };
        let signed = fields.sign(&key).unwrap();
        let encoded = signed.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), signed.clone());
        prop_assert_eq!(decoded.content_hash().unwrap(), signed.content_hash().unwrap());

        let frame_bytes = signed
            .to_frame(outer_frame(issuer, 1, replay_nonce, 1_000), route.as_ref())
            .unwrap();
        let (opened, opened_route) = open_frame(&frame_bytes).unwrap();
        prop_assert_eq!(opened, signed);
        prop_assert_eq!(opened_route, route);
    }

    #[test]
    fn canonical_envelope_tampered_signature_fails_verify(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=255,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World([0x42; 32]),
            reply_route_hash: None,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["sync.read".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::SyncRange,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: 1,
            payload: PayloadV1::Inline(b"hello".to_vec()),
        };
        let mut signed = fields.sign(&key).unwrap();
        signed.signature.0[flip_idx] ^= flip_mask;
        prop_assert!(signed.verify().is_err());
    }

    #[test]
    fn capability_chain_delegation_attenuates_scope_and_rejects_wrong_signer(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        scope_a in arb_scope_name(),
        scope_b in arb_scope_name(),
    ) {
        prop_assume!(scope_a != scope_b);
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);
        prop_assume!(root_key.verifying_key() != mid_key.verifying_key());
        prop_assume!(mid_key.verifying_key() != leaf_key.verifying_key());

        let mut root_scope = vec![scope_a.clone(), scope_b];
        root_scope.sort();
        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope,
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        chain
            .delegate(&root_key, mid_key.verifying_key().to_bytes(), vec![scope_a.clone()], 0)
            .unwrap();
        prop_assert_eq!(chain.holder(), mid_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), &[scope_a.clone()]);
        prop_assert!(chain.verify().is_ok());

        // Non-holder cannot delegate.
        prop_assert!(
            chain
                .delegate(&leaf_key, root_key.verifying_key().to_bytes(), vec![scope_a], 0)
                .is_err()
        );
    }

    #[test]
    fn chained_message_hop_chain_loop_and_max_hops_refusal_invariants(
        origin_seed in any::<[u8; 32]>(),
        // Production append_hop enforces DEFAULT_MAX_HOPS = 4
        // (chained_message.rs:441-443), so at most 4 distinct relays can join.
        relay_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        seq in any::<u64>(),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "group-alpha",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: body },
            1_000,
        )
        .unwrap();
        let msg_id = env.message_id().unwrap();
        let mut relayed = RelayedMessage::new(env.clone());
        let mut seen_relays = std::collections::BTreeSet::new();

        for (idx, rseed) in relay_seeds.iter().enumerate() {
            let rkey = SigningKey::from_bytes(rseed);
            let relay_hex = hex_key(&rkey);
            if !seen_relays.insert(relay_hex.clone()) {
                prop_assert!(chain_contains_relay(&relayed.hops, &relay_hex));
                prop_assert_eq!(
                    relay_refusal(&relayed.hops, &relay_hex, MAX_HOPS),
                    Some(RelayRefusal::AlreadyInChain)
                );
                continue;
            }
            relayed.append_hop(&rkey, 1_000 + (idx as u64) + 1).unwrap();
            prop_assert!(chain_contains_relay(&relayed.hops, &relay_hex));
        }

        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, MAX_HOPS).is_ok());

        // Hop ceiling strictly refuses once len >= max_hops for a fresh relay.
        let fresh_relay = "0".repeat(64);
        if !chain_contains_relay(&relayed.hops, &fresh_relay) {
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &fresh_relay, relayed.hops.len()),
                Some(RelayRefusal::CapReached)
            );
        }
    }

    #[test]
    fn dedupe_set_suppresses_duplicates_and_bounds_capacity(
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..=8,
        seqs in prop::collection::vec(0u64..20, 1..40),
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        for seq in seqs {
            let env = ChainedEnvelope::signed(
                &key,
                "group-dedupe",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![1, 2] },
                5_000,
            )
            .unwrap();
            let id = env.message_id().unwrap();
            let was_present = dedupe.contains(&id);
            let inserted = dedupe.observe(&env).unwrap();
            prop_assert_eq!(inserted, !was_present);
            prop_assert!(dedupe.len() <= cap);
            prop_assert!(dedupe.contains(&id));
        }
    }
}

fn hex_key(key: &SigningKey) -> String {
    let bytes = key.verifying_key().to_bytes();
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

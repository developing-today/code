#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::relay_gate`.
//!
//! Covers validate-before-forward invariants, allowlist authorization,
//! duplicate suppression, hop-cap & loop refusals, and dedupe eviction bounds.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(&signing_key(seed).verifying_key().to_bytes())
}

fn signed_envelope(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn authorized_message_forwards_once_then_dedupes(
        origin_seed in 1u8..50,
        relay_seed in 51u8..100,
        sequence in 0u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        received_at in 1_000u64..100_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-audit", &key_id(origin_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let inbound = RelayedMessage::new(signed_envelope(
            origin_seed,
            "group-audit",
            sequence,
            payload,
        ));
        let orig_id = inbound.message_id().unwrap();

        let first = gate.decide(&inbound, received_at);
        prop_assert!(first.is_forward());
        prop_assert!(first.refusal().is_none());

        let GateDecision::Forward(forwarded) = first else {
            panic!("expected Forward");
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), orig_id);
        prop_assert_eq!(forwarded.envelope, inbound.envelope);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), gate.relay_id().as_str());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        let second = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!second.is_forward());
        prop_assert_eq!(second.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(second.refusal().unwrap().code(), "duplicate");
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn unauthorized_origin_refused_without_recording_dedupe(
        origin_seed in 1u8..50,
        other_seed in 51u8..100,
        relay_seed in 101u8..150,
        sequence in 0u64..1_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-audit", &key_id(other_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let inbound = RelayedMessage::new(signed_envelope(
            origin_seed,
            "group-audit",
            sequence,
            b"ping".to_vec(),
        ));
        let decision = gate.decide(&inbound, 2_000);

        match decision {
            GateDecision::Refuse(ref r @ GateRefusal::NotAuthorized { ref origin, ref group }) => {
                prop_assert_eq!(r.code(), "not_authorized");
                prop_assert_eq!(origin.as_str(), key_id(origin_seed).as_str());
                prop_assert_eq!(group.as_str(), "group-audit");
            }
            other => panic!("expected NotAuthorized, got {other:?}"),
        }
        prop_assert_eq!(gate.forwarded(), 0);
        prop_assert_eq!(gate.dedupe_len(), 0);

        gate.frontier_mut().allow("group-audit", &key_id(origin_seed));
        prop_assert!(gate.decide(&inbound, 2_001).is_forward());
    }

    #[test]
    fn tampered_envelope_is_refused_as_invalid_envelope(
        origin_seed in 1u8..50,
        relay_seed in 51u8..100,
        sequence in 0u64..1_000,
        flip in 1u8..=255,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-audit", &key_id(origin_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let mut env = signed_envelope(origin_seed, "group-audit", sequence, vec![0x42, 0x43]);
        if let ChainedContent::Inline { ref mut bytes } = env.content {
            bytes[0] ^= flip;
        }
        let inbound = RelayedMessage::new(env);
        let decision = gate.decide(&inbound, 3_000);
        match decision {
            GateDecision::Refuse(ref r @ GateRefusal::InvalidEnvelope(_)) => {
                prop_assert_eq!(r.code(), "invalid_envelope");
            }
            other => panic!("expected InvalidEnvelope, got {other:?}"),
        }
        prop_assert_eq!(gate.forwarded(), 0);
        prop_assert_eq!(gate.dedupe_len(), 0);
    }

    #[test]
    fn hop_cap_loop_and_dedupe_eviction_invariants(
        cap in 1usize..6,
        msg_count in 1usize..12,
    ) {
        let origin_seed = 3u8;
        let relay_seed = 77u8;

        let mut f0 = AllowlistFrontier::new();
        f0.allow("group-cap", &key_id(origin_seed));
        let mut zero_gate = RelayGate::with_max_hops(&signing_key(relay_seed), f0, 0);
        let msg0 = RelayedMessage::new(signed_envelope(origin_seed, "group-cap", 0, b"a".to_vec()));
        let d0 = zero_gate.decide(&msg0, 4_000);
        prop_assert_eq!(d0.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(d0.refusal().unwrap().code(), "cap_reached");

        let mut f1 = AllowlistFrontier::new();
        f1.allow("group-cap", &key_id(origin_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), f1).with_dedupe_limit(cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        let mut last_evicted = 0u64;
        for seq in 0..msg_count {
            let m = RelayedMessage::new(signed_envelope(
                origin_seed,
                "group-cap",
                seq as u64,
                vec![seq as u8],
            ));
            let dec = gate.decide(&m, 5_000 + seq as u64);
            prop_assert!(dec.is_forward());
            prop_assert!(gate.dedupe_len() <= gate.dedupe_capacity());
            prop_assert_eq!(
                gate.dedupe_remaining(),
                gate.dedupe_capacity().saturating_sub(gate.dedupe_len())
            );
            prop_assert_eq!(gate.dedupe_remaining_capacity(), gate.dedupe_remaining());
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= gate.dedupe_capacity());
            prop_assert!(gate.evicted_count() >= last_evicted);
            last_evicted = gate.evicted_count();
        }

        let mut f_loop = AllowlistFrontier::new();
        f_loop.allow("group-cap", &key_id(origin_seed));
        let mut fresh_gate = RelayGate::new(&signing_key(relay_seed), f_loop);
        let mut looped = RelayedMessage::new(signed_envelope(
            origin_seed,
            "group-cap",
            999,
            b"loop".to_vec(),
        ));
        looped.append_hop(&signing_key(relay_seed), 6_000).unwrap();
        let dl = fresh_gate.decide(&looped, 6_001);
        prop_assert_eq!(dl.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(dl.refusal().unwrap().code(), "already_in_chain");
    }

    #[test]
    fn allowlist_frontier_allow_and_revoke_roundtrip(
        members in prop::collection::hash_set("[a-z0-9]{4,10}", 1..8),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for m in &members {
            frontier.allow("g1", m);
            frontier.allow("g1", m);
        }
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count("g1"), members.len());

        for m in &members {
            prop_assert!(frontier.revoke("g1", m));
            prop_assert!(!frontier.revoke("g1", m));
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count("g1"), 0);
    }
}

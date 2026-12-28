#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::relay_gate`].
//!
//! Covers [`AllowlistFrontier`] set-model invariants, [`GateRefusal`] /
//! [`GateDecision`] totality and code mapping, validate-before-forward
//! invariants, refusal precedence (forged envelope, corrupt chain,
//! unauthorized origin, loop/cap, dedupe), and bounded dedupe eviction.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, HopRecord, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(&key(seed).verifying_key().to_bytes())
}

fn make_envelope(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )
    .expect("valid test envelope must sign")
}

proptest! {
    #[test]
    fn allowlist_frontier_allow_revoke_and_counts_match_set_model(
        ops in prop::collection::vec((any::<bool>(), 0u8..4, 0u8..4), 0..80),
    ) {
        let groups = ["group-a", "group-b", "group-c", "group-d"];
        let origins = ["origin-0", "origin-1", "origin-2", "origin-3"];

        let mut frontier = AllowlistFrontier::new();
        let mut model: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (is_allow, g_idx, o_idx) in ops {
            let group = groups[usize::from(g_idx)];
            let origin = origins[usize::from(o_idx)];
            if is_allow {
                frontier.allow(group, origin);
                model.entry(group).or_default().insert(origin);
            } else {
                let got = frontier.revoke(group, origin);
                let expected = if let Some(set) = model.get_mut(group) {
                    let removed = set.remove(origin);
                    if set.is_empty() {
                        model.remove(group);
                    }
                    removed
                } else {
                    false
                };
                prop_assert_eq!(got, expected);
            }

            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(frontier.group_count(), model.len());
            for g in groups {
                let expected_count = model.get(g).map_or(0, BTreeSet::len);
                prop_assert_eq!(frontier.member_count(g), expected_count);
                for o in origins {
                    let expected_auth = model.get(g).is_some_and(|s| s.contains(o));
                    prop_assert_eq!(frontier.is_authorized(o, g), expected_auth);
                }
            }
        }
    }

    #[test]
    fn gate_refusal_codes_display_and_from_relay_refusal_are_total(
        reason in "[a-z0-9 _-]{1,24}",
        origin in "[0-9a-f]{4,16}",
        group in "[a-z0-9_-]{1,16}",
    ) {
        let cases = [
            (GateRefusal::InvalidEnvelope(reason.clone()), "invalid_envelope"),
            (GateRefusal::InvalidChain(reason), "invalid_chain"),
            (
                GateRefusal::NotAuthorized {
                    origin: origin.clone(),
                    group: group.clone(),
                },
                "not_authorized",
            ),
            (GateRefusal::Duplicate, "duplicate"),
            (GateRefusal::AlreadyInChain, "already_in_chain"),
            (GateRefusal::CapReached, "cap_reached"),
        ];

        for (refusal, expected_code) in cases {
            prop_assert_eq!(refusal.code(), expected_code);
            let rendered = refusal.to_string();
            prop_assert!(!rendered.is_empty());

            let decision = GateDecision::Refuse(refusal.clone());
            prop_assert!(!decision.is_forward());
            prop_assert_eq!(decision.refusal(), Some(&refusal));
        }

        prop_assert_eq!(
            GateRefusal::from(RelayRefusal::AlreadyInChain),
            GateRefusal::AlreadyInChain
        );
        prop_assert_eq!(
            GateRefusal::from(RelayRefusal::CapReached),
            GateRefusal::CapReached
        );
    }

    #[test]
    fn valid_authorized_messages_forward_with_unchanged_envelope_and_dedupe(
        origin_seed in 1u8..=16,
        relay_seed in 17u8..=32,
        seq in 0u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        received_at in 1u64..100_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(origin_seed));
        let mut gate = RelayGate::with_dedupe_capacity(&key(relay_seed), frontier, 4);

        let env = make_envelope(origin_seed, "group-1", seq, payload);
        let inbound = RelayedMessage::new(env.clone());
        let expected_id = inbound.message_id().unwrap();

        let decision = gate.decide(&inbound, received_at);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);

        if let GateDecision::Forward(out) = decision {
            let relay_id = gate.relay_id();
            prop_assert_eq!(out.envelope.clone(), env);
            prop_assert_eq!(out.message_id().unwrap(), expected_id);
            prop_assert_eq!(out.hops.len(), 1);
            prop_assert_eq!(out.hops[0].relay.as_str(), relay_id.as_str());
            prop_assert_eq!(out.hops[0].previous_hop.clone(), None);
            prop_assert!(out.verify_envelope().is_ok());
        }

        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);
        prop_assert_eq!(gate.dedupe_remaining(), 3);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), 3);
        prop_assert!(!gate.is_dedupe_full());

        let replay = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert_eq!(replay, GateDecision::Refuse(GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.evicted_count(), 0);
    }

    #[test]
    fn unauthorized_and_forged_messages_refuse_without_polluting_dedupe(
        origin_seed in 1u8..=16,
        relay_seed in 17u8..=32,
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-allowed", &key_id(origin_seed));
        let mut gate = RelayGate::with_dedupe_capacity(&key(relay_seed), frontier, 4);

        // Forged payload must be refused as InvalidEnvelope before auth/dedupe.
        let mut forged = make_envelope(origin_seed, "group-allowed", 0, payload.clone());
        let mut tampered = payload.clone();
        tampered[0] ^= 0xFF;
        forged.content = ChainedContent::Inline { bytes: tampered };
        let forged_decision = gate.decide(&RelayedMessage::new(forged), 2_000);
        prop_assert!(matches!(
            forged_decision,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 0);

        // Valid envelope for wrong group must be refused as NotAuthorized.
        let wrong_group = make_envelope(origin_seed, "group-denied", 1, payload.clone());
        let unauth = gate.decide(&RelayedMessage::new(wrong_group), 2_001);
        prop_assert_eq!(
            unauth,
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: key_id(origin_seed),
                group: "group-denied".to_owned(),
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);

        // Live revocation blocks new traffic while preserving dedupe state.
        let ok_msg = RelayedMessage::new(make_envelope(origin_seed, "group-allowed", 2, payload.clone()));
        prop_assert!(gate.decide(&ok_msg, 2_002).is_forward());
        prop_assert!(gate.frontier_mut().revoke("group-allowed", &key_id(origin_seed)));
        let after_revoke = RelayedMessage::new(make_envelope(origin_seed, "group-allowed", 3, payload));
        prop_assert!(matches!(
            gate.decide(&after_revoke, 2_003),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized refusal after revocation");
        prop_assert_eq!(gate.dedupe_len(), 1);
    }

    #[test]
    fn hop_cap_and_self_loop_enforce_fail_closed_precedence(
        max_hops in 1usize..=4,
        seq in 0u64..100,
    ) {
        let origin_seed = 1u8;
        let gate_seed = 50u8;
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(origin_seed));
        let mut gate = RelayGate::with_max_hops(&key(gate_seed), frontier, max_hops);
        prop_assert_eq!(gate.max_hops(), max_hops);

        // Build a valid chain of length max_hops from distinct relays.
        let cap_env = make_envelope(origin_seed, "group-1", seq, b"cap".to_vec());
        let cap_id = RelayedMessage::new(cap_env.clone()).message_id().unwrap();
        let mut hops = Vec::with_capacity(max_hops);
        let mut prev: Option<String> = None;
        for idx in 0..max_hops {
            let hop_seed = 10u8.saturating_add(u8::try_from(idx).unwrap_or(0));
            let record = HopRecord::signed(&key(hop_seed), &cap_id, prev.as_deref(), 2_000)
                .expect("valid hop must sign");
            prev = Some(key_id(hop_seed));
            hops.push(record);
        }
        let at_cap = RelayedMessage {
            envelope: cap_env,
            hops,
        };
        prop_assert_eq!(
            gate.decide(&at_cap, 3_000),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
        prop_assert_eq!(gate.forwarded(), 0);

        // A valid 1-hop chain already containing this relay refuses as AlreadyInChain.
        let loop_env = make_envelope(origin_seed, "group-1", seq.saturating_add(1), b"loop".to_vec());
        let loop_id = RelayedMessage::new(loop_env.clone()).message_id().unwrap();
        let self_hop = HopRecord::signed(&key(gate_seed), &loop_id, None, 2_000)
            .expect("self hop must sign");
        let looped = RelayedMessage {
            envelope: loop_env,
            hops: vec![self_hop],
        };
        prop_assert_eq!(
            gate.decide(&looped, 3_001),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn bounded_dedupe_capacity_evicts_fifo_and_tracks_diagnostics(
        cap in 1usize..=5,
        count in 1usize..=10,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(1));
        let mut gate = RelayGate::new(&key(7), frontier).with_dedupe_limit(cap);
        prop_assert_eq!(gate.max_hops(), DEFAULT_MAX_HOPS);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        for seq in 0..count {
            let msg = RelayedMessage::new(make_envelope(
                1,
                "group-1",
                u64::try_from(seq).unwrap_or(0),
                b"evict".to_vec(),
            ));
            prop_assert!(gate.decide(&msg, 2_000).is_forward());
            let expected_len = (seq.saturating_add(1)).min(cap);
            prop_assert_eq!(gate.dedupe_len(), expected_len);
            prop_assert_eq!(gate.forwarded(), expected_len);
            prop_assert_eq!(gate.dedupe_remaining(), cap.saturating_sub(expected_len));
            prop_assert_eq!(
                gate.dedupe_remaining_capacity(),
                cap.saturating_sub(expected_len)
            );
            prop_assert_eq!(gate.is_dedupe_full(), expected_len >= cap);
        }

        let expected_evicted = u64::try_from(count.saturating_sub(cap)).unwrap_or(0);
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }
}

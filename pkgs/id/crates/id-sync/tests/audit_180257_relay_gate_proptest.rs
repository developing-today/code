//! Property-based tests for `id_sync::relay_gate` invariants.
//!
//! Covers `AllowlistFrontier` add/revoke accounting, `RelayGate::decide`
//! validate-before-forward ordering, envelope immutability across hops,
//! duplicate suppression, loop prevention, hop-cap refusal, and bounded
//! dedupe eviction accounting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, HopRecord, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn key_id(seed: u8) -> String {
    hex_lower(&signing_key(seed).verifying_key().to_bytes())
}

fn signed_msg(origin_seed: u8, group: &str, seq: u64, payload: Vec<u8>, ts: u64) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        seq,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        ts,
    )
    .expect("valid chained envelope must sign");
    RelayedMessage::new(env)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn allowlist_frontier_allow_revoke_and_counts_remain_consistent(
        entries in prop::collection::vec(("[a-z]{1,6}", "[a-z0-9]{1,8}"), 1..16),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (group, origin) in &entries {
            frontier.allow(group, origin);
            prop_assert!(frontier.is_authorized(origin, group));
            prop_assert!(frontier.member_count(group) >= 1);
            prop_assert!(!frontier.is_empty());
        }

        for (group, origin) in &entries {
            let _ = frontier.revoke(group, origin);
            prop_assert!(!frontier.is_authorized(origin, group));
        }

        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        for (group, _) in &entries {
            prop_assert_eq!(frontier.member_count(group), 0);
        }
    }

    #[test]
    fn authorized_forward_preserves_envelope_and_suppresses_duplicates_and_loops(
        relay_seed in any::<u8>(),
        origin_seed in any::<u8>(),
        group in "[a-z][a-z0-9_-]{0,12}",
        seq in 0_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..48),
        ts in 1_u64..100_000_u64,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &key_id(origin_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let inbound = signed_msg(origin_seed, &group, seq, payload, ts);
        let original_id = inbound.message_id().unwrap();

        let first = gate.decide(&inbound, ts.saturating_add(1));
        prop_assert!(first.is_forward());
        prop_assert_eq!(first.refusal(), None);
        let GateDecision::Forward(forwarded) = first else {
            unreachable!();
        };

        prop_assert_eq!(&forwarded.envelope, &inbound.envelope);
        prop_assert_eq!(forwarded.message_id().unwrap(), original_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(&forwarded.hops[0].previous_hop, &None);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Redelivery of the original inbound message is deduped.
        let dup = gate.decide(&inbound, ts.saturating_add(2));
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
        prop_assert_eq!(gate.forwarded(), 1);

        // Echo carrying our own hop reports AlreadyInChain before dedupe.
        let echo = gate.decide(&forwarded, ts.saturating_add(3));
        prop_assert_eq!(echo, GateDecision::Refuse(GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn unauthorized_forged_and_cap_reached_messages_never_pollute_dedupe(
        relay_seed in any::<u8>(),
        origin_seed in any::<u8>(),
        hop_seed in any::<u8>(),
        group in "[a-z][a-z0-9_-]{0,12}",
        seq in 0_u64..10_000_u64,
        ts in 1_u64..100_000_u64,
    ) {
        prop_assume!(relay_seed != hop_seed);

        // 1. Non-member refusal leaves dedupe untouched.
        let mut empty_gate = RelayGate::new(&signing_key(relay_seed), AllowlistFrontier::new());
        let inbound = signed_msg(origin_seed, &group, seq, b"payload".to_vec(), ts);
        let non_member = empty_gate.decide(&inbound, ts.saturating_add(1));
        prop_assert!(matches!(
            non_member,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized for non-member");
        prop_assert_eq!(empty_gate.forwarded(), 0);

        // 2. Forged content refusal leaves dedupe untouched even for an authorized origin.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &key_id(origin_seed));
        let mut auth_gate = RelayGate::with_max_hops(&signing_key(relay_seed), frontier, 1);
        let mut forged = inbound.clone();
        forged.envelope.content = ChainedContent::Inline {
            bytes: b"tampered".to_vec(),
        };
        let forged_dec = auth_gate.decide(&forged, ts.saturating_add(2));
        prop_assert!(matches!(
            forged_dec,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(auth_gate.forwarded(), 0);

        // 3. Hop chain at cap refuses with CapReached and leaves dedupe untouched.
        let msg_id = inbound.message_id().unwrap();
        let prior_hop = HopRecord::signed(&signing_key(hop_seed), &msg_id, None, ts).unwrap();
        let at_cap = RelayedMessage {
            envelope: inbound.envelope,
            hops: vec![prior_hop],
        };
        let cap_dec = auth_gate.decide(&at_cap, ts.saturating_add(3));
        prop_assert_eq!(cap_dec, GateDecision::Refuse(GateRefusal::CapReached));
        prop_assert_eq!(GateRefusal::from(RelayRefusal::CapReached), GateRefusal::CapReached);
        prop_assert_eq!(
            GateRefusal::from(RelayRefusal::AlreadyInChain),
            GateRefusal::AlreadyInChain
        );
        prop_assert_eq!(auth_gate.forwarded(), 0);
        prop_assert_eq!(auth_gate.max_hops(), 1);
    }

    #[test]
    fn bounded_dedupe_capacity_and_eviction_accounting_hold(
        relay_seed in any::<u8>(),
        origin_seed in any::<u8>(),
        cap in 1_usize..6_usize,
        count in 1_usize..12_usize,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &key_id(origin_seed));
        let mut gate = RelayGate::with_dedupe_capacity(&signing_key(relay_seed), frontier, cap);

        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_remaining(), cap);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), cap);

        for i in 0..count {
            let msg = signed_msg(origin_seed, "grp", i as u64, vec![i as u8], 1_000 + i as u64);
            let dec = gate.decide(&msg, 2_000 + i as u64);
            prop_assert!(dec.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(
                gate.dedupe_remaining(),
                cap.saturating_sub(gate.dedupe_len())
            );
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= cap);
        }

        let expected_evictions = count.saturating_sub(cap) as u64;
        prop_assert_eq!(gate.evicted_count(), expected_evictions);
    }
}

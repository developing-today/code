#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::relay_gate` (#2036, #3796, #4406).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_core::hex::hex_encode;
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn origin_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn make_relayed(origin: &SigningKey, group: &str, seq: u64, payload: Vec<u8>) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin,
        group,
        seq,
        vec![],
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000 + seq,
    )
    .unwrap();
    RelayedMessage::new(env)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_allowlist_frontier_allow_revoke_prunes_empty_groups(
        group_a in "[a-z0-9_-]{1,12}",
        group_b in "[a-z0-9_-]{1,12}",
        origin_a in "[a-f0-9]{8,16}",
        origin_b in "[a-f0-9]{8,16}",
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert!(!frontier.revoke(&group_a, &origin_a));

        frontier.allow(&group_a, &origin_a);
        prop_assert!(frontier.is_authorized(&origin_a, &group_a));
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.member_count(&group_a), 1);

        frontier.allow(&group_b, &origin_b);
        prop_assert!(frontier.is_authorized(&origin_b, &group_b));

        // Revoking origin_a from group_a removes it and prunes group_a if empty.
        prop_assert!(frontier.revoke(&group_a, &origin_a));
        prop_assert!(!frontier.is_authorized(&origin_a, &group_a));
        if group_a != group_b || origin_a != origin_b {
            let removed_b = frontier.revoke(&group_b, &origin_b);
            prop_assert!(removed_b);
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
    }

    #[test]
    fn prop_gate_forwards_authorized_and_dedupes_redelivery(
        origin_seed in 1u8..30u8,
        relay_seed in 31u8..60u8,
        group in "[a-z0-9_-]{1,16}",
        seq in 0u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let origin = signing_key(origin_seed);
        let relay = signing_key(relay_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_hex(&origin));

        let mut gate = RelayGate::new(&relay, frontier);
        let msg = make_relayed(&origin, &group, seq, payload);
        let orig_id = msg.message_id().unwrap();

        let decision = gate.decide(&msg, 2_000);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);
        let GateDecision::Forward(forwarded) = decision else {
            unreachable!();
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), orig_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(gate.forwarded(), 1);

        // Redelivering the original message without our hop reports Duplicate.
        let dup = gate.decide(&msg, 2_001);
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");

        // Echoing the forwarded message carrying our own hop reports AlreadyInChain.
        let echo = gate.decide(&forwarded, 2_002);
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
    }

    #[test]
    fn prop_gate_precedence_envelope_chain_auth_before_dedupe(
        origin_seed in 1u8..30u8,
        relay_seed in 31u8..60u8,
        group in "[a-z0-9_-]{1,16}",
    ) {
        let origin = signing_key(origin_seed);
        let relay = signing_key(relay_seed);
        let mut gate = RelayGate::new(&relay, AllowlistFrontier::new());

        let valid = make_relayed(&origin, &group, 1, b"hello".to_vec());

        // 1. Bad envelope signature -> InvalidEnvelope (even when unauthorized).
        let mut bad_env = valid.clone();
        bad_env.envelope.signature = "00".repeat(64);
        let d_env = gate.decide(&bad_env, 2_000);
        prop_assert!(matches!(d_env, GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))));
        prop_assert_eq!(d_env.refusal().unwrap().code(), "invalid_envelope");
        prop_assert_eq!(gate.forwarded(), 0);

        // 2. Valid envelope with corrupt hop -> InvalidChain (before authorization).
        let mut bad_chain = valid.clone();
        bad_chain.append_hop(&signing_key(90), 1_500).unwrap();
        bad_chain.hops[0].signature = "ff".repeat(64);
        let d_chain = gate.decide(&bad_chain, 2_001);
        prop_assert!(matches!(d_chain, GateDecision::Refuse(GateRefusal::InvalidChain(_))));
        prop_assert_eq!(d_chain.refusal().unwrap().code(), "invalid_chain");
        prop_assert_eq!(gate.forwarded(), 0);

        // 3. Unauthorized origin -> NotAuthorized without polluting dedupe.
        let d_auth = gate.decide(&valid, 2_002);
        prop_assert!(matches!(d_auth, GateDecision::Refuse(GateRefusal::NotAuthorized { .. })), "expected GateDecision::Refuse");
        prop_assert_eq!(d_auth.refusal().unwrap().code(), "not_authorized");
        prop_assert_eq!(gate.forwarded(), 0);

        // 4. Authorizing via frontier_mut allows the previously refused message to forward.
        gate.frontier_mut().allow(&group, &origin_hex(&origin));
        prop_assert!(gate.frontier().is_authorized(&origin_hex(&origin), &group));
        prop_assert!(gate.decide(&valid, 2_003).is_forward());
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn prop_gate_enforces_custom_max_hops_cap(
        max_hops in 1usize..=4usize,
    ) {
        let origin = signing_key(1);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &origin_hex(&origin));

        let mut msg = make_relayed(&origin, "grp", 1, b"hop".to_vec());
        for hop in 0..max_hops {
            let rk = signing_key(40 + u8::try_from(hop).unwrap());
            let mut gate = RelayGate::with_max_hops(&rk, frontier.clone(), max_hops);
            prop_assert_eq!(gate.max_hops(), max_hops);
            let GateDecision::Forward(next) = gate.decide(&msg, 2_000 + u64::try_from(hop).unwrap()) else {
                prop_assert!(false, "expected Forward before cap");
                unreachable!();
            };
            msg = next;
        }

        // Next relay at cap must refuse with CapReached.
        let mut capped_gate = RelayGate::with_max_hops(&signing_key(99), frontier, max_hops);
        let d = capped_gate.decide(&msg, 3_000);
        prop_assert_eq!(d.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(GateRefusal::CapReached.code(), "cap_reached");
        prop_assert_eq!(capped_gate.forwarded(), 0);
    }

    #[test]
    fn prop_gate_dedupe_capacity_eviction_and_metrics(
        cap in 1usize..=6usize,
        total in 1usize..=12usize,
    ) {
        let origin = signing_key(1);
        let relay = signing_key(2);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &origin_hex(&origin));

        let mut gate = RelayGate::with_dedupe_capacity(&relay, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        for i in 0..total {
            let msg = make_relayed(&origin, "grp", u64::try_from(i).unwrap(), vec![u8::try_from(i).unwrap()]);
            prop_assert!(gate.decide(&msg, 2_000 + u64::try_from(i).unwrap()).is_forward());
            let len = gate.dedupe_len();
            prop_assert_eq!(len, gate.forwarded());
            prop_assert!(len <= cap);
            prop_assert_eq!(gate.dedupe_remaining(), cap.saturating_sub(len));
            prop_assert_eq!(gate.dedupe_remaining_capacity(), cap.saturating_sub(len));
            prop_assert_eq!(gate.is_dedupe_full(), len >= cap);
        }
        prop_assert_eq!(gate.evicted_count(), u64::try_from(total.saturating_sub(cap)).unwrap());
    }
}

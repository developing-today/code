#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based and boundary tests for [`id_sync::relay_gate`]
//! (validate-before-forward gate, allowlist frontier, dedupe eviction,
//! hop-chain loop/cap enforcement, and refusal codes).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn hex_key_id(key: &SigningKey) -> String {
    let mut out = String::with_capacity(64);
    for byte in key.verifying_key().to_bytes() {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn signed_msg(origin_key: &SigningKey, group: &str, seq: u64, payload: Vec<u8>) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        seq,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000 + seq,
    )
    .unwrap();
    RelayedMessage::new(env)
}

proptest! {
    #[test]
    fn prop_allowlist_frontier_allow_revoke_and_pruning_invariants(
        ops in prop::collection::vec(
            (any::<bool>(), "[a-z]{1,6}", "[a-z]{1,6}"),
            0..40,
        ),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: std::collections::BTreeMap<String, BTreeSet<String>> =
            std::collections::BTreeMap::new();

        for (is_allow, group, origin) in ops {
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group.clone()).or_default().insert(origin.clone());
            } else {
                let got = frontier.revoke(&group, &origin);
                // Split the borrow: mutate the set, drop the borrow,
                // then remove the group if it emptied.
                let (expected, emptied) = match model.get_mut(&group) {
                    Some(set) => {
                        let removed = set.remove(&origin);
                        (removed, set.is_empty())
                    }
                    None => (false, false),
                };
                if emptied {
                    model.remove(&group);
                }
                prop_assert_eq!(got, expected);
            }
            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(
                frontier.member_count(&group),
                model.get(&group).map_or(0, BTreeSet::len)
            );
            prop_assert_eq!(
                frontier.is_authorized(&origin, &group),
                model.get(&group).is_some_and(|s| s.contains(&origin))
            );
        }
    }

    #[test]
    fn prop_authorized_message_forwards_once_and_dedupes_or_detects_loop(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        seq in 0u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &hex_key_id(&origin_key));
        let mut gate = RelayGate::new(&relay_key, frontier);

        let inbound = signed_msg(&origin_key, "group-a", seq, payload);
        let orig_id = inbound.message_id().unwrap();

        let first = gate.decide(&inbound, 2_000);
        prop_assert!(first.is_forward());
        prop_assert_eq!(first.refusal(), None);
        let GateDecision::Forward(forwarded) = first else {
            unreachable!();
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), orig_id);
        prop_assert_eq!(&forwarded.envelope, &inbound.envelope);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Redelivering the exact inbound message must be refused as Duplicate.
        let dup = gate.decide(&inbound, 2_001);
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);

        // Echoing back the forwarded message carrying our own hop reports AlreadyInChain.
        let echo = gate.decide(&forwarded, 2_002);
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
    }

    #[test]
    fn prop_unauthorized_and_forged_messages_never_occupy_dedupe_state(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        seq in 0u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());

        let inbound = signed_msg(&origin_key, "group-secret", seq, payload.clone());
        let refused = gate.decide(&inbound, 3_000);
        prop_assert!(matches!(
            refused,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected GateDecision::Refuse");
        prop_assert_eq!(gate.forwarded(), 0);

        // Authorizing later via frontier_mut allows the previously refused message to forward.
        gate.frontier_mut()
            .allow("group-secret", &hex_key_id(&origin_key));
        let allowed = gate.decide(&inbound, 3_001);
        prop_assert!(allowed.is_forward());
        prop_assert_eq!(gate.forwarded(), 1);

        // Tampering with envelope content fails signature verification before dedupe/forward.
        let mut forged = signed_msg(&origin_key, "group-secret", seq + 1, payload);
        forged.envelope.content = ChainedContent::Inline {
            bytes: b"tampered".to_vec(),
        };
        let forged_decision = gate.decide(&forged, 3_002);
        prop_assert!(matches!(
            forged_decision,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn prop_dedupe_capacity_and_eviction_accounting_hold(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..=8,
        total_msgs in 1usize..=16,
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("g", &hex_key_id(&origin_key));
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);

        prop_assert_eq!(gate.dedupe_capacity(), cap);
        for seq in 0..total_msgs {
            let msg = signed_msg(&origin_key, "g", seq as u64, vec![seq as u8]);
            let decision = gate.decide(&msg, 4_000 + seq as u64);
            prop_assert!(decision.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(
                gate.dedupe_remaining_capacity(),
                cap.saturating_sub(gate.dedupe_len())
            );
            prop_assert_eq!(gate.dedupe_remaining(), gate.dedupe_remaining_capacity());
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= cap);
        }
        let expected_evicted = total_msgs.saturating_sub(cap) as u64;
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }
}

#[test]
fn max_hops_cap_refuses_forwarding_at_limit() {
    let origin_key = SigningKey::from_bytes(&[1u8; 32]);
    let relay_a = SigningKey::from_bytes(&[2u8; 32]);
    let relay_b = SigningKey::from_bytes(&[3u8; 32]);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("g", &hex_key_id(&origin_key));

    let mut gate_a = RelayGate::with_max_hops(&relay_a, frontier.clone(), 1);
    let mut gate_b = RelayGate::with_max_hops(&relay_b, frontier, 1);
    assert_eq!(gate_a.max_hops(), 1);

    let msg = signed_msg(&origin_key, "g", 0, b"hop-test".to_vec());
    let GateDecision::Forward(after_a) = gate_a.decide(&msg, 5_000) else {
        panic!("first hop must forward");
    };
    let decision_b = gate_b.decide(&after_a, 5_001);
    assert_eq!(decision_b.refusal(), Some(&GateRefusal::CapReached));
    assert_eq!(gate_b.forwarded(), 0);
}

#[test]
fn gate_refusal_codes_are_distinct_and_non_empty() {
    let variants = [
        GateRefusal::InvalidEnvelope("bad".to_owned()),
        GateRefusal::InvalidChain("broken".to_owned()),
        GateRefusal::NotAuthorized {
            origin: "o".to_owned(),
            group: "g".to_owned(),
        },
        GateRefusal::Duplicate,
        GateRefusal::AlreadyInChain,
        GateRefusal::CapReached,
    ];
    let mut codes = BTreeSet::new();
    for v in &variants {
        assert!(!v.to_string().is_empty());
        assert!(codes.insert(v.code()), "duplicate code: {}", v.code());
    }
    assert_eq!(codes.len(), variants.len());
}

//! Property-based tests for `id_sync::relay_gate` (#4406, #25105).
//!
//! Covers `AllowlistFrontier` allow/revoke/pruning model equivalence,
//! `RelayGate::decide` validate-before-forward invariants, `Duplicate`,
//! `AlreadyInChain`, `NotAuthorized`, and `CapReached` refusal precedence,
//! `Debug` secret redaction, and bounded dedupe eviction accounting.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;
use std::collections::{HashMap, HashSet};

fn arb_short_id() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'f', 1..=8)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn hex_key(key: &SigningKey) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in key.verifying_key().to_bytes() {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

proptest! {
    #[test]
    fn allowlist_frontier_matches_reference_set_model(
        ops in prop::collection::vec((any::<bool>(), arb_short_id(), arb_short_id()), 1..=32),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: HashMap<String, HashSet<String>> = HashMap::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (is_allow, group, origin) in ops {
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group.clone()).or_default().insert(origin.clone());
            } else {
                let (expected_removed, empty_after) = if let Some(set) = model.get_mut(&group) {
                    let removed = set.remove(&origin);
                    (removed, set.is_empty())
                } else {
                    (false, false)
                };
                if empty_after {
                    model.remove(&group);
                }
                prop_assert_eq!(frontier.revoke(&group, &origin), expected_removed);
            }

            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(
                frontier.member_count(&group),
                model.get(&group).map_or(0, HashSet::len)
            );
            prop_assert_eq!(
                frontier.is_authorized(&origin, &group),
                model.get(&group).is_some_and(|set| set.contains(&origin))
            );
        }
    }

    #[test]
    fn relay_gate_forwards_authorized_and_refuses_duplicate_and_echo(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in arb_short_id(),
        seq in 0_u64..=10_000,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        ts in 1_u64..=1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_key(&origin_key);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            ts,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed should succeed"));
        };
        let inbound = RelayedMessage::new(env);
        let Ok(expected_id) = inbound.message_id() else {
            return Err(TestCaseError::fail("message_id should compute"));
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut gate = RelayGate::new(&relay_key, frontier);

        // Debug representation must redact the relay secret.
        let dbg_str = format!("{gate:?}");
        prop_assert!(dbg_str.contains("<redacted>"));

        let decision = gate.decide(&inbound, ts.saturating_add(10));
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);
        let GateDecision::Forward(forwarded) = decision else {
            return Err(TestCaseError::fail("authorized message must forward"));
        };
        prop_assert_eq!(forwarded.message_id().ok(), Some(expected_id));
        prop_assert_eq!(&forwarded.envelope, &inbound.envelope);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Redelivering original inbound message -> Duplicate.
        let dup = gate.decide(&inbound, ts.saturating_add(20));
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");

        // Echoing the forwarded message carrying our own hop -> AlreadyInChain.
        let echo = gate.decide(&forwarded, ts.saturating_add(30));
        prop_assert!(!echo.is_forward());
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
    }

    #[test]
    fn relay_gate_refuses_unauthorized_and_enforces_zero_hop_cap(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in arb_short_id(),
        seq in 0_u64..=1_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_key(&origin_key);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hi".to_vec() },
            1_000,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed should succeed"));
        };
        let inbound = RelayedMessage::new(env);

        // Empty frontier -> NotAuthorized.
        let mut unauth_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let refused = unauth_gate.decide(&inbound, 1_010);
        prop_assert_eq!(
            refused.refusal(),
            Some(&GateRefusal::NotAuthorized {
                origin: origin_id.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(unauth_gate.forwarded(), 0);

        // Authorized origin but max_hops == 0 -> CapReached.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut zero_cap_gate = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(zero_cap_gate.max_hops(), 0);
        let cap_refused = zero_cap_gate.decide(&inbound, 1_010);
        prop_assert_eq!(cap_refused.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(GateRefusal::CapReached.code(), "cap_reached");
        prop_assert_eq!(zero_cap_gate.forwarded(), 0);
    }

    #[test]
    fn relay_gate_bounded_dedupe_tracks_remaining_and_evictions(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        cap in 1_usize..=5,
        extra in 1_usize..=6,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_key(&origin_key);

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("g", &origin_id);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        let total = cap + extra;
        for seq in 0..total {
            let seq_u64 = u64::try_from(seq).unwrap_or(u64::MAX);
            let Ok(env) = ChainedEnvelope::signed(
                &origin_key,
                "g",
                seq_u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![1] },
                1_000_u64.saturating_add(seq_u64),
            ) else {
                return Err(TestCaseError::fail("ChainedEnvelope::signed should succeed"));
            };
            let msg = RelayedMessage::new(env);
            let dec = gate.decide(&msg, 2_000_u64.saturating_add(seq_u64));
            prop_assert!(dec.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(gate.dedupe_remaining(), gate.dedupe_remaining_capacity());
            prop_assert_eq!(gate.dedupe_len() + gate.dedupe_remaining(), cap);
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= cap);
        }

        let expected_evicted = u64::try_from(extra).unwrap_or(u64::MAX);
        prop_assert_eq!(gate.dedupe_len(), cap);
        prop_assert!(gate.is_dedupe_full());
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }
}

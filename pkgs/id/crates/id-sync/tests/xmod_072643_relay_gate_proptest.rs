//! Property-based tests for `id_sync::relay_gate`.
//!
//! Covers `AllowlistFrontier` state-machine oracle (allow/revoke, empty-group
//! pruning, idempotency), `RelayGate` bounded dedupe capacity/eviction/remaining
//! slot accounting, live `frontier_mut()` revocation without dedupe reset,
//! `AlreadyInChain` precedence over `Duplicate`, `CapReached` at `max_hops == 0`,
//! `Debug` secret redaction, and `GateRefusal::code()` / `Display` stability.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn make_inbound(origin_key: &SigningKey, group: &str, seq: u64, payload: &[u8]) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        seq,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: payload.to_vec(),
        },
        1_000,
    )
    .unwrap();
    RelayedMessage::new(env)
}

#[test]
fn gate_refusal_codes_are_distinct_and_display_messages_non_empty() {
    let refusals = [
        GateRefusal::InvalidEnvelope("env".to_owned()),
        GateRefusal::InvalidChain("chain".to_owned()),
        GateRefusal::NotAuthorized {
            origin: "origin-a".to_owned(),
            group: "group-a".to_owned(),
        },
        GateRefusal::Duplicate,
        GateRefusal::AlreadyInChain,
        GateRefusal::CapReached,
    ];
    let mut codes = BTreeSet::new();
    for refusal in &refusals {
        let code = refusal.code();
        assert!(!code.is_empty());
        assert!(codes.insert(code), "duplicate refusal code: {code}");
        assert!(!refusal.to_string().is_empty());
    }
    assert_eq!(codes.len(), refusals.len());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn allowlist_frontier_matches_reference_map_and_prunes_empty_groups(
        ops in prop::collection::vec((any::<bool>(), "[a-z]{1,6}", "[a-z0-9]{1,8}"), 0..=48),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for (is_allow, group, origin) in ops {
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group.clone()).or_default().insert(origin.clone());
            } else {
                let actual_removed = frontier.revoke(&group, &origin);
                let expected_removed = if let Some(members) = model.get_mut(&group) {
                    let removed = members.remove(&origin);
                    if members.is_empty() {
                        model.remove(&group);
                    }
                    removed
                } else {
                    false
                };
                prop_assert_eq!(actual_removed, expected_removed);
                // Second revoke is always idempotent false.
                prop_assert!(!frontier.revoke(&group, &origin));
            }

            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(
                frontier.member_count(&group),
                model.get(&group).map_or(0, BTreeSet::len)
            );
            prop_assert_eq!(
                frontier.is_authorized(&origin, &group),
                model.get(&group).is_some_and(|m| m.contains(&origin))
            );
        }
    }

    #[test]
    fn relay_gate_bounded_dedupe_eviction_precedence_and_live_revocation(
        relay_seed in 1u8..=250u8,
        origin_seed in 1u8..=250u8,
        group in "[a-z][a-z0-9_-]{1,12}",
        cap in 1usize..=8usize,
        msg_count in 1usize..=16usize,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(relay_seed != origin_seed);
        let relay_key = SigningKey::from_bytes(&[relay_seed; 32]);
        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);

        let first = make_inbound(&origin_key, &group, 0, &payload);
        let origin_id = first.envelope.origin.clone();

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);

        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_len(), 0);
        prop_assert_eq!(gate.forwarded(), 0);
        prop_assert_eq!(gate.evicted_count(), 0);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), cap);
        prop_assert_eq!(gate.dedupe_remaining(), cap);
        prop_assert!(!gate.is_dedupe_full());
        let gate_debug = format!("{gate:?}");
        prop_assert!(gate_debug.contains("<redacted>"));

        let mut last_inbound = first;
        let mut last_forwarded = None;

        for i in 0..msg_count {
            let seq = u64::try_from(i).unwrap();
            let inbound = make_inbound(&origin_key, &group, seq, &payload);
            let decision = gate.decide(&inbound, 2_000 + seq);
            prop_assert!(decision.is_forward());
            prop_assert_eq!(decision.refusal(), None);

            let GateDecision::Forward(out) = decision else {
                return Err(TestCaseError::fail("expected Forward"));
            };
            prop_assert_eq!(&out.envelope, &inbound.envelope);
            prop_assert_eq!(out.hops.len(), 1);
            prop_assert_eq!(&out.hops[0].relay, &gate.relay_id());
            prop_assert_eq!(&out.hops[0].previous_hop, &None);

            let seen = i + 1;
            let expected_len = seen.min(cap);
            let expected_evicted = u64::try_from(seen.saturating_sub(cap)).unwrap();
            prop_assert_eq!(gate.dedupe_len(), expected_len);
            prop_assert_eq!(gate.forwarded(), expected_len);
            prop_assert_eq!(gate.evicted_count(), expected_evicted);
            prop_assert_eq!(gate.dedupe_remaining_capacity(), cap.saturating_sub(expected_len));
            prop_assert_eq!(gate.dedupe_remaining(), cap.saturating_sub(expected_len));
            prop_assert_eq!(gate.is_dedupe_full(), expected_len >= cap);

            last_inbound = inbound;
            last_forwarded = Some(out);
        }

        let len_before = gate.dedupe_len();
        let evicted_before = gate.evicted_count();

        // Redelivering the most recent inbound message refuses as Duplicate without mutating counters.
        let dup = gate.decide(&last_inbound, 9_000);
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(gate.dedupe_len(), len_before);
        prop_assert_eq!(gate.evicted_count(), evicted_before);

        // Echoing our own forwarded message refuses as AlreadyInChain (precedence over Duplicate).
        let echo = gate.decide(last_forwarded.as_ref().unwrap(), 9_001);
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(gate.dedupe_len(), len_before);
        prop_assert_eq!(gate.evicted_count(), evicted_before);

        // Live frontier revocation preserves dedupe state and blocks subsequent distinct messages.
        prop_assert!(gate.frontier_mut().revoke(&group, &origin_id));
        prop_assert!(!gate.frontier().is_authorized(&origin_id, &group));
        prop_assert_eq!(gate.dedupe_len(), len_before);
        prop_assert_eq!(gate.evicted_count(), evicted_before);

        let after_revoke = make_inbound(&origin_key, &group, u64::try_from(msg_count).unwrap(), &payload);
        let refused = gate.decide(&after_revoke, 9_002);
        prop_assert_eq!(
            refused.refusal(),
            Some(&GateRefusal::NotAuthorized {
                origin: origin_id,
                group,
            })
        );
        prop_assert_eq!(gate.dedupe_len(), len_before);
        prop_assert_eq!(gate.evicted_count(), evicted_before);
    }

    #[test]
    fn relay_gate_zero_max_hops_refuses_with_cap_reached(
        relay_seed in 1u8..=250u8,
        origin_seed in 1u8..=250u8,
        group in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(relay_seed != origin_seed);
        let relay_key = SigningKey::from_bytes(&[relay_seed; 32]);
        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
        let inbound = make_inbound(&origin_key, &group, 0, b"cap-test");

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &inbound.envelope.origin);

        let mut gate = RelayGate::with_max_hops(&relay_key, frontier, 0).with_dedupe_limit(4);
        prop_assert_eq!(gate.max_hops(), 0);
        prop_assert_eq!(gate.dedupe_capacity(), 4);

        let decision = gate.decide(&inbound, 2_000);
        prop_assert_eq!(decision.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(gate.forwarded(), 0);
    }
}

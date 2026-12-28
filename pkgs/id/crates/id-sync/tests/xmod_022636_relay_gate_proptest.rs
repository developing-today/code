//! Property-based audit tests for `id_sync::relay_gate` (Refs #3796, Refs #2036).
//!
//! Exercises `AllowlistFrontier` state-model equivalence and empty-group
//! pruning, `RelayGate::decide` check precedence and non-mutating refusals,
//! multi-hop bridge forwarding and hop-cap enforcement, loop detection vs.
//! dedupe ordering, bounded dedupe eviction and capacity invariants, live
//! frontier revocation, and `Debug` secret redaction.

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, HopRecord, RelayRefusal, RelayedMessage,
    check_hop_chain,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn arb_ascii_name(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "g".to_owned()))
}

fn signed_inline(
    origin_key: &SigningKey,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    at: u64,
) -> Result<ChainedEnvelope, String> {
    ChainedEnvelope::signed(
        origin_key,
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        at,
    )
    .map_err(|e| e.to_string())
}

proptest! {
    #[test]
    fn allowlist_frontier_matches_reference_map_and_prunes_empty_groups(
        ops in proptest::collection::vec((any::<bool>(), 0_u8..4, 0_u8..5), 1..=40),
    ) {
        let groups = ["alpha", "beta", "gamma", "delta"];
        let origins = ["o0", "o1", "o2", "o3", "o4"];

        let mut frontier = AllowlistFrontier::new();
        let mut model: HashMap<&str, HashSet<&str>> = HashMap::new();

        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (is_allow, g_idx, o_idx) in ops {
            let group = groups[usize::from(g_idx)];
            let origin = origins[usize::from(o_idx)];

            if is_allow {
                frontier.allow(group, origin);
                model.entry(group).or_default().insert(origin);
            } else {
                let actual_removed = frontier.revoke(group, origin);
                let expected_removed = match model.get_mut(group) {
                    Some(set) => {
                        let removed = set.remove(origin);
                        if set.is_empty() {
                            model.remove(group);
                        }
                        removed
                    }
                    None => false,
                };
                prop_assert_eq!(actual_removed, expected_removed);
            }

            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(frontier.group_count(), model.len());
            for g in groups {
                let expected_count = model.get(g).map_or(0, HashSet::len);
                prop_assert_eq!(frontier.member_count(g), expected_count);
                for o in origins {
                    let expected_auth = model.get(g).is_some_and(|s| s.contains(o));
                    prop_assert_eq!(frontier.is_authorized(o, g), expected_auth);
                }
            }
        }
    }

    #[test]
    fn decide_forwards_valid_member_message_and_distinguishes_duplicate_vs_echo(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in arb_ascii_name(16),
        sequence in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let Ok(env) = signed_inline(&origin_key, &group, sequence, payload, at) else {
            return Err(TestCaseError::fail("signed_inline should succeed"));
        };
        let inbound = RelayedMessage::new(env.clone());
        let Ok(expected_id) = inbound.message_id() else {
            return Err(TestCaseError::fail("message_id should succeed"));
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &env.origin);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let decision = gate.decide(&inbound, received_at);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);
        let GateDecision::Forward(forwarded) = decision else {
            return Err(TestCaseError::fail("expected Forward decision"));
        };

        prop_assert_eq!(&forwarded.envelope, &env);
        let Ok(forwarded_id) = forwarded.message_id() else {
            return Err(TestCaseError::fail("forwarded message_id should succeed"));
        };
        prop_assert_eq!(&forwarded_id, &expected_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(&forwarded.hops[0].previous_hop, &None);
        prop_assert_eq!(forwarded.hops[0].received_at, received_at);
        prop_assert!(forwarded.verify_envelope().is_ok());
        prop_assert!(check_hop_chain(&expected_id, &forwarded.hops, gate.max_hops()).is_ok());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Redelivery without our hop yields Duplicate.
        let dup = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);

        // Echo carrying our own hop reports AlreadyInChain before Duplicate.
        let echo = gate.decide(&forwarded, received_at.saturating_add(2));
        prop_assert!(!echo.is_forward());
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn refusal_precedence_and_zero_dedupe_mutation_on_refusal(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        other_relay_seed in any::<[u8; 32]>(),
        group in arb_ascii_name(12),
        sequence in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let other_relay_key = SigningKey::from_bytes(&other_relay_seed);

        let Ok(valid_env) = signed_inline(&origin_key, &group, sequence, payload, at) else {
            return Err(TestCaseError::fail("signed_inline should succeed"));
        };
        let Ok(msg_id) = valid_env.message_id() else {
            return Err(TestCaseError::fail("message_id should succeed"));
        };

        // Unauthorized frontier: envelope and chain checks must still run first.
        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());

        let mut modified_env = valid_env.clone();
        modified_env.sequence = modified_env.sequence.wrapping_add(1);
        let env_refusal = gate.decide(&RelayedMessage::new(modified_env), at);
        prop_assert!(matches!(
            env_refusal,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 0);

        let Ok(mut bad_hop) = HopRecord::signed(&other_relay_key, &msg_id, None, at) else {
            return Err(TestCaseError::fail("HopRecord::signed should succeed"));
        };
        bad_hop.signature = "00".repeat(64);
        let bad_chain_msg = RelayedMessage {
            envelope: valid_env.clone(),
            hops: vec![bad_hop],
        };
        let chain_refusal = gate.decide(&bad_chain_msg, at);
        prop_assert!(matches!(
            chain_refusal,
            GateDecision::Refuse(GateRefusal::InvalidChain(_))
        ));
        prop_assert_eq!(gate.forwarded(), 0);

        let auth_refusal = gate.decide(&RelayedMessage::new(valid_env.clone()), at);
        prop_assert_eq!(
            auth_refusal,
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: valid_env.origin,
                group,
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn multi_hop_bridge_chain_preserves_envelope_and_enforces_max_hops(
        origin_seed in any::<[u8; 32]>(),
        max_hops in 1_usize..=4,
        base_seed in 10_u8..200,
        sequence in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=48),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let Ok(env) = signed_inline(&origin_key, "bridge-group", sequence, payload, 1_000) else {
            return Err(TestCaseError::fail("signed_inline should succeed"));
        };
        let Ok(origin_id) = env.message_id() else {
            return Err(TestCaseError::fail("message_id should succeed"));
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("bridge-group", &env.origin);

        let mut current = RelayedMessage::new(env.clone());
        let mut expected_relays: Vec<String> = Vec::with_capacity(max_hops);

        for hop_idx in 0..max_hops {
            let step_u8 = u8::try_from(hop_idx).unwrap_or(0);
            let relay_key = SigningKey::from_bytes(&[base_seed.wrapping_add(step_u8); 32]);
            let mut gate = RelayGate::with_max_hops(&relay_key, frontier.clone(), max_hops);
            let relay_id = gate.relay_id();
            let received_at = 2_000_u64.saturating_add(hop_idx as u64);

            let decision = gate.decide(&current, received_at);
            let GateDecision::Forward(next) = decision else {
                return Err(TestCaseError::fail("authorized hop below cap must forward"));
            };
            prop_assert_eq!(&next.envelope, &env);
            let Ok(next_id) = next.message_id() else {
                return Err(TestCaseError::fail("next message_id should succeed"));
            };
            prop_assert_eq!(&next_id, &origin_id);
            prop_assert_eq!(next.hops.len(), hop_idx + 1);
            prop_assert_eq!(
                next.hops[hop_idx].previous_hop.as_deref(),
                expected_relays.last().map(String::as_str)
            );
            expected_relays.push(relay_id);
            current = next;
        }

        // One more distinct relay at the cap must refuse with CapReached.
        let extra_seed = base_seed.wrapping_add(u8::try_from(max_hops).unwrap_or(0));
        let cap_relay = SigningKey::from_bytes(&[extra_seed; 32]);
        let mut cap_gate = RelayGate::with_max_hops(&cap_relay, frontier, max_hops);
        prop_assert_eq!(
            cap_gate.decide(&current, 9_000),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
        prop_assert_eq!(cap_gate.forwarded(), 0);
    }

    #[test]
    fn bounded_dedupe_eviction_capacity_accounting_and_live_revocation(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        capacity in 1_usize..=6,
        total_msgs in 1_usize..=12,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let Ok(sample_env) = signed_inline(&origin_key, "dedupe-group", 0, vec![1], 1_000) else {
            return Err(TestCaseError::fail("sample_env should sign"));
        };
        let origin_id = sample_env.origin.clone();

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("dedupe-group", &origin_id);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, capacity);

        prop_assert_eq!(gate.dedupe_capacity(), capacity);
        prop_assert_eq!(gate.dedupe_len(), 0);
        prop_assert_eq!(gate.evicted_count(), 0);
        prop_assert_eq!(gate.dedupe_remaining(), capacity);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), capacity);
        prop_assert!(!gate.is_dedupe_full());

        for idx in 0..total_msgs {
            let Ok(env) = signed_inline(
                &origin_key,
                "dedupe-group",
                idx as u64,
                vec![u8::try_from(idx).unwrap_or(0)],
                1_000_u64.saturating_add(idx as u64),
            ) else {
                return Err(TestCaseError::fail("signed_inline should succeed"));
            };
            let decision = gate.decide(&RelayedMessage::new(env), 2_000_u64.saturating_add(idx as u64));
            prop_assert!(decision.is_forward());

            let seen = idx + 1;
            let expected_len = seen.min(capacity);
            let expected_evicted = seen.saturating_sub(capacity) as u64;
            prop_assert_eq!(gate.dedupe_len(), expected_len);
            prop_assert_eq!(gate.forwarded(), expected_len);
            prop_assert_eq!(gate.evicted_count(), expected_evicted);
            prop_assert_eq!(gate.dedupe_remaining(), capacity - expected_len);
            prop_assert_eq!(gate.dedupe_remaining_capacity(), capacity - expected_len);
            prop_assert_eq!(gate.is_dedupe_full(), expected_len >= capacity);
        }

        // Live revocation via frontier_mut retains dedupe state while refusing new messages.
        let len_before = gate.dedupe_len();
        prop_assert!(gate.frontier_mut().revoke("dedupe-group", &origin_id));
        prop_assert_eq!(gate.dedupe_len(), len_before);
        prop_assert!(gate.frontier().is_empty());

        let Ok(after_env) = signed_inline(&origin_key, "dedupe-group", 9_999, vec![9], 9_999) else {
            return Err(TestCaseError::fail("after_env should sign"));
        };
        let blocked = gate.decide(&RelayedMessage::new(after_env), 10_000);
        prop_assert!(matches!(
            blocked,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized after revocation");
        prop_assert_eq!(gate.dedupe_len(), len_before);
    }
}

#[test]
fn refusal_codes_conversions_builder_and_debug_redaction() -> Result<(), String> {
    let relay_key = SigningKey::from_bytes(&[0x42_u8; 32]);
    let gate = RelayGate::with_max_hops(&relay_key, AllowlistFrontier::new(), DEFAULT_MAX_HOPS)
        .with_dedupe_limit(3);

    if gate.max_hops() != DEFAULT_MAX_HOPS {
        return Err(format!(
            "expected default max_hops, got {}",
            gate.max_hops()
        ));
    }
    if gate.dedupe_capacity() != 3 {
        return Err(format!(
            "expected dedupe_capacity 3, got {}",
            gate.dedupe_capacity()
        ));
    }

    let debug_str = format!("{gate:?}");
    if !debug_str.contains("<redacted>") {
        return Err(format!(
            "Debug output must redact relay_secret: {debug_str}"
        ));
    }

    let from_loop: GateRefusal = RelayRefusal::AlreadyInChain.into();
    let from_cap: GateRefusal = RelayRefusal::CapReached.into();
    if from_loop != GateRefusal::AlreadyInChain || from_loop.code() != "already_in_chain" {
        return Err("RelayRefusal::AlreadyInChain conversion mismatch".to_owned());
    }
    if from_cap != GateRefusal::CapReached || from_cap.code() != "cap_reached" {
        return Err("RelayRefusal::CapReached conversion mismatch".to_owned());
    }

    let cases = [
        (
            GateRefusal::InvalidEnvelope("e".to_owned()),
            "invalid_envelope",
        ),
        (GateRefusal::InvalidChain("c".to_owned()), "invalid_chain"),
        (
            GateRefusal::NotAuthorized {
                origin: "o".to_owned(),
                group: "g".to_owned(),
            },
            "not_authorized",
        ),
        (GateRefusal::Duplicate, "duplicate"),
        (GateRefusal::AlreadyInChain, "already_in_chain"),
        (GateRefusal::CapReached, "cap_reached"),
    ];
    for (refusal, expected_code) in cases {
        if refusal.code() != expected_code {
            return Err(format!(
                "code mismatch: expected {expected_code}, got {}",
                refusal.code()
            ));
        }
        if refusal.to_string().is_empty() {
            return Err(format!("Display output was empty for {expected_code}"));
        }
    }
    Ok(())
}

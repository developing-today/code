//! Property-based audit tests for `id_sync::relay_gate` (Refs #2036, Refs #3796).

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_relayed(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    created_at: u64,
) -> Result<RelayedMessage, String> {
    let key = signing_key(origin_seed);
    let env = ChainedEnvelope::signed(
        &key,
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        created_at,
    )
    .map_err(|e| format!("{e}"))?;
    Ok(RelayedMessage::new(env))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_allowlist_frontier_allow_revoke_invariants(
        ops in prop::collection::vec((any::<bool>(), 0u8..5, 0u8..5), 1..40),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: HashMap<String, HashSet<String>> = HashMap::new();

        for (is_allow, group_idx, origin_idx) in ops {
            let group = format!("g-{group_idx}");
            let origin = format!("o-{origin_idx}");

            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group.clone()).or_default().insert(origin.clone());
            } else {
                let actual = frontier.revoke(&group, &origin);
                let mut empty_after = false;
                let expected = model.get_mut(&group).is_some_and(|set| {
                    let removed = set.remove(&origin);
                    empty_after = set.is_empty();
                    removed
                });
                if empty_after {
                    model.remove(&group);
                }
                prop_assert_eq!(actual, expected);
            }

            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            let expected_members = model.get(&group).map_or(0, HashSet::len);
            prop_assert_eq!(frontier.member_count(&group), expected_members);
            let expected_auth = model
                .get(&group)
                .is_some_and(|set| set.contains(&origin));
            prop_assert_eq!(frontier.is_authorized(&origin, &group), expected_auth);
        }
    }

    #[test]
    fn prop_valid_member_forwards_once_then_dedupes_preserving_envelope(
        origin_seed in 1u8..120,
        relay_seed in 121u8..250,
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        created_at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let Ok(inbound) = signed_relayed(origin_seed, "group-a", sequence, payload, created_at) else {
            return Err(TestCaseError::fail("signed_relayed failed"));
        };
        let Ok(expected_id) = inbound.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &inbound.envelope.origin);
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let first = gate.decide(&inbound, received_at);
        prop_assert!(first.is_forward());
        prop_assert!(first.refusal().is_none());
        let GateDecision::Forward(out) = first else {
            return Err(TestCaseError::fail("expected Forward"));
        };

        prop_assert_eq!(out.envelope.clone(), inbound.envelope.clone());
        let Ok(out_id) = out.message_id() else {
            return Err(TestCaseError::fail("out message_id failed"));
        };
        prop_assert_eq!(out_id, expected_id);
        prop_assert_eq!(out.hops.len(), 1);
        prop_assert_eq!(out.hops[0].relay.clone(), gate.relay_id());
        prop_assert!(out.hops[0].previous_hop.is_none());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        let second = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!second.is_forward());
        prop_assert_eq!(second.clone(), GateDecision::Refuse(GateRefusal::Duplicate));
        prop_assert_eq!(second.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn prop_forged_and_unauthorized_never_consume_dedupe_state(
        origin_seed in 1u8..100,
        relay_seed in 101u8..200,
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        received_at in any::<u64>(),
    ) {
        let Ok(valid) = signed_relayed(origin_seed, "group-auth", sequence, payload, 1_000) else {
            return Err(TestCaseError::fail("signed_relayed failed"));
        };

        let mut unauth_gate = RelayGate::new(&signing_key(relay_seed), AllowlistFrontier::new());
        let unauth = unauth_gate.decide(&valid, received_at);
        prop_assert!(!unauth.is_forward());
        match unauth.refusal() {
            Some(refusal @ GateRefusal::NotAuthorized { origin, group }) => {
                prop_assert_eq!(refusal.code(), "not_authorized");
                prop_assert_eq!(origin, &valid.envelope.origin);
                prop_assert_eq!(group, "group-auth");
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected refusal: {other:?}")));
            }
        }
        prop_assert_eq!(unauth_gate.forwarded(), 0);
        prop_assert_eq!(unauth_gate.dedupe_len(), 0);
        prop_assert_eq!(unauth_gate.evicted_count(), 0);

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-auth", &valid.envelope.origin);
        let mut auth_gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let mut forged = valid;
        forged.envelope.content = ChainedContent::Inline {
            bytes: b"tampered-bytes".to_vec(),
        };
        let forged_res = auth_gate.decide(&forged, received_at);
        match forged_res.refusal() {
            Some(refusal @ GateRefusal::InvalidEnvelope(_)) => {
                prop_assert_eq!(refusal.code(), "invalid_envelope");
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected refusal: {other:?}")));
            }
        }
        prop_assert_eq!(auth_gate.forwarded(), 0);
        prop_assert_eq!(auth_gate.dedupe_len(), 0);
    }

    #[test]
    fn prop_self_loop_and_zero_hop_cap_refuse_before_dedupe(
        origin_seed in 1u8..100,
        relay_seed in 101u8..200,
        sequence in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let Ok(inbound) = signed_relayed(origin_seed, "group-cap", sequence, b"ping".to_vec(), 500)
        else {
            return Err(TestCaseError::fail("signed_relayed failed"));
        };

        let mut frontier_cap = AllowlistFrontier::new();
        frontier_cap.allow("group-cap", &inbound.envelope.origin);
        let mut zero_cap_gate = RelayGate::with_max_hops(&signing_key(relay_seed), frontier_cap, 0);
        prop_assert_eq!(zero_cap_gate.max_hops(), 0);
        let cap_decision = zero_cap_gate.decide(&inbound, received_at);
        prop_assert_eq!(cap_decision, GateDecision::Refuse(GateRefusal::CapReached));
        prop_assert_eq!(zero_cap_gate.forwarded(), 0);

        let mut frontier_loop = AllowlistFrontier::new();
        frontier_loop.allow("group-cap", &inbound.envelope.origin);
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier_loop);
        let GateDecision::Forward(forwarded) = gate.decide(&inbound, received_at) else {
            return Err(TestCaseError::fail("expected initial forward"));
        };
        let loop_decision = gate.decide(&forwarded, received_at.saturating_add(1));
        prop_assert_eq!(
            loop_decision,
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn prop_bounded_dedupe_capacity_and_eviction_accounting(
        origin_seed in 1u8..100,
        relay_seed in 101u8..200,
        cap in 1usize..8,
        msg_count in 1usize..16,
    ) {
        let Ok(probe) = signed_relayed(origin_seed, "group-dedupe", 0, b"x".to_vec(), 100) else {
            return Err(TestCaseError::fail("probe failed"));
        };
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-dedupe", &probe.envelope.origin);
        let mut gate = RelayGate::with_dedupe_capacity(&signing_key(relay_seed), frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        for seq in 0..msg_count {
            let Ok(seq_u64) = u64::try_from(seq) else {
                return Err(TestCaseError::fail("seq exceeds u64"));
            };
            let Ok(msg) = signed_relayed(origin_seed, "group-dedupe", seq_u64, b"x".to_vec(), 100)
            else {
                return Err(TestCaseError::fail("signed_relayed failed"));
            };
            let decision = gate.decide(&msg, seq_u64);
            prop_assert!(decision.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(
                gate.dedupe_len().saturating_add(gate.dedupe_remaining()),
                cap
            );
            prop_assert_eq!(gate.dedupe_remaining(), gate.dedupe_remaining_capacity());
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= cap);
        }

        let Ok(expected_evicted) = u64::try_from(msg_count.saturating_sub(cap)) else {
            return Err(TestCaseError::fail("evicted exceeds u64"));
        };
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
        prop_assert_eq!(gate.forwarded(), msg_count.min(cap));
    }

    #[test]
    fn prop_two_hop_chain_and_live_frontier_revocation(
        origin_seed in 1u8..80,
        relay_a_seed in 81u8..160,
        relay_b_seed in 161u8..240,
        seq_first in 0u64..10_000,
    ) {
        let Ok(msg1) = signed_relayed(origin_seed, "group-bridge", seq_first, b"m1".to_vec(), 10)
        else {
            return Err(TestCaseError::fail("msg1 failed"));
        };
        let Ok(msg2) = signed_relayed(
            origin_seed,
            "group-bridge",
            seq_first.saturating_add(1),
            b"m2".to_vec(),
            11,
        ) else {
            return Err(TestCaseError::fail("msg2 failed"));
        };

        let mut frontier_a = AllowlistFrontier::new();
        frontier_a.allow("group-bridge", &msg1.envelope.origin);
        let mut gate_a = RelayGate::new(&signing_key(relay_a_seed), frontier_a);

        let mut frontier_b = AllowlistFrontier::new();
        frontier_b.allow("group-bridge", &msg1.envelope.origin);
        let mut gate_b = RelayGate::new(&signing_key(relay_b_seed), frontier_b).with_dedupe_limit(4);

        let GateDecision::Forward(hop1) = gate_a.decide(&msg1, 100) else {
            return Err(TestCaseError::fail("gate_a failed to forward"));
        };
        let GateDecision::Forward(hop2) = gate_b.decide(&hop1, 200) else {
            return Err(TestCaseError::fail("gate_b failed to forward"));
        };
        prop_assert_eq!(hop2.hops.len(), 2);
        prop_assert_eq!(hop2.hops[0].relay.clone(), gate_a.relay_id());
        prop_assert_eq!(hop2.hops[1].relay.clone(), gate_b.relay_id());
        prop_assert_eq!(hop2.hops[1].previous_hop.clone(), Some(gate_a.relay_id()));

        prop_assert!(gate_b.frontier().is_authorized(&msg1.envelope.origin, "group-bridge"));
        prop_assert!(gate_b.frontier_mut().revoke("group-bridge", &msg1.envelope.origin));
        prop_assert!(!gate_b.frontier().is_authorized(&msg1.envelope.origin, "group-bridge"));
        prop_assert_eq!(gate_b.dedupe_len(), 1);

        let after_revoke = gate_b.decide(&msg2, 300);
        prop_assert!(
            matches!(
                after_revoke,
                GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
            ),
            "expected NotAuthorized refusal"
        );
        prop_assert_eq!(gate_b.dedupe_len(), 1);
    }
}

#[test]
fn boundary_refusal_codes_display_debug_and_conversions() {
    assert_eq!(
        GateRefusal::from(RelayRefusal::AlreadyInChain),
        GateRefusal::AlreadyInChain
    );
    assert_eq!(
        GateRefusal::from(RelayRefusal::CapReached),
        GateRefusal::CapReached
    );

    let refusals = [
        (
            GateRefusal::InvalidEnvelope("bad".to_owned()),
            "invalid_envelope",
        ),
        (
            GateRefusal::InvalidChain("broken".to_owned()),
            "invalid_chain",
        ),
        (
            GateRefusal::NotAuthorized {
                origin: "orig".to_owned(),
                group: "grp".to_owned(),
            },
            "not_authorized",
        ),
        (GateRefusal::Duplicate, "duplicate"),
        (GateRefusal::AlreadyInChain, "already_in_chain"),
        (GateRefusal::CapReached, "cap_reached"),
    ];
    for (refusal, expected_code) in refusals {
        assert_eq!(refusal.code(), expected_code);
        assert!(!format!("{refusal}").is_empty());
    }

    let gate = RelayGate::new(&signing_key(9), AllowlistFrontier::new());
    assert_eq!(gate.max_hops(), DEFAULT_MAX_HOPS);
    let debug_str = format!("{gate:?}");
    assert!(debug_str.contains("<redacted>"));
}

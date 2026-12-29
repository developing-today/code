//! Property-based tests for `id_sync::relay_gate` (#2036, #3796, #2035, #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signed_direct(
    origin_key: &SigningKey,
    group: &str,
    sequence: u64,
    at: u64,
) -> Option<RelayedMessage> {
    let envelope = ChainedEnvelope::signed(
        origin_key,
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: sequence.to_le_bytes().to_vec(),
        },
        at,
    )
    .ok()?;
    Some(RelayedMessage::new(envelope))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_allowlist_frontier_allow_revoke_conservation(
        ops in prop::collection::vec((any::<bool>(), 0u8..4, 0u8..4), 1..=32),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut oracle: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (is_allow, group_idx, origin_idx) in ops {
            let group = format!("grp-{group_idx}");
            let origin = format!("orig-{origin_idx}");
            if is_allow {
                frontier.allow(&group, &origin);
                oracle.entry(group.clone()).or_default().insert(origin.clone());
            } else {
                let got = frontier.revoke(&group, &origin);
                let expected = if let Some(members) = oracle.get_mut(&group) {
                    let removed = members.remove(&origin);
                    if members.is_empty() {
                        oracle.remove(&group);
                    }
                    removed
                } else {
                    false
                };
                prop_assert_eq!(got, expected);
            }

            prop_assert_eq!(frontier.is_empty(), oracle.is_empty());
            prop_assert_eq!(frontier.group_count(), oracle.len());
            for g in 0u8..4 {
                let g_name = format!("grp-{g}");
                let expected_count = oracle.get(&g_name).map_or(0, BTreeSet::len);
                prop_assert_eq!(frontier.member_count(&g_name), expected_count);
                for o in 0u8..4 {
                    let o_name = format!("orig-{o}");
                    let expected_auth = oracle
                        .get(&g_name)
                        .is_some_and(|m| m.contains(&o_name));
                    prop_assert_eq!(frontier.is_authorized(&o_name, &g_name), expected_auth);
                }
            }
        }
    }

    #[test]
    fn proptest_relay_gate_authorized_forward_dedupe_and_echo_refusal(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group_suffix in "[a-z0-9_-]{1,12}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let group = format!("grp-{group_suffix}");
        let Some(msg) = signed_direct(&origin_key, &group, sequence, at) else {
            prop_assert!(false, "signed_direct must succeed");
            return Ok(());
        };
        let Ok(expected_id) = msg.message_id() else {
            prop_assert!(false, "message_id must succeed");
            return Ok(());
        };

        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());

        // Unauthorized origin is refused before touching dedupe.
        let denied = gate.decide(&msg, received_at);
        prop_assert!(!denied.is_forward());
        prop_assert_eq!(denied.refusal().map(GateRefusal::code), Some("not_authorized"));
        prop_assert_eq!(gate.forwarded(), 0);

        // Live authorization allows forwarding and appends this relay's hop.
        gate.frontier_mut().allow(&group, &msg.envelope.origin);
        let forwarded = match gate.decide(&msg, received_at) {
            GateDecision::Forward(out) => out,
            GateDecision::Refuse(reason) => {
                prop_assert!(false, "authorized message must forward, got {reason}");
                return Ok(());
            }
        };
        prop_assert_eq!(forwarded.message_id().ok(), Some(expected_id));
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(gate.forwarded(), 1);

        // Replaying the original direct message triggers Duplicate.
        let dup = gate.decide(&msg, received_at.saturating_add(1));
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(dup.refusal().map(GateRefusal::code), Some("duplicate"));

        // Echoing the forwarded message carrying our own hop triggers AlreadyInChain.
        let echo = gate.decide(&forwarded, received_at.saturating_add(2));
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(echo.refusal().map(GateRefusal::code), Some("already_in_chain"));
    }

    #[test]
    fn proptest_relay_gate_dedupe_capacity_and_max_hops_cap(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        dedupe_cap in 1usize..=6,
        msg_count in 1usize..=12,
        max_hops in 0usize..=3,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let group = "grp-cap";
        let Some(probe) = signed_direct(&origin_key, group, 0, 10) else {
            prop_assert!(false, "probe message must build");
            return Ok(());
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(group, &probe.envelope.origin);
        let mut gate = RelayGate::with_max_hops(&relay_key, frontier, max_hops)
            .with_dedupe_limit(dedupe_cap);
        prop_assert_eq!(gate.max_hops(), max_hops);
        prop_assert_eq!(gate.dedupe_capacity(), dedupe_cap);

        if max_hops == 0 {
            let decision = gate.decide(&probe, 20);
            prop_assert_eq!(decision.refusal(), Some(&GateRefusal::CapReached));
            prop_assert_eq!(decision.refusal().map(GateRefusal::code), Some("cap_reached"));
            prop_assert_eq!(gate.forwarded(), 0);
            prop_assert_eq!(gate.evicted_count(), 0);
            return Ok(());
        }

        for seq in 0..msg_count {
            let seq_u64 = u64::try_from(seq).unwrap_or(u64::MAX);
            let Some(msg) = signed_direct(&origin_key, group, seq_u64, seq_u64) else {
                prop_assert!(false, "message must build");
                return Ok(());
            };
            let decision = gate.decide(&msg, seq_u64.saturating_add(1));
            prop_assert!(decision.is_forward());
        }

        let expected_len = msg_count.min(dedupe_cap);
        let expected_evicted = u64::try_from(msg_count.saturating_sub(dedupe_cap)).unwrap_or(u64::MAX);
        prop_assert_eq!(gate.dedupe_len(), expected_len);
        prop_assert_eq!(gate.forwarded(), expected_len);
        prop_assert_eq!(gate.dedupe_remaining(), dedupe_cap.saturating_sub(expected_len));
        prop_assert_eq!(gate.is_dedupe_full(), expected_len >= dedupe_cap);
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }
}

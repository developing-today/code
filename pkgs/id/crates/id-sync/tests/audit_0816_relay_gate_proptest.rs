//! Property-based audit tests for `id_sync::relay_gate` covering
//! `AllowlistFrontier` allow/revoke/count invariants, `RelayGate`
//! validate-before-forward decision totality, unauthorized/duplicate/
//! loop/hop-cap refusal paths, and bounded dedupe cache eviction
//! (Refs #4406, Refs #25105).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signed_msg(
    origin_key: &SigningKey,
    group: &str,
    seq: u64,
    payload: Vec<u8>,
) -> Result<RelayedMessage, String> {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        seq,
        Vec::new(),
        "chat.message",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )
    .map_err(|err| format!("ChainedEnvelope::signed failed: {err}"))?;
    Ok(RelayedMessage::new(env))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn allowlist_frontier_allow_revoke_and_counts_are_exact(
        group in "[a-z0-9_-]{1,16}",
        origin_a in "[0-9a-f]{8,16}",
        origin_b in "[0-9a-f]{8,16}",
    ) {
        prop_assume!(origin_a != origin_b);
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count(&group), 0);

        frontier.allow(&group, &origin_a);
        frontier.allow(&group, &origin_a); // idempotent
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group), 1);
        prop_assert!(frontier.is_authorized(&origin_a, &group));
        prop_assert!(!frontier.is_authorized(&origin_b, &group));

        frontier.allow(&group, &origin_b);
        prop_assert_eq!(frontier.member_count(&group), 2);
        prop_assert!(frontier.revoke(&group, &origin_a));
        prop_assert!(!frontier.revoke(&group, &origin_a));
        prop_assert!(!frontier.is_authorized(&origin_a, &group));
        prop_assert_eq!(frontier.member_count(&group), 1);

        prop_assert!(frontier.revoke(&group, &origin_b));
        prop_assert_eq!(frontier.member_count(&group), 0);
        prop_assert!(frontier.is_empty());
    }

    #[test]
    fn relay_gate_forwards_authorized_and_refuses_unauthorized_or_duplicate(
        origin_seed in prop::array::uniform32(any::<u8>()),
        relay_seed in prop::array::uniform32(any::<u8>()),
        group in "[a-z0-9_-]{1,16}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let msg = match signed_msg(&origin_key, &group, seq, payload) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        // Unauthorized origin is refused without mutating dedupe state.
        let mut closed_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let refused = closed_gate.decide(&msg, received_at);
        prop_assert!(!refused.is_forward());
        prop_assert_eq!(
            refused.refusal().map(GateRefusal::code),
            Some("not_authorized")
        );
        prop_assert_eq!(closed_gate.forwarded(), 0);
        prop_assert_eq!(closed_gate.dedupe_len(), 0);

        // Authorized origin is forwarded with this relay's hop appended, preserving message ID.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &msg.envelope.origin);
        let mut gate = RelayGate::new(&relay_key, frontier);
        let orig_id = match msg.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err}"))),
        };

        let first = gate.decide(&msg, received_at);
        match first {
            GateDecision::Forward(forwarded) => {
                prop_assert_eq!(forwarded.hops.len(), 1);
                let relay_id = gate.relay_id();
                prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
                let fwd_id = match forwarded.message_id() {
                    Ok(id) => id,
                    Err(err) => return Err(TestCaseError::fail(format!("fwd message_id failed: {err}"))),
                };
                prop_assert_eq!(fwd_id, orig_id);
                prop_assert!(forwarded.check_hops().is_ok());
            }
            GateDecision::Refuse(reason) => {
                return Err(TestCaseError::fail(format!("expected Forward, got Refuse({reason:?})")));
            }
        }
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Redelivering the exact same message is refused as Duplicate.
        let second = gate.decide(&msg, received_at.saturating_add(1));
        prop_assert_eq!(second, GateDecision::Refuse(GateRefusal::Duplicate));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn relay_gate_refuses_loop_already_in_chain_and_hop_cap_reached(
        origin_seed in prop::array::uniform32(any::<u8>()),
        relay_a_seed in prop::array::uniform32(any::<u8>()),
        relay_b_seed in prop::array::uniform32(any::<u8>()),
        group in "[a-z0-9_-]{1,12}",
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a_key = SigningKey::from_bytes(&relay_a_seed);
        let relay_b_key = SigningKey::from_bytes(&relay_b_seed);
        prop_assume!(relay_a_key.verifying_key() != relay_b_key.verifying_key());

        let msg = match signed_msg(&origin_key, &group, 1, b"hello".to_vec()) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let mut frontier_a = AllowlistFrontier::new();
        frontier_a.allow(&group, &msg.envelope.origin);
        let mut gate_a = RelayGate::with_max_hops(&relay_a_key, frontier_a.clone(), 4);

        let forwarded_a = match gate_a.decide(&msg, 100) {
            GateDecision::Forward(m) => m,
            GateDecision::Refuse(r) => return Err(TestCaseError::fail(format!("gate_a refused: {r:?}"))),
        };

        // A fresh instance of relay A (empty dedupe) still refuses loop via AlreadyInChain.
        let mut gate_a_fresh = RelayGate::with_max_hops(&relay_a_key, frontier_a.clone(), 4);
        let loop_decision = gate_a_fresh.decide(&forwarded_a, 101);
        prop_assert_eq!(loop_decision, GateDecision::Refuse(GateRefusal::AlreadyInChain));

        // Relay B with max_hops = 1 refuses a 1-hop message with CapReached.
        let mut gate_b_capped = RelayGate::with_max_hops(&relay_b_key, frontier_a, 1);
        let cap_decision = gate_b_capped.decide(&forwarded_a, 102);
        prop_assert_eq!(cap_decision, GateDecision::Refuse(GateRefusal::CapReached));
    }

    #[test]
    fn relay_gate_dedupe_capacity_bounds_len_and_tracks_evictions(
        origin_seed in prop::array::uniform32(any::<u8>()),
        relay_seed in prop::array::uniform32(any::<u8>()),
        cap in 1usize..=6,
        extra in 1usize..=6,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let sample = match signed_msg(&origin_key, "grp", 0, Vec::new()) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &sample.envelope.origin);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), cap);
        prop_assert!(!gate.is_dedupe_full());

        let total = cap + extra;
        for seq in 0..total {
            let seq_u64 = u64::try_from(seq).unwrap_or(u64::MAX);
            let msg = match signed_msg(&origin_key, "grp", seq_u64, Vec::new()) {
                Ok(m) => m,
                Err(err) => return Err(TestCaseError::fail(err)),
            };
            prop_assert!(gate.decide(&msg, 1000 + seq_u64).is_forward());
        }

        prop_assert_eq!(gate.forwarded(), cap);
        prop_assert_eq!(gate.dedupe_len(), cap);
        prop_assert!(gate.is_dedupe_full());
        prop_assert_eq!(gate.dedupe_remaining_capacity(), 0);
        prop_assert_eq!(gate.evicted_count(), u64::try_from(extra).unwrap_or(u64::MAX));
    }
}

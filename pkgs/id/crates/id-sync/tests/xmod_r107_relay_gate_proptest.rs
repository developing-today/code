//! Property-based tests for `id_sync::relay_gate` (Run 107).
//!
//! Covers `AllowlistFrontier` allow/revoke/prune state-machine equivalence,
//! `GateRefusal` stable machine codes and `GateDecision::Refuse` accessors,
//! and `RelayGate` constructor/dedupe-capacity/frontier accessor invariants.
//!
//! Refs #4406

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn arb_refusal() -> impl Strategy<Value = GateRefusal> {
    prop_oneof![
        "[a-z0-9 _:-]{0,48}".prop_map(GateRefusal::InvalidEnvelope),
        "[a-z0-9 _:-]{0,48}".prop_map(GateRefusal::InvalidChain),
        ("[a-f0-9]{4,16}", "[a-z0-9_-]{1,16}")
            .prop_map(|(origin, group)| GateRefusal::NotAuthorized { origin, group }),
        Just(GateRefusal::Duplicate),
        Just(GateRefusal::AlreadyInChain),
        Just(GateRefusal::CapReached),
    ]
}

fn expected_refusal_code(refusal: &GateRefusal) -> &'static str {
    match refusal {
        GateRefusal::InvalidEnvelope(_) => "invalid_envelope",
        GateRefusal::InvalidChain(_) => "invalid_chain",
        GateRefusal::NotAuthorized { .. } => "not_authorized",
        GateRefusal::Duplicate => "duplicate",
        GateRefusal::AlreadyInChain => "already_in_chain",
        GateRefusal::CapReached => "cap_reached",
    }
}

proptest! {
    /// `AllowlistFrontier` matches a reference `BTreeMap<group, BTreeSet<origin>>`
    /// across arbitrary sequences of `allow` and `revoke` calls, pruning empty
    /// groups automatically on the last revocation.
    #[test]
    fn prop_allowlist_frontier_state_machine(
        ops in prop::collection::vec(
            (any::<bool>(), "[a-z]{1,4}", "[a-z]{1,4}"),
            0..=48,
        ),
        probe_group in "[a-z]{1,4}",
        probe_origin in "[a-z]{1,4}",
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for (is_allow, group, origin) in ops {
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group).or_default().insert(origin);
            } else {
                let got = frontier.revoke(&group, &origin);
                let expected = if let Some(set) = model.get_mut(&group) {
                    let removed = set.remove(&origin);
                    if set.is_empty() {
                        model.remove(&group);
                    }
                    removed
                } else {
                    false
                };
                prop_assert_eq!(got, expected);
            }
        }

        prop_assert_eq!(frontier.group_count(), model.len());
        prop_assert_eq!(frontier.is_empty(), model.is_empty());
        prop_assert_eq!(
            frontier.member_count(&probe_group),
            model.get(&probe_group).map_or(0, BTreeSet::len)
        );
        prop_assert_eq!(
            frontier.is_authorized(&probe_origin, &probe_group),
            model
                .get(&probe_group)
                .is_some_and(|set| set.contains(&probe_origin))
        );
    }

    /// Every `GateRefusal` maps to its exact snake_case `code()`, formats to a
    /// non-empty `Display` string, and `GateDecision::Refuse` reports
    /// `!is_forward()` with `refusal() == Some(&r)`.
    #[test]
    fn prop_gate_refusal_codes_display_and_decision(refusal in arb_refusal()) {
        prop_assert_eq!(refusal.code(), expected_refusal_code(&refusal));
        prop_assert!(!refusal.to_string().is_empty());

        let decision = GateDecision::Refuse(refusal.clone());
        prop_assert!(!decision.is_forward());
        prop_assert_eq!(decision.refusal(), Some(&refusal));
    }

    /// `RelayGate` constructors preserve `max_hops`, `dedupe_capacity`, hex
    /// `relay_id` length (64 lowercase hex chars), empty initial counters, and
    /// live `frontier_mut` mutations without perturbing dedupe state.
    #[test]
    fn prop_relay_gate_config_and_frontier_accessors(
        key_seed in any::<[u8; 32]>(),
        max_hops in 0_usize..=64,
        dedupe_cap in 1_usize..=512,
        group in "[a-z0-9_-]{1,16}",
        origin in "[a-f0-9]{8,16}",
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let mut gate = RelayGate::with_max_hops(&signing, AllowlistFrontier::new(), max_hops)
            .with_dedupe_limit(dedupe_cap);

        prop_assert_eq!(gate.max_hops(), max_hops);
        prop_assert_eq!(gate.dedupe_capacity(), dedupe_cap);
        prop_assert_eq!(gate.dedupe_len(), 0);
        prop_assert_eq!(gate.forwarded(), 0);
        prop_assert_eq!(gate.evicted_count(), 0);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), dedupe_cap);
        prop_assert_eq!(gate.dedupe_remaining(), dedupe_cap);
        prop_assert!(!gate.is_dedupe_full());

        let rid = gate.relay_id();
        prop_assert_eq!(rid.len(), 64);
        prop_assert!(rid.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        prop_assert!(!gate.frontier().is_authorized(&origin, &group));
        gate.frontier_mut().allow(&group, &origin);
        prop_assert!(gate.frontier().is_authorized(&origin, &group));
        prop_assert_eq!(gate.dedupe_len(), 0);
    }
}

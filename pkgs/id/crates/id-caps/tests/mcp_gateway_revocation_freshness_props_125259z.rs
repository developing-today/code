//! Property-based tests for `mcp_gateway` alias normalization and
//! `revocation_freshness` fail-closed contract algebra (run `125259z`).
//!
//! Refs #4403, #25105.

use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, UPSTREAM_TICK_GAP,
    alias_for,
};
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(name: &str, checkpoint: u64) -> Frontier {
    Frontier::from_inputs(vec![(
        InputId::new(name),
        InputFrontier::relation(checkpoint),
    )])
}

proptest! {
    #[test]
    fn alias_for_is_bounded_lowercase_ascii_and_never_empty(target in ".*") {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty(), "alias must never be empty");
        prop_assert!(alias.len() <= 24, "alias must respect 24-char cap: {alias}");
        prop_assert!(
            alias.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "alias must contain only lowercase ASCII alphanumeric or underscore: {alias}"
        );
        prop_assert!(
            alias.bytes().any(|b| b != b'_'),
            "alias must not be all underscores (falls back to mcp): {alias}"
        );
    }

    #[test]
    fn alias_for_is_idempotent_on_its_own_output(target in ".*") {
        let once = alias_for(&target);
        let twice = alias_for(&once);
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn alias_for_depends_only_on_last_slash_or_colon_segment(
        prefix in "[a-zA-Z0-9._-]{1,16}",
        sep in prop_oneof![Just('/'), Just(':')],
        leaf in "[a-zA-Z0-9]{1,16}",
    ) {
        let full = format!("{prefix}{sep}{leaf}");
        prop_assert_eq!(alias_for(&full), alias_for(&leaf));
    }

    #[test]
    fn max_age_contract_serves_iff_confirmed_and_age_within_bound(
        max_age in 0u64..100_000,
        confirmed_at in 0u64..1_000_000,
        delta in 0u64..200_000,
        checkpoint in 0u64..1_000,
    ) {
        let contract = FreshnessContract::max_age(max_age);
        prop_assert!(contract.is_fail_closed());
        prop_assert_eq!(contract.max_age_secs(), Some(max_age));

        let view = rel_frontier("revocations", checkpoint);
        let pos = PolicyPosition::confirmed(view, confirmed_at);
        let now = confirmed_at.saturating_add(delta);
        let decision = decide("vault", &contract, &pos, now);

        if delta <= max_age {
            prop_assert!(decision.is_served());
            if let FreshnessDecision::Serve(read_pos) = decision {
                prop_assert_eq!(read_pos.age_secs, Some(delta));
                prop_assert_eq!(read_pos.confirmed_at, Some(confirmed_at));
                prop_assert_eq!(read_pos.contract, contract.label());
            }
        } else {
            prop_assert!(decision.is_refused());
            prop_assert_eq!(
                decision.refusal(),
                Some(&FreshnessRefusal::Stale {
                    age_secs: delta,
                    max_age_secs: max_age,
                })
            );
            if let Some(refusal) = decision.refusal() {
                prop_assert!(refusal.is_temporal());
                prop_assert!(!refusal.is_frontier_mismatch());
                prop_assert_eq!(refusal.code(), "policy_view_stale");
            }
        }
    }

    #[test]
    fn max_age_refuses_future_confirmations_and_unconfirmed_views(
        max_age in 0u64..10_000,
        now in 0u64..1_000_000,
        skew in 1u64..10_000,
    ) {
        let contract = FreshnessContract::max_age(max_age);
        let view = rel_frontier("revocations", 1);

        let unconfirmed = PolicyPosition::unconfirmed(view.clone());
        let d_unconf = decide("vault", &contract, &unconfirmed, now);
        prop_assert_eq!(d_unconf.refusal(), Some(&FreshnessRefusal::NeverConfirmed));

        let future_at = now.saturating_add(skew);
        if future_at > now {
            let future_pos = PolicyPosition::confirmed(view, future_at);
            let d_future = decide("vault", &contract, &future_pos, now);
            prop_assert_eq!(
                d_future.refusal(),
                Some(&FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at: future_at,
                    now,
                })
            );
        }
    }

    #[test]
    fn stricter_of_is_commutative_and_takes_min_age_and_max_checkpoint(
        age_a in 1u64..10_000,
        age_b in 1u64..10_000,
        cp_a in 0u64..10_000,
        cp_b in 0u64..10_000,
    ) {
        let a = FreshnessContract::max_age(age_a).with_required(rel_frontier("rev", cp_a));
        let b = FreshnessContract::max_age(age_b).with_required(rel_frontier("rev", cp_b));
        let ab = a.stricter_of(&b);
        let ba = b.stricter_of(&a);
        prop_assert_eq!(ab.as_ref().ok(), ba.as_ref().ok());
        if let Ok(joined) = ab {
            prop_assert_eq!(joined.max_age_secs(), Some(age_a.min(age_b)));
            prop_assert_eq!(joined.required(), Some(&rel_frontier("rev", cp_a.max(cp_b))));
        } else {
            prop_assert!(false, "compatible relation frontiers must join without conflict");
        }
    }

    #[test]
    fn namespace_contracts_default_to_serve_and_name_and_restore_on_undeclare(
        ns in "[a-z][a-z0-9_-]{0,15}",
        max_age in 1u64..5_000,
    ) {
        let mut reg = NamespaceContracts::new();
        prop_assert!(!reg.is_declared(&ns));
        prop_assert!(!reg.contract_for(&ns).is_fail_closed());

        reg.declare(&ns, FreshnessContract::max_age(max_age));
        prop_assert!(reg.is_declared(&ns));
        prop_assert_eq!(reg.contract_for(&ns).max_age_secs(), Some(max_age));

        let removed = reg.undeclare(&ns);
        prop_assert_eq!(removed.and_then(|c| c.max_age_secs()), Some(max_age));
        prop_assert!(!reg.is_declared(&ns));
        prop_assert!(!reg.contract_for(&ns).is_fail_closed());
    }
}

#[test]
fn gateway_constants_are_distinct_and_non_empty() {
    let tools = [ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL, NAV_TOOL];
    for (i, a) in tools.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &tools[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert!(!PROTOCOL_VERSIONS.is_empty());
    assert!(UPSTREAM_TICK_GAP.as_millis() > 0);
}

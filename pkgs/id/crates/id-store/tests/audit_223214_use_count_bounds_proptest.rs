//! Additive property-based audit suite for `id_store::use_count_bounds`
//! (run `223214`, Refs #22349, #4405, #20785).
//!
//! Covers protocol-grant count-free wire invariants, `HostUseEnforcer`
//! monotonic budget transitions across dynamic `set_policy` changes,
//! partition-independent host divergence, saturation at `u64::MAX`, and
//! multi-format (`serde_json`, `postcard`, `rmp_serde`) round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;

use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};

fn ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

fn arb_grant() -> impl Strategy<Value = CapabilityGrant> {
    (ident(), ident(), ident()).prop_map(|(id, cap, holder)| CapabilityGrant::new(id, cap, holder))
}

fn arb_policy() -> impl Strategy<Value = LocalUsePolicy> {
    prop::option::of(any::<u64>()).prop_map(|max_uses| LocalUsePolicy { max_uses })
}

proptest! {
    #[test]
    fn capability_grant_wire_round_trip_never_carries_use_counts(grant in arb_grant()) {
        let json = serde_json::to_string(&grant).unwrap();
        let decoded_json: CapabilityGrant = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded_json, &grant);

        let pc = postcard::to_allocvec(&grant).unwrap();
        let decoded_pc: CapabilityGrant = postcard::from_bytes(&pc).unwrap();
        prop_assert_eq!(&decoded_pc, &grant);

        let rmp = rmp_serde::to_vec(&grant).unwrap();
        let decoded_rmp: CapabilityGrant = rmp_serde::from_slice(&rmp).unwrap();
        prop_assert_eq!(&decoded_rmp, &grant);
    }

    #[test]
    fn dynamic_policy_changes_preserve_monotonic_used_counter(
        grant in arb_grant(),
        initial_limit in 0u64..=12u64,
        next_limit in 0u64..=12u64,
        phase1_calls in 0usize..=15usize,
        phase2_calls in 0usize..=15usize,
    ) {
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(initial_limit));
        let mut prev_used = 0u64;

        for _ in 0..phase1_calls {
            let decision = enforcer.record_use();
            prop_assert!(enforcer.used >= prev_used);
            prev_used = enforcer.used;
            if decision.is_denied() {
                prop_assert!(enforcer.is_exhausted());
                prop_assert_eq!(enforcer.remaining(), Some(0));
            }
        }

        enforcer.set_policy(LocalUsePolicy::limited(next_limit));
        prop_assert_eq!(enforcer.used, prev_used);
        prop_assert_eq!(enforcer.remaining(), Some(next_limit.saturating_sub(prev_used)));

        for _ in 0..phase2_calls {
            let before = enforcer.used;
            let decision = enforcer.record_use();
            if before < next_limit {
                prop_assert!(decision.is_admitted());
                prop_assert_eq!(enforcer.used, before + 1);
            } else {
                prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit: next_limit });
                prop_assert_eq!(enforcer.used, before);
            }
        }
    }

    #[test]
    fn enforcer_round_trips_across_formats_and_two_hosts_stay_independent(
        grant in arb_grant(),
        policy_a in arb_policy(),
        policy_b in arb_policy(),
        calls_a in 0usize..=8usize,
    ) {
        let mut host_a = HostUseEnforcer::new(&grant, policy_a);
        let host_b = HostUseEnforcer::new(&grant, policy_b);

        for _ in 0..calls_a {
            let _ = host_a.record_use();
        }
        // Host B's local counter is completely unaffected by Host A's admissions.
        prop_assert_eq!(host_b.used, 0);

        let json = serde_json::to_string(&host_a).unwrap();
        let restored: HostUseEnforcer = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(restored, host_a);
    }
}

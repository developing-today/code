//! Cross-module property-based tests for `lease_policy::bridges` and `account_quota`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T06:14:37Z (UTC) / 2026-12-26T00:14:37-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T06:14:37Z|2026-12-26T00:14:37-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_delegation::{
    AgentId, Delegation, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding,
};
use id_caps::lease_policy::bridges::agent_delegation_scope_digest;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_validate_iff_all_fields_nonzero(
        max_worlds in any::<u32>(),
        max_storage_bytes in any::<u64>(),
        max_fuel_per_second in any::<u64>(),
    ) {
        let q = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let valid = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(q.validate().is_ok(), valid);
        prop_assert_eq!(q.fuel_budget().limit_per_second(), max_fuel_per_second);
    }

    #[test]
    fn fuel_rate_budget_conservation_refusal_and_rollover(
        limit in 1u64..=1_000_000,
        a in 0u64..=1_500_000,
        b in 0u64..=1_500_000,
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        prop_assert_eq!(budget.remaining_at(t0), limit);
        prop_assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);

        let mut expected_total = 0u64;
        let mut expected_refusals = 0u64;

        for fuel in [a, b] {
            let admits = budget.would_admit(t0, fuel);
            let res = budget.try_charge(t0, fuel);
            prop_assert_eq!(res.is_ok(), admits);
            match res {
                Ok(()) => {
                    expected_total = expected_total.saturating_add(fuel);
                }
                Err(refusal) => {
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    prop_assert!(refusal.deficit() > 0);
                }
            }
            prop_assert_eq!(
                budget.charged_in_window() + budget.remaining_in_window(),
                limit
            );
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }

        // Stepping forward by a full window resets window capacity without resetting lifetime total.
        let t1 = t0 + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(t1), limit);
        prop_assert_eq!(budget.time_until_rollover(t1), Duration::ZERO);
        prop_assert!(budget.try_charge(t1, limit).is_ok());
        prop_assert_eq!(budget.charged_in_window(), limit);
        prop_assert_eq!(budget.remaining_in_window(), 0);
        prop_assert_eq!(budget.total_charged(), expected_total.saturating_add(limit));
    }

    #[test]
    fn agent_delegation_scope_digest_is_deterministic_and_sensitive_to_world_and_lifetime(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        now in 1_000u64..=10_000_000u64,
        lifetime_a in MIN_LIFETIME_SECS..=(MAX_LIFETIME_SECS - 1),
    ) {
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());

        let role = Role::new(
            "worker",
            WorldScopes::GUEST,
            vec!["w-alpha".to_owned(), "w-beta".to_owned()],
            lifetime_a,
        ).unwrap();
        let binding_a = RoleBinding::bind(&owner, "w-alpha", &role, agent_id).unwrap();
        let binding_b = RoleBinding::bind(&owner, "w-beta", &role, agent_id).unwrap();

        let del_a1 = Delegation::issue(&owner, &binding_a, WorldScopes::JOIN, now, lifetime_a).unwrap();
        let del_a2 = Delegation::issue(&owner, &binding_a, WorldScopes::JOIN, now, lifetime_a + 1).unwrap();
        let del_b1 = Delegation::issue(&owner, &binding_b, WorldScopes::JOIN, now, lifetime_a).unwrap();

        let d1 = agent_delegation_scope_digest(&binding_a, &del_a1);
        let d1_repeat = agent_delegation_scope_digest(&binding_a, &del_a1);
        let d2 = agent_delegation_scope_digest(&binding_a, &del_a2);
        let d3 = agent_delegation_scope_digest(&binding_b, &del_b1);

        prop_assert_eq!(d1, d1_repeat);
        prop_assert_ne!(d1, d2);
        prop_assert_ne!(d1, d3);
    }
}

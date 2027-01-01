//! Property-based tests for `id_caps::world_limits` and `id_caps::cap_profile`.

use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_caps::CATALOG;
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_world_memory_budget_charge_release_invariants(
        limit in 0u64..1_000_000,
        ops in proptest::collection::vec((any::<bool>(), 0u64..500_000), 0..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);

        for (is_charge, amount) in ops {
            let prev_charged = budget.charged_bytes();
            let prev_refusals = budget.refusal_count();
            if is_charge {
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), prev_charged + amount);
                        prop_assert_eq!(budget.refusal_count(), prev_refusals);
                    }
                    Err(refusal) => {
                        prop_assert_eq!(budget.charged_bytes(), prev_charged);
                        prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                        prop_assert_eq!(
                            refusal.deficit_bytes(),
                            prev_charged.saturating_add(amount).saturating_sub(limit)
                        );
                    }
                }
            } else {
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), prev_charged.saturating_sub(amount));
            }

            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.charged_bytes() <= budget.high_water_bytes());
            prop_assert_eq!(
                budget.remaining_bytes(),
                budget.limit_bytes().saturating_sub(budget.charged_bytes())
            );
            prop_assert_eq!(
                budget.is_at_limit(),
                budget.charged_bytes() >= budget.limit_bytes()
            );
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert_eq!(budget.has_refusals(), budget.refusal_count() > 0);
        }
    }

    #[test]
    fn prop_journal_entry_charge_monotonic_and_profile_bounds(
        a in 0usize..10_000_000,
        b in 0usize..10_000_000,
        small_wasm_mem in 0u64..(64 * 1024),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(journal_entry_charge(lo) <= journal_entry_charge(hi));
        prop_assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);

        let default_profile = WorldExecutionProfile::default();
        prop_assert!(default_profile.validate().is_ok());
        prop_assert!(default_profile.resolve(RuntimeLimits::default()).is_ok());

        let zero_fuel = WorldExecutionProfile {
            wasm_fuel: Some(0),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(zero_fuel.validate().is_err());

        let tiny_mem = WorldExecutionProfile {
            wasm_memory_bytes: Some(small_wasm_mem),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(tiny_mem.validate().is_err());
    }

    #[test]
    fn prop_cap_name_and_typed_cap_profile_round_trip(
        idx_a in 0usize..CATALOG.len(),
        idx_b in 0usize..CATALOG.len(),
        unknown_suffix in "[a-z0-9]{1,10}",
    ) {
        let name_a = CATALOG[idx_a];
        let name_b = CATALOG[idx_b];
        if let (Ok(cap_a), Ok(cap_b)) = (CapName::parse(name_a), CapName::parse(name_b)) {
            prop_assert_eq!(cap_a.as_str(), name_a);
            prop_assert_eq!(cap_b.as_str(), name_b);

            let toml = format!(
                "schema_version = 1\nrequired = {{ op = \"all_of\", items = [{{ cap = \"{name_a}\" }}, {{ cap = \"{name_b}\" }}] }}\n"
            );
            let parsed = TypedCapProfile::parse_toml(&toml);
            prop_assert!(parsed.is_ok());
            if let Ok(profile) = parsed {
                let doc = profile.to_doc();
                prop_assert_eq!(TypedCapProfile::from_doc(&doc), Ok(profile.clone()));
                prop_assert!(profile.contains(cap_a));
                prop_assert!(profile.contains(cap_b));
                prop_assert!(profile.is_subset_of(&profile));
                prop_assert!(profile.names_not_in(&profile).is_empty());
                prop_assert!(profile.required_names_not_in(&profile).is_empty());
            }
        }

        let bad_name = format!("nonexistent.cap.{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&bad_name),
            Err(CapProfileError::UnknownCapability { name: bad_name })
        );
    }
}

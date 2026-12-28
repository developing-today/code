//! Cross-module property-based tests for `population_budget` and `governance`
//! (`2026-12-26T21:32:31Z`, Refs #4403, Refs #25105).

use id_caps::governance::GovernanceScopes;
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use proptest::prelude::*;
use std::collections::BTreeMap;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_standing_population_admit_idempotent_and_cap_enforced(
        cap in 0u32..=6,
        member_ids in prop::collection::vec(0u8..12, 0..20),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap("visitor"), Some(cap));

        let mut pop = StandingPopulation::new();
        for id in member_ids {
            let key = format!("k-{id}");
            let already = pop.contains("visitor", &key);
            let before = pop.count("visitor");
            let res = pop.admit(&policy, "visitor", &key);
            if already {
                prop_assert!(res.is_ok());
                prop_assert_eq!(pop.count("visitor"), before);
            } else if before < usize::try_from(cap).unwrap_or(usize::MAX) {
                prop_assert!(res.is_ok());
                prop_assert!(pop.contains("visitor", &key));
                prop_assert_eq!(pop.count("visitor"), before + 1);
            } else {
                prop_assert!(matches!(res, Err(PopulationRefusal::CapReached { .. })), "expected CapReached");
                prop_assert_eq!(pop.count("visitor"), before);
            }
        }

        prop_assert!(pop.count("visitor") <= usize::try_from(cap).unwrap_or(usize::MAX));
        prop_assert_eq!(pop.total_members(), pop.count("visitor"));
        prop_assert!(pop.over_cap(&policy).is_empty());

        let rem = pop.remaining_capacity(&policy, "visitor");
        prop_assert_eq!(rem, Some(usize::try_from(cap).unwrap_or(0).saturating_sub(pop.count("visitor"))));

        // Releasing a held member decreases count by 1; releasing again returns false.
        for id in 0u8..12 {
            let key = format!("k-{id}");
            if pop.contains("visitor", &key) {
                let before = pop.count("visitor");
                prop_assert!(pop.release("visitor", &key));
                prop_assert_eq!(pop.count("visitor"), before - 1);
                prop_assert!(!pop.release("visitor", &key));
            }
        }
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn prop_event_meter_window_alignment_exhaustion_and_pruning(
        limit in 1u32..=8,
        window_secs in 0u64..=120,
        base_now in 0u64..10_000,
    ) {
        let mut policy = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: BTreeMap::from([(
                "worker".to_owned(),
                EventBudget {
                    events: limit,
                    window_secs,
                },
            )]),
        };
        let eff_window = window_secs.max(1);
        let window_start = base_now - (base_now % eff_window);

        let mut meter = EventMeter::new();
        for step in 1..=limit {
            let c = meter.charge(&policy, "worker", window_start);
            prop_assert!(c.is_allowed());
            prop_assert!(!c.is_exhausted());
            prop_assert_eq!(c, Charge::Charged { remaining: limit - step });
        }

        let extra = meter.charge(&policy, "worker", window_start);
        prop_assert!(extra.is_exhausted());
        prop_assert_eq!(meter.remaining(&policy, "worker", window_start), Some(0));
        prop_assert_eq!(meter.exhausted(&policy, window_start).len(), 1);
        prop_assert_eq!(meter.tracked_roles(), 1);

        // Moving to the next aligned window resets remaining and allows pruning.
        let next_window = window_start.saturating_add(eff_window);
        prop_assert_eq!(meter.remaining(&policy, "worker", next_window), Some(limit));
        let pruned = meter.prune_expired(&policy, next_window);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);

        // Unbudgeted role returns Unlimited.
        policy.event_budgets.clear();
        prop_assert_eq!(meter.charge(&policy, "worker", next_window), Charge::Unlimited);
    }

    #[test]
    fn prop_governance_scopes_lattice_and_attenuation_laws(
        raw_a in 0u16..1024,
        raw_b in 0u16..1024,
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let sa = GovernanceScopes::from_bits(raw_a);
        let sb = GovernanceScopes::from_bits(raw_b);
        prop_assert_eq!(sa.is_some(), (raw_a & !all_bits) == 0);
        prop_assert_eq!(sb.is_some(), (raw_b & !all_bits) == 0);

        if let (Some(a), Some(b)) = (sa, sb) {
            prop_assert_eq!(a.bits(), raw_a);
            prop_assert_eq!(a.union(b), b.union(a));
            prop_assert_eq!(a.intersect(b), b.intersect(a));
            prop_assert!(a.union(b).contains(a));
            prop_assert!(a.union(b).contains(b));
            prop_assert!(a.contains(a.intersect(b)));
            prop_assert!(a.implied().contains(a));
            prop_assert_eq!(a.implied().implied(), a.implied());

            // Attenuation succeeds iff `a.implied()` covers `b`.
            let att = a.attenuate(b);
            prop_assert_eq!(att.is_some(), a.implied().contains(b));
            if let Some(narrowed) = att {
                prop_assert!(a.implied().contains(narrowed));
            }
        }

        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert!(GovernanceScopes::MODERATION.is_moderator());
        prop_assert!(GovernanceScopes::SUCCEED.is_successor());
        prop_assert_eq!(GovernanceScopes::from_role("nonexistent_role"), None);
    }
}

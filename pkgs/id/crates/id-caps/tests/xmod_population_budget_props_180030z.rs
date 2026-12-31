//! Property-based tests for [`id_caps::population_budget`]
//! (Refs #22394, Refs #10052).
//!
//! Verifies standing-population caps, reconnect idempotence, release/re-admit
//! accounting, non-evicting `over_cap` reporting, fixed-window aligned
//! [`EventMeter`] charging/reset/pruning, [`PopulationPolicy::validate`]
//! boundary checks, and JSON round-trip / `deny_unknown_fields` invariants.

use std::collections::BTreeMap;

use id_caps::agent_majority::starter_visitor_role;
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, ExhaustionNotice, MAX_WINDOW_SECS, PolicyError,
    PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::MAX_NAME_BYTES;
use proptest::prelude::*;

fn starter_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new("world");
    registry.install_starters("owner", 1_800_000_000);
    let _ = registry.upsert(starter_visitor_role(), "owner", 1_800_000_000);
    registry
}

fn policy_with(role: &str, cap: Option<u32>, budget: Option<EventBudget>) -> PopulationPolicy {
    let mut population_caps = BTreeMap::new();
    let mut event_budgets = BTreeMap::new();
    if let Some(c) = cap {
        population_caps.insert(role.to_owned(), c);
    }
    if let Some(b) = budget {
        event_budgets.insert(role.to_owned(), b);
    }
    PopulationPolicy {
        population_caps,
        event_budgets,
    }
}

proptest! {
    #[test]
    fn standing_population_enforces_cap_reconnect_idempotence_and_release(
        cap in 0u32..=10u32,
        keys in prop::collection::btree_set("[a-z0-9]{1,8}", 1..=16),
    ) {
        let pol = policy_with("visitor", Some(cap), None);
        let mut pop = StandingPopulation::new();
        let cap_usize = usize::try_from(cap).unwrap_or(usize::MAX);
        let mut admitted: Vec<String> = Vec::new();

        for key in &keys {
            let res = pop.admit(&pol, "visitor", key);
            if admitted.len() < cap_usize {
                prop_assert_eq!(res, Ok(()));
                admitted.push(key.clone());
                prop_assert!(pop.contains("visitor", key));
                // Reconnect must never consume another slot.
                prop_assert_eq!(pop.admit(&pol, "visitor", key), Ok(()));
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "visitor".to_owned(),
                        cap,
                    })
                );
                prop_assert!(!pop.contains("visitor", key));
            }
            prop_assert_eq!(pop.count("visitor"), admitted.len());
            prop_assert_eq!(pop.total_members(), admitted.len());
            prop_assert_eq!(
                pop.remaining_capacity(&pol, "visitor"),
                Some(cap_usize.saturating_sub(admitted.len()))
            );
        }

        for key in &admitted {
            prop_assert!(pop.release("visitor", key));
            prop_assert!(!pop.release("visitor", key));
            prop_assert!(!pop.contains("visitor", key));
        }
        prop_assert_eq!(pop.count("visitor"), 0);
        prop_assert_eq!(pop.role_count(), 0);
        prop_assert_eq!(pop.total_members(), 0);
    }

    #[test]
    fn lowering_cap_reports_over_cap_without_eviction(
        initial_count in 1usize..=12usize,
        new_cap in 0u32..=15u32,
    ) {
        let open = PopulationPolicy::default();
        let mut pop = StandingPopulation::new();
        for idx in 0..initial_count {
            let key = format!("member-{idx}");
            prop_assert_eq!(pop.admit(&open, "visitor", &key), Ok(()));
        }

        let lowered = policy_with("visitor", Some(new_cap), None);
        let new_cap_usize = usize::try_from(new_cap).unwrap_or(usize::MAX);
        let over = pop.over_cap(&lowered);

        if initial_count > new_cap_usize {
            prop_assert_eq!(over, vec![("visitor".to_owned(), initial_count, new_cap)]);
        } else {
            prop_assert!(over.is_empty());
        }
        prop_assert_eq!(pop.count("visitor"), initial_count);
        prop_assert_eq!(
            pop.remaining_capacity(&lowered, "visitor"),
            Some(new_cap_usize.saturating_sub(initial_count))
        );

        let extra_res = pop.admit(&lowered, "visitor", "newcomer");
        if initial_count >= new_cap_usize {
            prop_assert_eq!(
                extra_res,
                Err(PopulationRefusal::CapReached {
                    role: "visitor".to_owned(),
                    cap: new_cap,
                })
            );
        } else {
            prop_assert_eq!(extra_res, Ok(()));
        }
    }

    #[test]
    fn event_meter_charges_exact_budget_and_resets_at_window_boundary(
        events in 0u32..=10u32,
        window_secs in 1u64..=MAX_WINDOW_SECS,
        window_idx in 0u64..=10_000u64,
        offset_frac in 0u64..=1_000u64,
    ) {
        let start = window_idx.saturating_mul(window_secs);
        let offset = offset_frac % window_secs;
        let now_secs = start.saturating_add(offset);
        let resets_at = start.saturating_add(window_secs);

        let pol = policy_with(
            "visitor",
            None,
            Some(EventBudget {
                events,
                window_secs,
            }),
        );
        let mut meter = EventMeter::new();
        prop_assert_eq!(meter.remaining(&pol, "visitor", now_secs), Some(events));

        for step in 0..events {
            let charge = meter.charge(&pol, "visitor", now_secs);
            let expected_remaining = events - 1 - step;
            prop_assert!(charge.is_allowed());
            prop_assert!(!charge.is_exhausted());
            prop_assert_eq!(
                charge,
                Charge::Charged {
                    remaining: expected_remaining,
                }
            );
            prop_assert_eq!(
                meter.remaining(&pol, "visitor", now_secs),
                Some(expected_remaining)
            );
        }

        let expected_notice = ExhaustionNotice {
            role: "visitor".to_owned(),
            used: events,
            limit: events,
            resets_at_secs: resets_at,
        };
        let overflow = meter.charge(&pol, "visitor", now_secs);
        prop_assert!(!overflow.is_allowed());
        prop_assert!(overflow.is_exhausted());
        prop_assert_eq!(overflow, Charge::Exhausted(expected_notice.clone()));
        prop_assert_eq!(meter.exhausted(&pol, now_secs), vec![expected_notice]);
        prop_assert_eq!(meter.tracked_roles(), 1);
        prop_assert_eq!(meter.prune_expired(&pol, now_secs), 0);

        // At resets_at, the aligned window advances and counter resets/prunes cleanly.
        prop_assert!(meter.exhausted(&pol, resets_at).is_empty());
        prop_assert_eq!(meter.remaining(&pol, "visitor", resets_at), Some(events));
        prop_assert_eq!(meter.prune_expired(&pol, resets_at), 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn unlimited_roles_never_allocate_meter_state(
        role in "[a-z0-9_-]{1,16}",
        now_secs in any::<u64>(),
    ) {
        let pol = PopulationPolicy::default();
        prop_assert!(pol.is_unlimited());
        let mut meter = EventMeter::new();
        prop_assert_eq!(meter.charge(&pol, &role, now_secs), Charge::Unlimited);
        prop_assert_eq!(meter.remaining(&pol, &role, now_secs), None);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn policy_validate_enforces_window_and_role_bounds(
        valid_window in 1u64..=MAX_WINDOW_SECS,
        too_long_delta in 1u64..=100_000u64,
        events in any::<u32>(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let reg = starter_registry();

        let ok_pol = policy_with(
            "visitor",
            Some(5),
            Some(EventBudget {
                events,
                window_secs: valid_window,
            }),
        );
        prop_assert_eq!(ok_pol.validate(&reg), Ok(()));

        let zero_win = policy_with(
            "visitor",
            None,
            Some(EventBudget {
                events,
                window_secs: 0,
            }),
        );
        prop_assert_eq!(
            zero_win.validate(&reg),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );

        let long_win = policy_with(
            "visitor",
            None,
            Some(EventBudget {
                events,
                window_secs: MAX_WINDOW_SECS.saturating_add(too_long_delta),
            }),
        );
        prop_assert_eq!(
            long_win.validate(&reg),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );

        let unknown_role = format!("xmod_unknown_{unknown_suffix}");
        let unknown_pol = policy_with(&unknown_role, Some(1), None);
        prop_assert_eq!(
            unknown_pol.validate(&reg),
            Err(PolicyError::UnknownRole(unknown_role))
        );

        let overlong_role = "a".repeat(MAX_NAME_BYTES + 1);
        let bad_name_pol = policy_with(&overlong_role, Some(1), None);
        prop_assert_eq!(bad_name_pol.validate(&reg), Err(PolicyError::BadRoleName));
    }

    #[test]
    fn policy_and_notice_json_roundtrip_and_reject_unknown_fields(
        cap in any::<u32>(),
        events in any::<u32>(),
        window_secs in 1u64..=MAX_WINDOW_SECS,
        resets_at_secs in any::<u64>(),
    ) {
        let pol = policy_with(
            "visitor",
            Some(cap),
            Some(EventBudget {
                events,
                window_secs,
            }),
        );
        if let Ok(mut val) = serde_json::to_value(&pol) {
            let decoded: Result<PopulationPolicy, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(pol));
            if let Some(obj) = val.as_object_mut() {
                obj.insert("unexpected_field".to_owned(), serde_json::Value::Bool(true));
                let bad: Result<PopulationPolicy, _> = serde_json::from_value(val);
                prop_assert!(bad.is_err());
            }
        } else {
            prop_assert!(false, "PopulationPolicy JSON serialization failed");
        }

        let notice = ExhaustionNotice {
            role: "visitor".to_owned(),
            used: events,
            limit: events,
            resets_at_secs,
        };
        if let Ok(mut val) = serde_json::to_value(&notice) {
            let decoded: Result<ExhaustionNotice, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(notice));
            if let Some(obj) = val.as_object_mut() {
                obj.insert("extra_key".to_owned(), serde_json::Value::Bool(true));
                let bad: Result<ExhaustionNotice, _> = serde_json::from_value(val);
                prop_assert!(bad.is_err());
            }
        } else {
            prop_assert!(false, "ExhaustionNotice JSON serialization failed");
        }
    }
}

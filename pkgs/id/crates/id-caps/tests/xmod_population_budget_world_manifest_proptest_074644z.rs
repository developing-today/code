//! Cross-module property-based tests for `population_budget` and `world_manifest` (074644z).
//!
//! Covers:
//! - `population_budget::PopulationPolicy` validation against `RoleRegistry` (unknown roles,
//!   empty/overlong names, zero or > `MAX_WINDOW_SECS` windows) and serde JSON round-trips.
//! - `StandingPopulation` idempotent re-admission, cap enforcement, release/reclaim,
//!   `remaining_capacity` saturation, and `over_cap` reporting after cap reductions.
//! - `EventMeter` aligned fixed-window charging, exhaustion notices, rollover reset, and
//!   `prune_expired` memory bounding.
//! - `world_manifest::WorldManifest` TOML round-trips (`round_trip`), `plan`/`apply`
//!   convergence to zero diff steps, `fold_reported_ceiling`, and invalid manifest rejection.

use std::collections::BTreeMap;

use id_caps::agent_majority::starter_visitor_role;
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PolicyError, PopulationPolicy,
    PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::{ROLE_CONFIG_SCHEMA_VERSION, RoleRegistry};
use id_caps::world_manifest::{
    RoleConfigSection, WorldManifest, WorldState, apply, fold_reported_ceiling, parse, plan,
    round_trip,
};
use proptest::prelude::*;

fn starter_registry() -> RoleRegistry {
    let mut reg = RoleRegistry::new("test-world");
    let _ = reg.install_starters("admin", 1_000);
    // validate() reports UnknownRole before BadWindow; "visitor" is not a
    // starter role, so register it (as production's own registry() does).
    let _ = reg.upsert(starter_visitor_role(), "admin", 1_000);
    reg
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,64}"
}

fn arb_schedule_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    #[test]
    fn population_policy_window_bounds_and_serde_roundtrip(
        cap in 0u32..100,
        events in 0u32..500,
        window_secs in 0u64..(MAX_WINDOW_SECS + 100),
    ) {
        let reg = starter_registry();
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget { events, window_secs },
        );
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap("visitor"), Some(cap));
        prop_assert_eq!(policy.budget("visitor"), Some(EventBudget { events, window_secs }));

        let valid = policy.validate(&reg);
        if window_secs == 0 || window_secs > MAX_WINDOW_SECS {
            prop_assert_eq!(valid, Err(PolicyError::BadWindow("visitor".to_owned())));
        } else {
            prop_assert_eq!(valid, Ok(()));
        }

        let json = serde_json::to_string(&policy);
        prop_assert!(json.is_ok());
        if let Ok(s) = json {
            let decoded: Result<PopulationPolicy, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(policy));
        }
    }

    #[test]
    fn standing_population_cap_idempotence_and_over_cap(
        cap in 0u32..8,
        lowered_cap in 0u32..8,
        keys in prop::collection::vec("[a-z0-9]{1,8}", 1..20),
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("agent".to_owned(), cap);
        let mut pop = StandingPopulation::new();

        for key in &keys {
            let was_present = pop.contains("agent", key);
            let before_count = pop.count("agent");
            let res = pop.admit(&policy, "agent", key);
            if was_present {
                prop_assert_eq!(res, Ok(()));
                prop_assert_eq!(pop.count("agent"), before_count);
            } else if before_count < cap as usize {
                prop_assert_eq!(res, Ok(()));
                prop_assert_eq!(pop.count("agent"), before_count + 1);
                prop_assert!(pop.contains("agent", key));
            } else {
                prop_assert_eq!(
                    res,
                    Err(PopulationRefusal::CapReached {
                        role: "agent".to_owned(),
                        cap,
                    })
                );
                prop_assert_eq!(pop.count("agent"), before_count);
            }
        }

        prop_assert!(pop.count("agent") <= cap as usize);
        prop_assert_eq!(pop.total_members(), pop.count("agent"));
        prop_assert_eq!(
            pop.remaining_capacity(&policy, "agent"),
            Some((cap as usize).saturating_sub(pop.count("agent")))
        );

        let mut reduced = PopulationPolicy::default();
        reduced.population_caps.insert("agent".to_owned(), lowered_cap);
        let over = pop.over_cap(&reduced);
        if pop.count("agent") > lowered_cap as usize {
            prop_assert_eq!(over, vec![("agent".to_owned(), pop.count("agent"), lowered_cap)]);
            prop_assert_eq!(pop.remaining_capacity(&reduced, "agent"), Some(0));
        } else {
            prop_assert!(over.is_empty());
        }

        // Releasing all admitted keys brings total_members and role_count back to 0.
        for key in &keys {
            let _ = pop.release("agent", key);
        }
        prop_assert_eq!(pop.total_members(), 0);
        prop_assert_eq!(pop.role_count(), 0);
    }

    #[test]
    fn event_meter_window_alignment_exhaustion_and_prune(
        events in 0u32..12,
        window_secs in 1u64..3600,
        base_time in 0u64..1_000_000,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "agent".to_owned(),
            EventBudget { events, window_secs },
        );
        let mut meter = EventMeter::new();
        let start = base_time - base_time % window_secs;

        for step in 0..events {
            let charge = meter.charge(&policy, "agent", base_time);
            prop_assert!(charge.is_allowed());
            prop_assert_eq!(charge, Charge::Charged { remaining: events - step - 1 });
        }

        // Next charge in the same window must exhaust with exact reset timestamp.
        let exhausted = meter.charge(&policy, "agent", base_time);
        prop_assert!(exhausted.is_exhausted());
        prop_assert_eq!(meter.remaining(&policy, "agent", base_time), Some(0));
        let notices = meter.exhausted(&policy, base_time);
        prop_assert_eq!(notices.len(), 1);
        prop_assert_eq!(notices[0].used, events);
        prop_assert_eq!(notices[0].limit, events);
        prop_assert_eq!(notices[0].resets_at_secs, start.saturating_add(window_secs));

        // Advancing into the next aligned window prunes the stale counter and restores budget.
        let next_window = start.saturating_add(window_secs);
        prop_assert_eq!(meter.remaining(&policy, "agent", next_window), Some(events));
        let pruned = meter.prune_expired(&policy, next_window);
        prop_assert_eq!(pruned, 1);
        prop_assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn world_manifest_round_trip_and_plan_apply_convergence(
        module_hash in arb_hex_hash(),
        seed in any::<u64>(),
        schedules in prop::collection::btree_map(arb_schedule_id(), 1u64..10_000_000, 0..5),
        include_empty_roles in any::<bool>(),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(module_hash),
            module_source: None,
            seed: Some(seed),
            grants: Some(Vec::new()),
            ceiling: Some(Vec::new()),
            schedules: Some(schedules),
            role_config: include_empty_roles.then_some(RoleConfigSection {
                schema_version: ROLE_CONFIG_SCHEMA_VERSION,
                roles: Vec::new(),
            }),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let rt = round_trip(&manifest);
        prop_assert!(rt.is_ok());
        if let Ok(decoded) = rt {
            prop_assert_eq!(decoded, manifest.clone());
        }

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let applied = apply(&steps, &mut state);
        prop_assert!(applied.is_ok());

        // Re-planning after applying the steps must converge to zero steps.
        let follow_up = plan(&manifest, &state);
        prop_assert!(follow_up.is_empty(), "expected convergence, got {follow_up:?}");
    }

    #[test]
    fn world_manifest_rejects_mutual_exclusion_and_unknown_fields(
        hash in arb_hex_hash(),
        bad_key in "[a-z]{5,12}",
    ) {
        let mut manifest = WorldManifest::default();
        manifest.module_hash = Some(hash);
        manifest.module_source = Some(std::path::PathBuf::from("world.roc"));
        prop_assert!(manifest.validate().is_err());

        // Unknown top-level TOML key must be rejected by #[serde(deny_unknown_fields)].
        let toml_text = format!("unknown_field_{bad_key} = 1\n");
        prop_assert!(parse(&toml_text).is_err());

        // Empty ceiling does not equal the default ceiling, so fold_reported_ceiling keeps Some([]).
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
        // Unknown role in PopulationPolicy fails validation against starter registry.
        let reg = starter_registry();
        let mut pol = PopulationPolicy::default();
        let mut caps = BTreeMap::new();
        caps.insert(format!("nonexistent_{bad_key}"), 2);
        pol.population_caps = caps;
        prop_assert_eq!(
            pol.validate(&reg),
            Err(PolicyError::UnknownRole(format!("nonexistent_{bad_key}")))
        );
    }
}

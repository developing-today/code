#![allow(missing_docs)]

use id_caps::agent_majority::starter_visitor_role;
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, ExhaustionNotice, MAX_WINDOW_SECS, PolicyError,
    PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;

fn sample_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new("scale-world");
    registry.install_starters("owner", 1_800_000_000);
    let _ = registry.upsert(starter_visitor_role(), "owner", 1_800_000_000);
    registry
}

fn visitor_policy(cap: Option<u32>, budget: Option<(u32, u64)>) -> PopulationPolicy {
    let mut policy = PopulationPolicy::default();
    if let Some(limit) = cap {
        policy.population_caps.insert("visitor".to_owned(), limit);
    }
    if let Some((events, window_secs)) = budget {
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );
    }
    policy
}

#[test]
fn policy_validation_enforces_registry_membership_and_window_bounds() {
    let registry = sample_registry();
    let default_policy = PopulationPolicy::default();
    assert!(default_policy.is_unlimited());
    assert_eq!(default_policy.validate(&registry), Ok(()));

    let valid = visitor_policy(Some(10), Some((100, MAX_WINDOW_SECS)));
    assert!(!valid.is_unlimited());
    assert_eq!(valid.cap("visitor"), Some(10));
    assert_eq!(
        valid.budget("visitor"),
        Some(EventBudget {
            events: 100,
            window_secs: MAX_WINDOW_SECS,
        })
    );
    assert_eq!(valid.validate(&registry), Ok(()));

    assert_eq!(
        visitor_policy(None, Some((10, 0))).validate(&registry),
        Err(PolicyError::BadWindow("visitor".to_owned()))
    );
    assert_eq!(
        visitor_policy(None, Some((10, MAX_WINDOW_SECS + 1))).validate(&registry),
        Err(PolicyError::BadWindow("visitor".to_owned()))
    );

    let mut unknown = PopulationPolicy::default();
    unknown.population_caps.insert("phantom".to_owned(), 4);
    assert_eq!(
        unknown.validate(&registry),
        Err(PolicyError::UnknownRole("phantom".to_owned()))
    );
}

#[test]
fn standing_population_cap_reconnect_release_and_over_cap_tracking() -> Result<(), PopulationRefusal>
{
    let policy = visitor_policy(Some(2), None);
    let mut pop = StandingPopulation::new();
    assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(2));
    assert_eq!(pop.remaining_capacity(&policy, "unbounded"), None);

    pop.admit(&policy, "visitor", "agent-1")?;
    pop.admit(&policy, "visitor", "agent-2")?;
    // Reconnecting an existing member is idempotent even at cap.
    pop.admit(&policy, "visitor", "agent-1")?;
    assert_eq!(pop.count("visitor"), 2);
    assert_eq!(pop.total_members(), 2);
    assert_eq!(pop.role_count(), 1);
    assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(0));

    assert_eq!(
        pop.admit(&policy, "visitor", "agent-3"),
        Err(PopulationRefusal::CapReached {
            role: "visitor".to_owned(),
            cap: 2,
        })
    );

    // Lowering cap reports over-cap without evicting standing members.
    let tighter = visitor_policy(Some(1), None);
    assert_eq!(pop.over_cap(&tighter), vec![("visitor".to_owned(), 2, 1)]);
    assert_eq!(pop.remaining_capacity(&tighter, "visitor"), Some(0));

    assert!(pop.release("visitor", "agent-1"));
    assert!(!pop.contains("visitor", "agent-1"));
    assert_eq!(pop.over_cap(&tighter), Vec::new());
    assert!(pop.release("visitor", "agent-2"));
    assert_eq!(pop.role_count(), 0);
    Ok(())
}

#[test]
fn event_meter_fixed_window_exhaustion_reset_and_memory_pruning() {
    let policy = visitor_policy(None, Some((2, 60)));
    let mut meter = EventMeter::new();

    assert_eq!(meter.charge(&policy, "unbounded", 10), Charge::Unlimited);
    assert_eq!(meter.tracked_roles(), 0);

    let first = meter.charge(&policy, "visitor", 125);
    assert!(first.is_allowed());
    assert!(!first.is_exhausted());
    assert_eq!(first, Charge::Charged { remaining: 1 });
    assert_eq!(meter.remaining(&policy, "visitor", 130), Some(1));

    assert_eq!(
        meter.charge(&policy, "visitor", 140),
        Charge::Charged { remaining: 0 }
    );
    let notice = ExhaustionNotice {
        role: "visitor".to_owned(),
        used: 2,
        limit: 2,
        resets_at_secs: 180,
    };
    let third = meter.charge(&policy, "visitor", 179);
    assert!(third.is_exhausted());
    assert_eq!(third, Charge::Exhausted(notice.clone()));
    assert_eq!(meter.exhausted(&policy, 179), vec![notice]);

    // Advancing to next aligned window resets remaining and allows pruning stale state.
    assert_eq!(meter.remaining(&policy, "visitor", 180), Some(2));
    assert_eq!(meter.exhausted(&policy, 180), Vec::new());
    assert_eq!(meter.prune_expired(&policy, 180), 1);
    assert_eq!(meter.tracked_roles(), 0);
}

//! Contract tests pinning `id_caps::population_budget` (#22394) against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, where `population_budget`
//! currently has zero specification mentions.

use id_caps::agent_majority::starter_visitor_role;
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, ExhaustionNotice, MAX_WINDOW_SECS, PolicyError,
    PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::MAX_NAME_BYTES;

fn sample_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new("world");
    registry.install_starters("owner", 1_800_000_000);
    let _ = registry.upsert(starter_visitor_role(), "owner", 1_800_000_000);
    registry
}

fn visitor_policy(cap: Option<u32>, budget: Option<(u32, u64)>) -> PopulationPolicy {
    let mut policy = PopulationPolicy::default();
    if let Some(cap) = cap {
        policy.population_caps.insert(String::from("visitor"), cap);
    }
    if let Some((events, window_secs)) = budget {
        policy.event_budgets.insert(
            String::from("visitor"),
            EventBudget {
                events,
                window_secs,
            },
        );
    }
    policy
}

#[test]
fn policy_constants_validation_and_error_display() {
    assert_eq!(MAX_WINDOW_SECS, 7 * 24 * 60 * 60);

    let registry = sample_registry();
    let default_policy = PopulationPolicy::default();
    assert!(default_policy.is_unlimited());
    assert_eq!(default_policy.cap("visitor"), None);
    assert_eq!(default_policy.budget("visitor"), None);
    assert_eq!(default_policy.validate(&registry), Ok(()));

    let valid = visitor_policy(Some(4), Some((10, MAX_WINDOW_SECS)));
    assert!(!valid.is_unlimited());
    assert_eq!(valid.cap("visitor"), Some(4));
    assert_eq!(
        valid.budget("visitor"),
        Some(EventBudget {
            events: 10,
            window_secs: MAX_WINDOW_SECS,
        })
    );
    assert_eq!(valid.validate(&registry), Ok(()));

    let zero_window = visitor_policy(None, Some((5, 0)));
    assert_eq!(
        zero_window.validate(&registry),
        Err(PolicyError::BadWindow(String::from("visitor")))
    );

    let over_window = visitor_policy(None, Some((5, MAX_WINDOW_SECS + 1)));
    assert_eq!(
        over_window.validate(&registry),
        Err(PolicyError::BadWindow(String::from("visitor")))
    );

    let mut unknown = PopulationPolicy::default();
    unknown
        .population_caps
        .insert(String::from("unregistered"), 2);
    assert_eq!(
        unknown.validate(&registry),
        Err(PolicyError::UnknownRole(String::from("unregistered")))
    );

    let mut empty_name = PopulationPolicy::default();
    empty_name.population_caps.insert(String::new(), 1);
    assert_eq!(
        empty_name.validate(&registry),
        Err(PolicyError::BadRoleName)
    );

    let mut too_long = PopulationPolicy::default();
    too_long
        .population_caps
        .insert("x".repeat(MAX_NAME_BYTES + 1), 1);
    assert_eq!(too_long.validate(&registry), Err(PolicyError::BadRoleName));

    assert_eq!(
        format!("{}", PolicyError::BadRoleName),
        "role name is empty or too long"
    );
    assert_eq!(
        format!("{}", PolicyError::UnknownRole(String::from("ghost"))),
        "role `ghost` is not in the world's registry"
    );
}

#[test]
fn standing_population_enforces_caps_reconnects_releases_and_over_cap()
-> Result<(), PopulationRefusal> {
    let policy = visitor_policy(Some(2), None);
    let mut pop = StandingPopulation::new();

    assert_eq!(pop.total_members(), 0);
    assert_eq!(pop.role_count(), 0);
    assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(2));
    assert_eq!(pop.remaining_capacity(&policy, "agent"), None);

    pop.admit(&policy, "visitor", "k1")?;
    pop.admit(&policy, "visitor", "k2")?;
    // Reconnect is idempotent and does not consume an extra slot.
    pop.admit(&policy, "visitor", "k1")?;

    assert!(pop.contains("visitor", "k1"));
    assert!(!pop.contains("visitor", "k3"));
    assert_eq!(pop.count("visitor"), 2);
    assert_eq!(pop.total_members(), 2);
    assert_eq!(pop.role_count(), 1);
    assert_eq!(pop.remaining_capacity(&policy, "visitor"), Some(0));

    let refused = pop.admit(&policy, "visitor", "k3");
    assert_eq!(
        refused,
        Err(PopulationRefusal::CapReached {
            role: String::from("visitor"),
            cap: 2,
        })
    );
    assert_eq!(
        format!(
            "{}",
            PopulationRefusal::CapReached {
                role: String::from("visitor"),
                cap: 2,
            }
        ),
        "role `visitor` is at its population cap of 2"
    );

    // Lowering the cap reports over_cap without evicting standing members.
    let lowered = visitor_policy(Some(1), None);
    assert_eq!(
        pop.over_cap(&lowered),
        vec![(String::from("visitor"), 2, 1)]
    );
    assert_eq!(pop.remaining_capacity(&lowered, "visitor"), Some(0));
    assert!(pop.admit(&lowered, "visitor", "k3").is_err());

    // Releasing removes members and cleans up empty role buckets.
    assert!(pop.release("visitor", "k1"));
    assert!(!pop.release("visitor", "k1"));
    assert!(pop.release("visitor", "k2"));
    assert_eq!(pop.count("visitor"), 0);
    assert_eq!(pop.role_count(), 0);

    // Zero cap closes the role entirely.
    let closed = visitor_policy(Some(0), None);
    assert!(pop.admit(&closed, "visitor", "k1").is_err());
    Ok(())
}

#[test]
fn event_meter_charges_aligned_windows_exhausts_and_prunes() {
    let policy = visitor_policy(None, Some((2, 60)));
    let mut meter = EventMeter::new();

    assert_eq!(meter.charge(&policy, "agent", 100), Charge::Unlimited);
    assert_eq!(meter.tracked_roles(), 0);
    assert_eq!(meter.remaining(&policy, "agent", 100), None);
    assert_eq!(meter.remaining(&policy, "visitor", 125), Some(2));

    let first = meter.charge(&policy, "visitor", 125);
    assert_eq!(first, Charge::Charged { remaining: 1 });
    assert!(first.is_allowed());
    assert!(!first.is_exhausted());

    let second = meter.charge(&policy, "visitor", 130);
    assert_eq!(second, Charge::Charged { remaining: 0 });
    assert_eq!(meter.remaining(&policy, "visitor", 150), Some(0));

    let expected_notice = ExhaustionNotice {
        role: String::from("visitor"),
        used: 2,
        limit: 2,
        resets_at_secs: 180,
    };
    let third = meter.charge(&policy, "visitor", 179);
    assert_eq!(third, Charge::Exhausted(expected_notice.clone()));
    assert!(!third.is_allowed());
    assert!(third.is_exhausted());
    assert_eq!(meter.exhausted(&policy, 150), vec![expected_notice]);
    assert_eq!(meter.prune_expired(&policy, 179), 0);
    assert_eq!(meter.tracked_roles(), 1);

    // Aligned window boundary at 180 resets remaining capacity and allows pruning.
    assert_eq!(meter.remaining(&policy, "visitor", 180), Some(2));
    assert_eq!(meter.exhausted(&policy, 180), Vec::new());
    assert_eq!(meter.prune_expired(&policy, 180), 1);
    assert_eq!(meter.tracked_roles(), 0);

    // Removing the role's budget also prunes its retained counter.
    assert!(meter.charge(&policy, "visitor", 181).is_allowed());
    assert_eq!(meter.tracked_roles(), 1);
    assert_eq!(meter.prune_expired(&PopulationPolicy::default(), 182), 1);
    assert_eq!(meter.tracked_roles(), 0);
}

#[test]
fn policy_charge_and_refusal_json_wire_contract() -> Result<(), serde_json::Error> {
    let policy = visitor_policy(Some(3), Some((10, 60)));
    let encoded = serde_json::to_value(&policy)?;
    assert_eq!(
        encoded,
        serde_json::json!({
            "population_caps": { "visitor": 3 },
            "event_budgets": { "visitor": { "events": 10, "window_secs": 60 } }
        })
    );
    let decoded: PopulationPolicy = serde_json::from_value(encoded)?;
    assert_eq!(decoded, policy);

    assert_eq!(
        serde_json::to_value(PopulationPolicy::default())?,
        serde_json::json!({})
    );

    // deny_unknown_fields rejects unexpected keys on Policy and EventBudget.
    let bad_policy: Result<PopulationPolicy, _> =
        serde_json::from_value(serde_json::json!({ "unexpected": true }));
    assert!(bad_policy.is_err());

    let bad_budget: Result<EventBudget, _> = serde_json::from_value(serde_json::json!({
        "events": 10,
        "window_secs": 60,
        "extra": 1
    }));
    assert!(bad_budget.is_err());

    let unlimited = serde_json::to_value(Charge::Unlimited)?;
    assert_eq!(unlimited, serde_json::json!({ "charge": "unlimited" }));

    let charged = serde_json::to_value(Charge::Charged { remaining: 4 })?;
    assert_eq!(
        charged,
        serde_json::json!({ "charge": "charged", "remaining": 4 })
    );

    let exhausted = Charge::Exhausted(ExhaustionNotice {
        role: String::from("visitor"),
        used: 2,
        limit: 2,
        resets_at_secs: 180,
    });
    let exhausted_json = serde_json::to_value(&exhausted)?;
    assert_eq!(exhausted_json["charge"], "exhausted");
    assert_eq!(serde_json::from_value::<Charge>(exhausted_json)?, exhausted);

    let refusal = PopulationRefusal::CapReached {
        role: String::from("visitor"),
        cap: 1,
    };
    let refusal_json = serde_json::to_value(&refusal)?;
    assert_eq!(refusal_json["refusal"], "cap_reached");
    assert_eq!(
        serde_json::from_value::<PopulationRefusal>(refusal_json)?,
        refusal
    );
    Ok(())
}

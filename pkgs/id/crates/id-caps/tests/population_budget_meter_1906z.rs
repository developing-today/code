#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};

fn sample_policy() -> PopulationPolicy {
    let mut population_caps = BTreeMap::new();
    population_caps.insert("worker".to_owned(), 2);
    population_caps.insert("closed".to_owned(), 0);

    let mut event_budgets = BTreeMap::new();
    event_budgets.insert(
        "worker".to_owned(),
        EventBudget {
            events: 2,
            window_secs: 60,
        },
    );

    PopulationPolicy {
        population_caps,
        event_budgets,
    }
}

#[test]
fn standing_population_enforces_cap_reconnect_idempotency_and_release() {
    let policy = sample_policy();
    assert!(!policy.is_unlimited());
    assert_eq!(policy.cap("worker"), Some(2));
    assert_eq!(policy.cap("visitor"), None);

    let mut pop = StandingPopulation::new();
    assert_eq!(pop.total_members(), 0);
    assert_eq!(pop.role_count(), 0);
    assert_eq!(pop.remaining_capacity(&policy, "worker"), Some(2));
    assert_eq!(pop.remaining_capacity(&policy, "visitor"), None);

    // Zero-cap role rejects all new standing members.
    assert_eq!(
        pop.admit(&policy, "closed", "agent-0"),
        Err(PopulationRefusal::CapReached {
            role: "closed".to_owned(),
            cap: 0,
        })
    );

    // Admit up to cap; re-admitting an existing key does not double-count.
    pop.admit(&policy, "worker", "agent-1").unwrap();
    pop.admit(&policy, "worker", "agent-1").unwrap();
    pop.admit(&policy, "worker", "agent-2").unwrap();
    assert_eq!(pop.count("worker"), 2);
    assert_eq!(pop.remaining_capacity(&policy, "worker"), Some(0));
    assert!(pop.contains("worker", "agent-1"));

    // Third distinct key is refused.
    assert_eq!(
        pop.admit(&policy, "worker", "agent-3"),
        Err(PopulationRefusal::CapReached {
            role: "worker".to_owned(),
            cap: 2,
        })
    );

    // Releasing frees capacity for a new key.
    assert!(pop.release("worker", "agent-1"));
    assert!(!pop.release("worker", "agent-1"));
    assert_eq!(pop.remaining_capacity(&policy, "worker"), Some(1));
    pop.admit(&policy, "worker", "agent-3").unwrap();
    assert_eq!(pop.count("worker"), 2);
}

#[test]
fn event_meter_tracks_aligned_windows_exhaustion_and_reset() {
    let policy = sample_policy();
    let mut meter = EventMeter::new();

    // Unlimited role is never throttled.
    let unlimited = meter.charge(&policy, "visitor", 125);
    assert_eq!(unlimited, Charge::Unlimited);
    assert!(unlimited.is_allowed());

    // Aligned 60-second window [120, 180).
    let first = meter.charge(&policy, "worker", 125);
    assert_eq!(first, Charge::Charged { remaining: 1 });
    assert!(first.is_allowed());

    let second = meter.charge(&policy, "worker", 150);
    assert_eq!(second, Charge::Charged { remaining: 0 });
    assert!(second.is_allowed());

    let third = meter.charge(&policy, "worker", 179);
    assert!(third.is_exhausted());
    match third {
        Charge::Exhausted(notice) => {
            assert_eq!(notice.role, "worker");
            assert_eq!(notice.used, 2);
            assert_eq!(notice.limit, 2);
            assert_eq!(notice.resets_at_secs, 180);
        }
        other => panic!("expected Exhausted, got {other:?}"),
    }

    // Next aligned window [180, 240) resets the counter.
    let next_window = meter.charge(&policy, "worker", 180);
    assert_eq!(next_window, Charge::Charged { remaining: 1 });
}

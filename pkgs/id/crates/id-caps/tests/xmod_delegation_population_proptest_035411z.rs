//! Cross-module property-based tests for `agent_delegation` × `task_delegation` × `population_budget`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T03:54:11Z
//! - Run America/Chicago: 2026-12-23T21:54:11-06:00
//! - Seed: Gemini|2026-12-24T03:54:11Z|2026-12-23T21:54:11-06:00

use std::collections::BTreeMap;

use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, MAX_REASON_BYTES, TaskDelegation, delegation_board,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn standing_population_enforces_cap_reconnect_idempotence_and_release(
        role in "[a-z][a-z0-9_-]{0,12}",
        cap in 0u32..=6u32,
        extra in 1u32..=4u32,
    ) {
        let mut caps = BTreeMap::new();
        caps.insert(role.clone(), cap);
        let policy = PopulationPolicy {
            population_caps: caps,
            event_budgets: BTreeMap::new(),
        };
        prop_assert!(!policy.is_unlimited());
        prop_assert_eq!(policy.cap(&role), Some(cap));

        let mut pop = StandingPopulation::new();
        for idx in 0..cap {
            let key = format!("agent-{idx}");
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
            // Reconnect of already-standing key must succeed idempotently.
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
        }
        prop_assert_eq!(pop.count(&role), cap as usize);

        // Any new key beyond cap is refused without changing count.
        for idx in 0..extra {
            let overflow_key = format!("overflow-{idx}");
            prop_assert!(matches!(
                pop.admit(&policy, &role, &overflow_key),
                Err(PopulationRefusal::CapReached { cap: refused_cap, .. }) if refused_cap == cap
            ));
        }
        prop_assert_eq!(pop.count(&role), cap as usize);

        // Releasing one standing member frees a slot for one new key.
        if cap > 0 {
            prop_assert!(pop.release(&role, "agent-0"));
            prop_assert!(!pop.release(&role, "agent-0"));
            prop_assert_eq!(pop.count(&role), (cap - 1) as usize);
            prop_assert!(pop.admit(&policy, &role, "replacement").is_ok());
            prop_assert_eq!(pop.count(&role), cap as usize);
        }
    }

    #[test]
    fn event_meter_charges_exact_window_budget_and_resets_next_window(
        role in "[a-z][a-z0-9_-]{0,12}",
        events in 1u32..=6u32,
        window_secs in 1u64..=3600u64,
        base_window_idx in 0u64..=1000u64,
    ) {
        let mut budgets = BTreeMap::new();
        budgets.insert(role.clone(), EventBudget { events, window_secs });
        let policy = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: budgets,
        };
        let mut meter = EventMeter::new();
        let t0 = base_window_idx * window_secs;

        for step in 1..=events {
            let charge = meter.charge(&policy, &role, t0);
            prop_assert_eq!(charge, Charge::Charged { remaining: events - step });
        }

        // Next charge in the same window is Exhausted and shows up in exhausted().
        prop_assert!(matches!(meter.charge(&policy, &role, t0), Charge::Exhausted(_)));
        prop_assert_eq!(meter.exhausted(&policy, t0).len(), 1);

        // Next aligned window resets budget cleanly.
        let t_next = t0 + window_secs;
        prop_assert!(meter.exhausted(&policy, t_next).is_empty());
        prop_assert_eq!(
            meter.charge(&policy, &role, t_next),
            Charge::Charged { remaining: events - 1 }
        );
    }

    #[test]
    fn agent_id_hex_and_task_delegation_assignee_invariants(
        raw in any::<[u8; 32]>(),
        role in "[a-z][a-z0-9_-]{0,15}",
        world in "[a-z0-9_-]{1,16}",
        board_name in "[a-z0-9_-]{1,16}",
    ) {
        let id = AgentId(raw);
        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));

        let assignee = Assignee::role(&role);
        prop_assert_eq!(assignee.acting_role(), role.as_str());

        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name, board_name);

        let delegation = TaskDelegation::new(world);
        prop_assert!(delegation.events().is_empty());
        prop_assert!(delegation.assignment(&board.name, 1).is_none());
    }
}

#[test]
fn delegation_and_population_constants_are_consistent() {
    assert!(MIN_LIFETIME_SECS <= DEFAULT_LIFETIME_SECS);
    assert!(DEFAULT_LIFETIME_SECS <= MAX_LIFETIME_SECS);
    assert_eq!(DELEGATION_DEPTH, 1);
    assert_eq!(DELEGATION_STATES.len(), 5);
    assert!(MAX_REASON_BYTES >= 1024);
    assert_eq!(MAX_WINDOW_SECS, 7 * 24 * 60 * 60);
}

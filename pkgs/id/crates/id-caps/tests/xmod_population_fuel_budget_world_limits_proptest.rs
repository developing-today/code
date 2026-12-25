//! Cross-module property-based tests for `population_budget`, `fuel_budget`,
//! and `world_limits` invariants in `id-caps`.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, PopulationPolicy, PopulationRefusal, StandingPopulation,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}".prop_map(String::from)
}

proptest! {
    #[test]
    fn population_budget_cap_idempotence_and_window_reset(
        role in ident_strategy(),
        cap in 0u32..=6,
        events in 1u32..=6,
        window_secs in 1u64..=3600,
        now_secs in 0u64..=100_000,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert(role.clone(), cap);
        policy.event_budgets.insert(role.clone(), EventBudget { events, window_secs });

        let mut pop = StandingPopulation::new();
        for i in 0..cap {
            let key = format!("agent-{i}");
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
            // Re-admitting the same key is idempotent and never trips the cap.
            prop_assert!(pop.admit(&policy, &role, &key).is_ok());
        }
        prop_assert_eq!(pop.count(&role), usize::try_from(cap).unwrap_or(0));

        // Admitting one more distinct key fails closed with CapReached.
        let overflow = pop.admit(&policy, &role, "agent-overflow");
        prop_assert_eq!(
            overflow,
            Err(PopulationRefusal::CapReached {
                role: role.clone(),
                cap,
            })
        );

        // EventMeter charges exactly `events` times per window, then exhausts, then resets.
        let mut meter = EventMeter::new();
        prop_assert_eq!(meter.charge(&policy, "unbudgeted_role", now_secs), Charge::Unlimited);

        for i in 0..events {
            let res = meter.charge(&policy, &role, now_secs);
            prop_assert_eq!(res, Charge::Charged { remaining: events - 1 - i });
        }
        prop_assert!(matches!(
            meter.charge(&policy, &role, now_secs),
            Charge::Exhausted(_)
        ));

        // Next window resets the counter.
        let next_window = now_secs.saturating_add(window_secs);
        prop_assert_eq!(
            meter.charge(&policy, &role, next_window),
            Charge::Charged { remaining: events - 1 }
        );
    }

    #[test]
    fn fuel_budget_split_reserve_settle_conservation(
        initial in 100u64..=10_000,
        split_amt in 1u64..=50,
        max_guest in 1u64..=40,
        max_host in 0u64..=40,
        used_guest_frac in 0u64..=100,
        used_host_frac in 0u64..=100,
    ) {
        let mut ledger = FuelLedger::new();
        let mut effects = BTreeSet::new();
        effects.insert("net.out".to_owned());

        let root = BudgetGrant {
            grant_id: "root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: None,
            effect_classes: effects.clone(),
            expires_at_ms: 10_000,
            revoked: false,
        };
        prop_assert!(ledger.issue(root.clone(), initial).is_ok());
        // Duplicate grant_id fails closed.
        prop_assert_eq!(
            ledger.issue(root, initial),
            Err(BudgetRefusal::DuplicateGrant("root".to_owned()))
        );

        // Split conserves available balance across parent and child.
        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "acct-1".to_owned(),
            executor: Some("exec-a".to_owned()),
            effect_classes: effects.clone(),
            expires_at_ms: 9_000,
            revoked: false,
        };
        prop_assert!(ledger.split(child, split_amt, 1_000).is_ok());
        if let (Some(pb), Some(cb)) = (ledger.balance("root"), ledger.balance("child")) {
            prop_assert_eq!(pb.available + cb.available, initial);
        }

        // Reserve & settle on root conserves available + reserved + consumed == initial - split_amt.
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "sha256:app".to_owned(),
            executor: "exec-a".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: effects,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest / 2,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };
        prop_assert!(ledger.reserve("inv-1", "root", &quote, 1_000).is_ok());
        let guest_used = (max_guest * used_guest_frac) / 100;
        let host_used = (max_host * used_host_frac) / 100;
        let measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: guest_used,
            host_units: host_used,
            effect_receipts: Vec::new(),
        };
        let settled = ledger.settle("inv-1", &measurement);
        prop_assert!(settled.is_ok());
        if let (Ok(receipt), Some(pb)) = (settled, ledger.balance("root")) {
            prop_assert_eq!(receipt.debited_guest, guest_used);
            prop_assert_eq!(receipt.debited_host, host_used);
            prop_assert_eq!(pb.reserved, 0);
            prop_assert_eq!(pb.available + pb.consumed, initial - split_amt);
        }
    }

    #[test]
    fn world_limits_memory_budget_invariants_and_saturation(
        limit in 0u64..=100_000,
        ops in proptest::collection::vec((any::<bool>(), 0u64..=50_000), 1..=32),
        serialized_len in 0usize..=1_000_000,
    ) {
        let charge = journal_entry_charge(serialized_len);
        prop_assert!(charge >= JOURNAL_ENTRY_OVERHEAD_BYTES);

        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_refusals = 0u64;
        for (is_charge, amount) in ops {
            let before = budget.charged_bytes();
            if is_charge {
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before + amount);
                        prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(budget.charged_bytes(), before);
                        prop_assert_eq!(refusal.charged_bytes, before);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                    }
                }
            } else {
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), before.saturating_sub(amount));
            }
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }
    }
}

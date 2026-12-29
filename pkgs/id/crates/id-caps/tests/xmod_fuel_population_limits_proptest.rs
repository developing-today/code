#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `fuel_budget`,
//! `population_budget`, and `world_limits`.
//!
//! Covers:
//! - Exact unit conservation across `FuelLedger` `issue -> split -> reserve -> settle`
//!   for all `ExecutionOutcome` variants and idempotent re-settlement.
//! - `StandingPopulation` cap enforcement, idempotent reconnects, and `EventMeter`
//!   aligned-window exhaustion and reset boundaries.
//! - `WorldMemoryBudget` charge/release high-water invariants and saturating release.
//! - `WorldExecutionProfile::resolve` strict attenuation beneath `RuntimeLimits::default()`.
//! - Overflow-safe fail-closed refusal at `u64::MAX` boundaries across `FuelLedger` and `WorldMemoryBudget`.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use id_caps::world_limits::{RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget};
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_fuel_ledger_split_reserve_settle_conserves_total_units(
        root_amount in 1_000u64..1_000_000,
        split_pct in 1u64..=100,
        guest_pct in 0u64..=50,
        host_pct in 0u64..=50,
        used_guest_pct in 0u64..=100,
        used_host_pct in 0u64..=100,
        trap_pct in 0u64..=100,
        outcome in arb_outcome(),
        now_ms in 1_000u64..1_000_000,
    ) {
        let mut ledger = FuelLedger::new();
        let mut effects = BTreeSet::new();
        effects.insert("compute".to_owned());

        let split_amount = (root_amount * split_pct) / 100;
        let max_guest = (split_amount * guest_pct) / 100;
        let max_host = (split_amount * host_pct) / 100;
        let trap_guest = (max_guest * trap_pct) / 100;
        let used_guest = (max_guest * used_guest_pct) / 100;
        let used_host = (max_host * used_host_pct) / 100;

        ledger
            .issue(
                BudgetGrant {
                    grant_id: "root".to_owned(),
                    parent: None,
                    payer: "acct-1".to_owned(),
                    executor: None,
                    effect_classes: effects.clone(),
                    expires_at_ms: now_ms + 60_000,
                    revoked: false,
                },
                root_amount,
            )
            .unwrap();

        ledger
            .split(
                BudgetGrant {
                    grant_id: "child".to_owned(),
                    parent: Some("root".to_owned()),
                    payer: "acct-1".to_owned(),
                    executor: Some("exec-1".to_owned()),
                    effect_classes: effects.clone(),
                    expires_at_ms: now_ms + 30_000,
                    revoked: false,
                },
                split_amount,
                now_ms,
            )
            .unwrap();

        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "sha256:app".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: effects,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_guest,
            schedule_version: 1,
            expires_at_ms: now_ms + 10_000,
        };

        ledger.reserve("inv-1", "child", &quote, now_ms).unwrap();

        let measurement = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: vec![],
        };
        let receipt = ledger.settle("inv-1", &measurement).unwrap();
        let replay = ledger.settle("inv-1", &measurement).unwrap();
        prop_assert_eq!(&receipt, &replay);
        prop_assert_eq!(
            receipt.debited_guest + receipt.debited_host + receipt.released,
            max_guest + max_host
        );

        let root_bal = ledger.balance("root").unwrap();
        let child_bal = ledger.balance("child").unwrap();
        let total = root_bal.available
            + root_bal.reserved
            + root_bal.consumed
            + child_bal.available
            + child_bal.reserved
            + child_bal.consumed;
        prop_assert_eq!(total, root_amount);
        prop_assert_eq!(child_bal.reserved, 0);
    }

    #[test]
    fn prop_population_cap_and_event_meter_window_alignment(
        cap in 1u32..=10,
        events in 1u32..=10,
        window_secs in 1u64..=MAX_WINDOW_SECS,
        now_secs in 0u64..10_000_000,
    ) {
        let mut policy = PopulationPolicy::default();
        policy.population_caps.insert("visitor".to_owned(), cap);
        policy.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events,
                window_secs,
            },
        );

        let mut pop = StandingPopulation::new();
        for i in 0..cap {
            let key = format!("k-{i}");
            pop.admit(&policy, "visitor", &key).unwrap();
            // Reconnect of existing key is idempotent.
            pop.admit(&policy, "visitor", &key).unwrap();
        }
        prop_assert_eq!(pop.count("visitor"), cap as usize);
        prop_assert_eq!(
            pop.admit(&policy, "visitor", "overflow-key"),
            Err(PopulationRefusal::CapReached {
                role: "visitor".to_owned(),
                cap,
            })
        );

        let mut meter = EventMeter::new();
        for used in 1..=events {
            let charge = meter.charge(&policy, "visitor", now_secs);
            prop_assert_eq!(
                charge,
                Charge::Charged {
                    remaining: events - used,
                }
            );
        }
        let expected_start = now_secs - now_secs % window_secs;
        let expected_reset = expected_start.saturating_add(window_secs);
        match meter.charge(&policy, "visitor", now_secs) {
            Charge::Exhausted(notice) => {
                prop_assert_eq!(notice.used, events);
                prop_assert_eq!(notice.limit, events);
                prop_assert_eq!(notice.resets_at_secs, expected_reset);
            }
            other => prop_assert!(false, "expected Exhausted, got {other:?}"),
        }
        // Charging at the next window boundary resets the counter.
        prop_assert_eq!(
            meter.charge(&policy, "visitor", expected_reset),
            Charge::Charged {
                remaining: events - 1,
            }
        );
    }

    #[test]
    fn prop_world_memory_budget_charge_release_high_water_invariants(
        limit in 1_024u64..10_000_000,
        ops in prop::collection::vec((any::<bool>(), 0u64..2_000_000), 1..32),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            let before = budget.charged_bytes();
            if is_charge {
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before + amount);
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(budget.charged_bytes(), before);
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, before);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                    }
                }
            } else {
                budget.release(amount);
                prop_assert_eq!(budget.charged_bytes(), before.saturating_sub(amount));
            }
            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prop_assert!(budget.high_water_bytes() <= budget.limit_bytes());
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }

        // Saturating release absorbs over-release without underflow.
        budget.release(u64::MAX);
        prop_assert_eq!(budget.charged_bytes(), 0);
    }

    #[test]
    fn prop_world_execution_profile_resolve_clamps_to_hard_limits(
        wasm_fuel in 1u64..100_000_000_000,
        wasm_memory in (64u64 * 1024)..(128u64 * 1024 * 1024),
        wasm_message in 1u64..(16u64 * 1024 * 1024),
        native_memory in (16u64 * 1024 * 1024)..(2u64 * 1024 * 1024 * 1024),
        native_cpu in 1u64..10_000,
        native_deadline_ms in 1u64..1_000_000,
        total_memory in 1u64..(512u64 * 1024 * 1024),
    ) {
        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel: Some(wasm_fuel),
            wasm_memory_bytes: Some(wasm_memory),
            wasm_message_bytes: Some(wasm_message),
            native_memory_bytes: Some(native_memory),
            native_cpu_seconds: Some(native_cpu),
            native_call_deadline_ms: Some(native_deadline_ms),
            total_memory_bytes: Some(total_memory),
        };
        prop_assert!(profile.validate().is_ok());
        let resolved = profile.resolve(hard.clone()).unwrap();

        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
        #[cfg(feature = "sandbox")]
        {
            prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
            prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
            prop_assert!(resolved.sandbox.message_bytes <= hard.sandbox.message_bytes);
            prop_assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
        }
    }

    #[test]
    fn prop_overflow_boundaries_refuse_without_panic(
        initial_charge in 1u64..1_024,
        now_ms in 1_000u64..1_000_000,
    ) {
        // WorldMemoryBudget refuses u64::MAX overflow cleanly.
        let mut mem = WorldMemoryBudget::new(u64::MAX);
        mem.try_charge(initial_charge).unwrap();
        prop_assert!(mem.try_charge(u64::MAX).is_err());
        prop_assert_eq!(mem.charged_bytes(), initial_charge);

        // FuelLedger refuses overflowing quote reserve_total cleanly.
        let mut ledger = FuelLedger::new();
        ledger
            .issue(
                BudgetGrant {
                    grant_id: "g".to_owned(),
                    parent: None,
                    payer: "p".to_owned(),
                    executor: None,
                    effect_classes: BTreeSet::new(),
                    expires_at_ms: now_ms + 10_000,
                    revoked: false,
                },
                u64::MAX,
            )
            .unwrap();
        let bad_quote = FuelQuote {
            quote_id: "q-overflow".to_owned(),
            app_digest: "sha256:app".to_owned(),
            executor: "e".to_owned(),
            payer: "p".to_owned(),
            effect_classes: BTreeSet::new(),
            max_guest_units: u64::MAX,
            max_host_units: 1,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: now_ms + 5_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv-ovf", "g", &bad_quote, now_ms),
            Err(BudgetRefusal::InvalidQuote)
        );
    }
}

//! ABI scope: host-side Rust property test (`world_limits`/`fuel_budget`/`population_budget`);
//! defines no C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts
//! live in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Cross-module property-based tests for the `world_limits` x `fuel_budget` x `population_budget` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:08:29Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:08:29-06:00`
//! - Seed: `Gemini|2026-12-23T20:08:29Z|2026-12-23T14:08:29-06:00`

use std::collections::{BTreeMap, BTreeSet};

use id_caps::fuel_budget::{BudgetGrant, ExecutionOutcome, FuelLedger, FuelQuote, Measurement};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, StandingPopulation,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_world_memory_budget_charge_release_and_high_water(
        limit in 1_024_u64..=10_000_000_u64,
        first_len in 1_usize..=512_usize,
        second_len in 1_usize..=512_usize,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);

        let c1 = journal_entry_charge(first_len);
        let c2 = journal_entry_charge(second_len);
        prop_assert!(c1 >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(c2 >= JOURNAL_ENTRY_OVERHEAD_BYTES);

        if c1 <= limit {
            prop_assert!(budget.try_charge(c1).is_ok());
            prop_assert_eq!(budget.charged_bytes(), c1);
            prop_assert_eq!(budget.high_water_bytes(), c1);

            let over = limit.saturating_sub(c1).saturating_add(1);
            prop_assert!(budget.try_charge(over).is_err());
            prop_assert_eq!(budget.refusal_count(), 1);
            prop_assert_eq!(budget.charged_bytes(), c1);

            budget.release(c1);
            prop_assert_eq!(budget.charged_bytes(), 0);
            prop_assert_eq!(budget.high_water_bytes(), c1);
        }
    }

    #[test]
    fn prop_fuel_ledger_reserve_settle_conservation_and_idempotency(
        initial in 100_u64..=1_000_000_u64,
        max_guest in 1_u64..=40_u64,
        max_host in 0_u64..=40_u64,
        used_guest_frac in 0_u64..=100_u64,
        used_host_frac in 0_u64..=100_u64,
        now_ms in 1_000_u64..=100_000_u64,
    ) {
        let mut ledger = FuelLedger::new();
        let grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["net".to_owned()]),
            expires_at_ms: now_ms.saturating_add(60_000),
            revoked: false,
        };
        prop_assert!(ledger.issue(grant, initial).is_ok());

        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "blake3:app".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::from(["net".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest,
            schedule_version: 1,
            expires_at_ms: now_ms.saturating_add(30_000),
        };
        let reserve_total = max_guest.saturating_add(max_host);

        prop_assert!(ledger.reserve("inv-1", "g-root", &quote, now_ms).is_ok());
        // Idempotent repeat of exact same reservation
        prop_assert!(ledger.reserve("inv-1", "g-root", &quote, now_ms).is_ok());

        let Some(bal_after_reserve) = ledger.balance("g-root") else {
            prop_assert!(false, "grant balance should exist");
            return Ok(());
        };
        prop_assert_eq!(bal_after_reserve.available, initial.saturating_sub(reserve_total));

        let guest_units = (max_guest.saturating_mul(used_guest_frac)) / 100;
        let host_units = (max_host.saturating_mul(used_host_frac)) / 100;
        let measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units,
            host_units,
            effect_receipts: Vec::new(),
        };
        let Ok(r1) = ledger.settle("inv-1", &measurement) else {
            prop_assert!(false, "settle should succeed within quoted bounds");
            return Ok(());
        };
        let Ok(r2) = ledger.settle("inv-1", &measurement) else {
            prop_assert!(false, "idempotent settle should succeed");
            return Ok(());
        };
        prop_assert_eq!(r1, r2);

        let spent = guest_units.saturating_add(host_units);
        let Some(bal_after_settle) = ledger.balance("g-root") else {
            prop_assert!(false, "grant balance should exist after settle");
            return Ok(());
        };
        prop_assert_eq!(bal_after_settle.available, initial.saturating_sub(spent));
    }

    #[test]
    fn prop_standing_population_admit_cap_and_release(
        cap in 0_u32..=12_u32,
        attempts in 1_usize..=16_usize,
    ) {
        let mut caps = BTreeMap::new();
        caps.insert("player".to_owned(), cap);
        let policy = PopulationPolicy {
            population_caps: caps,
            event_budgets: BTreeMap::new(),
        };
        prop_assert_eq!(policy.cap("player"), Some(cap));

        let mut pop = StandingPopulation::new();
        let mut admitted_keys = Vec::new();
        for idx in 0..attempts {
            let key = format!("user-{idx}");
            let res = pop.admit(&policy, "player", &key);
            if idx < usize::try_from(cap).unwrap_or(0) {
                prop_assert!(res.is_ok());
                // Re-admitting an already standing member is idempotent
                prop_assert!(pop.admit(&policy, "player", &key).is_ok());
                admitted_keys.push(key);
            } else {
                prop_assert!(res.is_err());
            }
        }
        prop_assert_eq!(pop.count("player"), admitted_keys.len());
        prop_assert!(pop.over_cap(&policy).is_empty());

        for key in &admitted_keys {
            prop_assert!(pop.release("player", key));
        }
        prop_assert_eq!(pop.count("player"), 0);
    }

    #[test]
    fn prop_event_meter_window_exhaustion_and_recovery(
        events_cap in 1_u32..=10_u32,
        window_secs in 1_u64..=3_600_u64,
        t0 in 1_000_u64..=100_000_u64,
    ) {
        prop_assert!(window_secs <= MAX_WINDOW_SECS);
        let mut budgets = BTreeMap::new();
        budgets.insert(
            "speaker".to_owned(),
            EventBudget {
                events: events_cap,
                window_secs,
            },
        );
        let policy = PopulationPolicy {
            population_caps: BTreeMap::new(),
            event_budgets: budgets,
        };
        let mut meter = EventMeter::new();
        for _ in 0..events_cap {
            prop_assert!(matches!(meter.charge(&policy, "speaker", t0), Charge::Charged { .. }), "expected Charged");
        }
        prop_assert!(matches!(
            meter.charge(&policy, "speaker", t0),
            Charge::Exhausted(_)
        ));
        prop_assert_eq!(meter.exhausted(&policy, t0).len(), 1);

        let after_window = t0.saturating_add(window_secs).saturating_add(1);
        prop_assert!(meter.exhausted(&policy, after_window).is_empty());
        prop_assert!(matches!(
            meter.charge(&policy, "speaker", after_window),
            Charge::Charged { .. }
        ), "expected Charged");
    }
}

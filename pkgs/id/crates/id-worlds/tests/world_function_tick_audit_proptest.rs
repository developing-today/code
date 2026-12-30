//! Property-based audit tests for `id_worlds::world_function_tick`
//! (`pkgs/id/crates/id-worlds/src/world_function_tick.rs`, Refs #20785).
//!
//! Covers `BindingRecord` serialization invariants, empty-driver tick
//! idempotence, multi-tick rotation periodicity and checkpoint equivalence,
//! and unbind/rebind + zero-strike-limit clamping semantics.

#![cfg(feature = "sandbox-exec")]
#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::sandbox::SandboxLimits;
use id_worlds::world_function_host::FunctionHost;
use id_worlds::world_function_tick::{
    BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver, FunctionTickDriverCheckpoint,
    OutcomeRow, TickIntent,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `BindingRecord` preserves exact fields across JSON serialization round-trips,
    /// and default values match the documented initial state.
    #[test]
    fn binding_record_json_roundtrip_and_default_invariants(
        strikes in any::<u32>(),
        suspended in any::<bool>(),
    ) {
        let default_rec = BindingRecord::default();
        prop_assert_eq!(default_rec.strikes, 0);
        prop_assert!(!default_rec.suspended);
        prop_assert_eq!(DEFAULT_STRIKE_LIMIT, 3);

        let rec = BindingRecord { strikes, suspended };
        let bytes = serde_json::to_vec(&rec)
            .map_err(|err| TestCaseError::fail(format!("serialize BindingRecord: {err}")))?;
        let decoded: BindingRecord = serde_json::from_slice(&bytes)
            .map_err(|err| TestCaseError::fail(format!("deserialize BindingRecord: {err}")))?;
        prop_assert_eq!(decoded, rec);
    }

    /// Stepping a driver with no bound bindings never invokes the view callback
    /// and emits an empty `FunctionTickLog` tagged with the exact tick number.
    #[test]
    fn empty_driver_step_is_side_effect_free_for_any_tick(
        ticks in prop::collection::vec(any::<u64>(), 1..=6),
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        for tick in ticks {
            let mut called = false;
            let log = driver.step(tick, |_user, _name| {
                called = true;
                Vec::new()
            });
            prop_assert!(!called);
            prop_assert_eq!(log.tick, tick);
            prop_assert!(log.boundaries.is_empty());
            prop_assert!(log.bindings.is_empty());
        }
    }

    /// Binding order rotates with period `N = unique.len()` across ticks, and a
    /// checkpoint-restored driver reproduces identical logs over consecutive ticks.
    #[test]
    fn multi_tick_rotation_periodicity_and_checkpoint_equivalence(
        raw_bindings in prop::collection::vec((arb_ident(), arb_ident()), 1..=7),
        base_tick in 0_u64..100_000_u64,
        strike_limit in 0_u32..=8_u32,
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        driver.set_strike_limit(strike_limit);

        let unique: BTreeSet<(String, String)> = raw_bindings.into_iter().collect();
        for (user, name) in &unique {
            driver.bind(user, name);
        }

        let cp = driver.checkpoint();
        let encoded = serde_json::to_vec(&cp)
            .map_err(|err| TestCaseError::fail(format!("encode checkpoint: {err}")))?;
        let decoded: FunctionTickDriverCheckpoint = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode checkpoint: {err}")))?;
        prop_assert_eq!(&decoded, &cp);

        let mut restored = FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            decoded,
            |_hash| None,
        )
        .map_err(|err| TestCaseError::fail(format!("from_checkpoint: {err}")))?;

        let period = u64::try_from(unique.len())
            .map_err(|err| TestCaseError::fail(format!("len to u64: {err}")))?;
        let tick_a = base_tick;
        let tick_b = base_tick.saturating_add(period);

        let log_a = driver.step(tick_a, |_u, _n| Vec::new());
        let log_b = driver.step(tick_b, |_u, _n| Vec::new());
        let restored_a = restored.step(tick_a, |_u, _n| Vec::new());
        let restored_b = restored.step(tick_b, |_u, _n| Vec::new());

        prop_assert_eq!(&restored_a, &log_a);
        prop_assert_eq!(&restored_b, &log_b);

        let order_a: Vec<(&str, &str)> = log_a
            .bindings
            .iter()
            .map(|b| (b.user.as_str(), b.name.as_str()))
            .collect();
        let order_b: Vec<(&str, &str)> = log_b
            .bindings
            .iter()
            .map(|b| (b.user.as_str(), b.name.as_str()))
            .collect();
        prop_assert_eq!(&order_a, &order_b);

        for row in &log_a.bindings {
            prop_assert_eq!(&row.row, &OutcomeRow::NotPublished);
            prop_assert_eq!(&row.intent, &TickIntent::Default);
            prop_assert_eq!(row.fuel, 0);
            prop_assert_eq!(row.strikes, 0);
            prop_assert!(!row.suspended);
        }
    }

    /// Unbinding removes only the targeted bindings, preserves remaining records,
    /// and `set_strike_limit(0)` clamps cleanly so checkpoint restore never fails
    /// with `ZeroStrikeLimit`.
    #[test]
    fn unbind_subset_and_zero_strike_limit_clamping(
        raw_bindings in prop::collection::vec((arb_ident(), arb_ident()), 2..=8),
        drop_even in any::<bool>(),
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        driver.set_strike_limit(0);

        let unique: Vec<(String, String)> = raw_bindings
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for (user, name) in &unique {
            driver.bind(user, name);
        }

        let mut kept = BTreeSet::new();
        let mut dropped = BTreeSet::new();
        for (idx, pair) in unique.into_iter().enumerate() {
            let should_drop = if drop_even { idx % 2 == 0 } else { idx % 2 == 1 };
            if should_drop {
                prop_assert!(driver.unbind(&pair.0, &pair.1));
                prop_assert!(!driver.unbind(&pair.0, &pair.1));
                dropped.insert(pair);
            } else {
                kept.insert(pair);
            }
        }

        for (user, name) in &dropped {
            prop_assert_eq!(driver.record(user, name), None);
            prop_assert!(!driver.resume(user, name));
        }
        for (user, name) in &kept {
            prop_assert_eq!(driver.record(user, name), Some(BindingRecord::default()));
            prop_assert!(driver.resume(user, name));
        }

        let cp = driver.checkpoint();
        let restored = FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            cp,
            |_hash| None,
        )
        .map_err(|err| TestCaseError::fail(format!("restore after limit=0: {err}")))?;
        for (user, name) in &kept {
            prop_assert_eq!(restored.record(user, name), Some(BindingRecord::default()));
        }
        for (user, name) in &dropped {
            prop_assert_eq!(restored.record(user, name), None);
        }
    }
}

//! Property-based tests for `id_caps::world_limits` (#557, #1067, #3015, #3447).

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

proptest! {
    #[test]
    fn prop_journal_entry_charge_is_monotone_and_bounded(
        a in any::<usize>(),
        b in any::<usize>(),
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(cb >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        } else {
            prop_assert!(ca >= cb);
        }
    }

    #[test]
    fn prop_memory_budget_charge_release_and_refusal_invariants(
        limit in 1u64..100_000,
        ops in prop::collection::vec((any::<bool>(), 0u64..50_000), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_hwm = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                match budget.try_charge(amount) {
                    Ok(()) => {
                        expected_charged = expected_charged.saturating_add(amount);
                        expected_hwm = expected_hwm.max(expected_charged);
                    }
                    Err(refusal) => {
                        expected_refusals = expected_refusals.saturating_add(1);
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, expected_charged);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                        prop_assert!(refusal.deficit_bytes() > 0);
                    }
                }
            } else {
                budget.release(amount);
                expected_charged = expected_charged.saturating_sub(amount);
            }

            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hwm);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() >= budget.utilization_bps());
        }
    }

    #[test]
    fn prop_memory_budget_lowering_limit_blocks_positive_charges(
        initial_limit in 100u64..10_000,
        charge in 50u64..100,
        new_limit in 1u64..50,
        extra in 1u64..100,
    ) {
        let mut budget = WorldMemoryBudget::new(initial_limit);
        prop_assert!(budget.try_charge(charge).is_ok());
        budget.set_limit_bytes(new_limit);
        prop_assert!(budget.is_at_limit());
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert_eq!(budget.utilization_bps(), 10_000);
        prop_assert!(budget.try_charge(extra).is_err());
        prop_assert_eq!(budget.charged_bytes(), charge);
    }

    #[test]
    fn prop_execution_profile_resolve_never_widens_hard_limits(
        wasm_fuel in prop::option::of(1u64..50_000_000),
        wasm_mem in prop::option::of(64 * KIB..64 * MIB),
        wasm_msg in prop::option::of(1u64..8 * MIB),
        native_mem in prop::option::of(1u64..512 * MIB),
        native_cpu in prop::option::of(1u64..600),
        native_deadline_ms in prop::option::of(1u64..60_000),
        total_mem in prop::option::of(16 * MIB..256 * MIB),
    ) {
        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes: wasm_mem,
            wasm_message_bytes: wasm_msg,
            native_memory_bytes: native_mem,
            native_cpu_seconds: native_cpu,
            native_call_deadline_ms: native_deadline_ms,
            total_memory_bytes: total_mem,
        };
        prop_assert!(profile.validate().is_ok());
        let Ok(resolved) = profile.resolve(hard.clone()) else {
            return Err(TestCaseError::fail("valid profile must resolve against default hard limits"));
        };
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
    }

    #[test]
    fn prop_execution_profile_rejects_below_floor_memory(
        small_wasm in 0u64..(64 * KIB),
        small_total in 0u64..(16 * MIB),
    ) {
        let bad_wasm = WorldExecutionProfile {
            wasm_memory_bytes: Some(small_wasm),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(bad_wasm.validate().is_err());

        let bad_total = WorldExecutionProfile {
            total_memory_bytes: Some(small_total),
            ..WorldExecutionProfile::default()
        };
        prop_assert!(bad_total.validate().is_err());
    }
}

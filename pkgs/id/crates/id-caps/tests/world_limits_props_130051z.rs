//! Property-based tests for `id_caps::world_limits` logical memory ledger
//! accounting, journal charge saturation, execution profile validation, and
//! ceiling-preserving resolution.

use std::time::Duration;

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
enum BudgetOp {
    Charge(u64),
    Release(u64),
}

fn arb_budget_op() -> impl Strategy<Value = BudgetOp> {
    prop_oneof![
        any::<u64>().prop_map(BudgetOp::Charge),
        (0u64..=10_000u64).prop_map(BudgetOp::Charge),
        (0u64..=10_000u64).prop_map(BudgetOp::Release),
    ]
}

fn arb_valid_profile() -> impl Strategy<Value = WorldExecutionProfile> {
    (
        prop::option::of(1u64..=1_000_000_000u64),
        prop::option::of((64 * KIB)..=(512 * MIB)),
        prop::option::of(1u64..=(64 * MIB)),
        prop::option::of((16 * MIB)..=(1024 * MIB)),
        prop::option::of(1u64..=3600u64),
        prop::option::of(1u64..=600_000u64),
        prop::option::of(1u64..=(2048 * MIB)),
    )
        .prop_map(
            |(
                wasm_fuel,
                wasm_memory_bytes,
                wasm_message_bytes,
                native_memory_bytes,
                native_cpu_seconds,
                native_call_deadline_ms,
                total_memory_bytes,
            )| WorldExecutionProfile {
                wasm_fuel,
                wasm_memory_bytes,
                wasm_message_bytes,
                native_memory_bytes,
                native_cpu_seconds,
                native_call_deadline_ms,
                total_memory_bytes,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_memory_budget_preserves_invariants_across_charge_and_release(
        limit in 0u64..=100_000u64,
        ops in prop::collection::vec(arb_budget_op(), 0..=40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut prev_high_water = 0u64;
        let mut prev_refusals = 0u64;

        for op in ops {
            match op {
                BudgetOp::Charge(bytes) => {
                    let before_charged = budget.charged_bytes();
                    match budget.try_charge(bytes) {
                        Ok(()) => {
                            prop_assert_eq!(budget.charged_bytes(), before_charged + bytes);
                            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
                            prop_assert_eq!(budget.refusal_count(), prev_refusals);
                        }
                        Err(refusal) => {
                            prop_assert_eq!(budget.charged_bytes(), before_charged);
                            prop_assert_eq!(refusal.limit_bytes, limit);
                            prop_assert_eq!(refusal.charged_bytes, before_charged);
                            prop_assert_eq!(refusal.requested_bytes, bytes);
                            prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                            prev_refusals = budget.refusal_count();
                        }
                    }
                }
                BudgetOp::Release(bytes) => {
                    let before_charged = budget.charged_bytes();
                    budget.release(bytes);
                    prop_assert_eq!(budget.charged_bytes(), before_charged.saturating_sub(bytes));
                }
            }
            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prev_high_water = budget.high_water_bytes();
        }
    }

    #[test]
    fn prop_journal_entry_charge_is_monotonic_and_overflow_safe(
        a in 0usize..=1_000_000usize,
        b in 0usize..=1_000_000usize,
    ) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        } else {
            prop_assert!(ca >= cb);
        }
        prop_assert_eq!(
            journal_entry_charge(usize::MAX),
            u64::try_from(usize::MAX)
                .unwrap_or(u64::MAX)
                .saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );
    }

    #[test]
    fn prop_profile_validate_rejects_zero_and_sub_minimum_bounds(
        bad_wasm_mem in 0u64..(64 * KIB),
        bad_native_mem in 0u64..(16 * MIB),
    ) {
        let invalid_cases = [
            WorldExecutionProfile {
                wasm_fuel: Some(0),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                wasm_memory_bytes: Some(bad_wasm_mem),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                wasm_message_bytes: Some(0),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                native_memory_bytes: Some(bad_native_mem),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                native_cpu_seconds: Some(0),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                native_call_deadline_ms: Some(0),
                ..WorldExecutionProfile::default()
            },
            WorldExecutionProfile {
                total_memory_bytes: Some(0),
                ..WorldExecutionProfile::default()
            },
        ];
        for profile in invalid_cases {
            prop_assert!(profile.validate().is_err());
            prop_assert!(profile.resolve(RuntimeLimits::default()).is_err());
        }
    }

    #[test]
    fn prop_valid_profile_resolve_clamps_beneath_hard_limits(
        profile in arb_valid_profile(),
    ) {
        prop_assert!(profile.validate().is_ok());
        let hard = RuntimeLimits::default();
        let resolved_res = profile.resolve(hard);
        prop_assert!(resolved_res.is_ok());
        if let Ok(resolved) = resolved_res {
            prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
            prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
            prop_assert_eq!(resolved.guest_burn_concurrency, hard.guest_burn_concurrency);
            prop_assert_eq!(
                resolved.guest_burn_per_account_concurrency,
                hard.guest_burn_per_account_concurrency
            );

            if let Some(ms) = profile.native_call_deadline_ms {
                prop_assert_eq!(
                    resolved.native.call_deadline,
                    Duration::from_millis(ms).min(hard.native.call_deadline)
                );
            } else {
                prop_assert_eq!(resolved.native.call_deadline, hard.native.call_deadline);
            }

            #[cfg(feature = "sandbox")]
            {
                prop_assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
                prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
                prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
                prop_assert!(resolved.sandbox.message_bytes <= hard.sandbox.message_bytes);
            }
        }
    }

    #[test]
    fn prop_profile_serde_roundtrip(
        profile in arb_valid_profile(),
    ) {
        let json_res = serde_json::to_string(&profile);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let back: Result<WorldExecutionProfile, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(profile));
        }
    }
}

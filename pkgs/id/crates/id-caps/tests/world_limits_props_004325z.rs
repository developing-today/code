//! Property-based integration tests for `id_caps::world_limits`.
//!
//! Audits `WorldMemoryBudget` accounting invariants (charge/release/high-water/
//! refusal/basis-points overflow safety), `journal_entry_charge`,
//! `WorldExecutionProfile::validate` / `resolve` clamping and serde round-trips,
//! and `RuntimeLimits::from_args` range validation.
//!
//! Refs #4403, Refs #25105.

use std::time::Duration;

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES, RuntimeLimits, WorldExecutionProfile,
    WorldLimitArgs, WorldMemoryBudget, WorldMemoryBudgetRefusal, journal_entry_charge,
};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy)]
enum BudgetOp {
    Charge(u64),
    Release(u64),
    SetLimit(u64),
}

fn arb_op() -> BoxedStrategy<BudgetOp> {
    prop_oneof![
        4 => (0u64..=10_000_000u64).prop_map(BudgetOp::Charge),
        1 => Just(BudgetOp::Charge(u64::MAX)),
        3 => (0u64..=10_000_000u64).prop_map(BudgetOp::Release),
        1 => (0u64..=10_000_000u64).prop_map(BudgetOp::SetLimit),
    ]
    .boxed()
}

#[derive(Debug, Clone, Copy)]
struct TestArgs {
    fuel: u64,
    memory_mib: u64,
    message_kib: u64,
    native_memory_mib: u64,
    native_cpu_secs: u64,
    native_deadline_ms: u64,
    total_memory_mib: u64,
    burn_concurrency: usize,
    per_account_concurrency: usize,
}

impl WorldLimitArgs for TestArgs {
    fn world_fuel(&self) -> u64 {
        self.fuel
    }
    fn world_memory_mib(&self) -> u64 {
        self.memory_mib
    }
    fn world_message_kib(&self) -> u64 {
        self.message_kib
    }
    fn world_native_memory_mib(&self) -> u64 {
        self.native_memory_mib
    }
    fn world_native_cpu_secs(&self) -> u64 {
        self.native_cpu_secs
    }
    fn world_native_deadline_ms(&self) -> u64 {
        self.native_deadline_ms
    }
    fn world_total_memory_mib(&self) -> u64 {
        self.total_memory_mib
    }
    fn world_guest_burn_concurrency(&self) -> usize {
        self.burn_concurrency
    }
    fn world_guest_burn_per_account_concurrency(&self) -> usize {
        self.per_account_concurrency
    }
}

fn arb_valid_profile() -> BoxedStrategy<WorldExecutionProfile> {
    (
        prop::option::of(1u64..=100_000_000u64),
        prop::option::of((64 * 1024u64)..=(64 * 1024 * 1024u64)),
        prop::option::of(1u64..=(8 * 1024 * 1024u64)),
        prop::option::of((16 * 1024 * 1024u64)..=(1024 * 1024 * 1024u64)),
        prop::option::of(1u64..=600u64),
        prop::option::of(1u64..=120_000u64),
        prop::option::of(1u64..=(512 * 1024 * 1024u64)),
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
        .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn memory_budget_sequence_preserves_invariants_and_bps_bounds(
        initial_limit in 0u64..=5_000_000u64,
        ops in prop::collection::vec(arb_op(), 0..=40),
    ) {
        let mut budget = WorldMemoryBudget::new(initial_limit);
        let mut expected_refusals = 0u64;
        let mut prev_high_water = 0u64;

        for op in ops {
            match op {
                BudgetOp::Charge(bytes) => {
                    let before_charged = budget.charged_bytes();
                    let limit = budget.limit_bytes();
                    match budget.try_charge(bytes) {
                        Ok(()) => {
                            let expected = match before_charged.checked_add(bytes) {
                                Some(v) => v,
                                None => {
                                    return Err(TestCaseError::fail(
                                        "try_charge succeeded on overflow".to_owned(),
                                    ));
                                }
                            };
                            prop_assert!(expected <= limit);
                            prop_assert_eq!(budget.charged_bytes(), expected);
                            prop_assert_eq!(budget.refusal_count(), expected_refusals);
                        }
                        Err(refusal) => {
                            expected_refusals += 1;
                            prop_assert_eq!(budget.charged_bytes(), before_charged);
                            prop_assert_eq!(budget.refusal_count(), expected_refusals);
                            prop_assert_eq!(
                                refusal,
                                WorldMemoryBudgetRefusal {
                                    limit_bytes: limit,
                                    charged_bytes: before_charged,
                                    requested_bytes: bytes,
                                }
                            );
                            let expected_deficit = before_charged
                                .saturating_add(bytes)
                                .saturating_sub(limit);
                            prop_assert_eq!(refusal.deficit_bytes(), expected_deficit);
                            prop_assert!(!refusal.to_string().is_empty());
                        }
                    }
                }
                BudgetOp::Release(bytes) => {
                    let before = budget.charged_bytes();
                    budget.release(bytes);
                    prop_assert_eq!(budget.charged_bytes(), before.saturating_sub(bytes));
                }
                BudgetOp::SetLimit(new_limit) => {
                    budget.set_limit_bytes(new_limit);
                    prop_assert_eq!(budget.limit_bytes(), new_limit);
                }
            }

            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prev_high_water = budget.high_water_bytes();

            prop_assert_eq!(
                budget.remaining_bytes(),
                budget.limit_bytes().saturating_sub(budget.charged_bytes())
            );
            prop_assert_eq!(
                budget.is_at_limit(),
                budget.charged_bytes() >= budget.limit_bytes()
            );
            prop_assert_eq!(budget.has_refusals(), budget.refusal_count() > 0);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.utilization_bps() <= budget.high_water_bps());
        }
    }

    #[test]
    fn journal_entry_charge_is_monotonic_and_saturates(a in any::<usize>(), b in any::<usize>()) {
        let ca = journal_entry_charge(a);
        let cb = journal_entry_charge(b);
        prop_assert!(ca >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if a <= b {
            prop_assert!(ca <= cb);
        }
    }

    #[test]
    fn profile_resolve_never_exceeds_hard_ceilings_and_round_trips_json(
        profile in arb_valid_profile(),
        burn_conc in 0usize..=64usize,
        per_acct in 0usize..=32usize,
    ) {
        prop_assert!(profile.validate().is_ok());

        let mut hard = RuntimeLimits::default();
        hard.guest_burn_concurrency = burn_conc;
        hard.guest_burn_per_account_concurrency = per_acct;

        let resolved = match profile.resolve(hard) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("resolve failed: {err}"))),
        };

        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
        prop_assert_eq!(resolved.guest_burn_concurrency, burn_conc);
        prop_assert_eq!(resolved.guest_burn_per_account_concurrency, per_acct);

        #[cfg(feature = "sandbox")]
        {
            prop_assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
            prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
            prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
            prop_assert!(resolved.sandbox.message_bytes <= hard.sandbox.message_bytes);
        }

        let encoded = serde_json::to_string(&profile)
            .map_err(|err| TestCaseError::fail(format!("encode profile failed: {err}")))?;
        let decoded: WorldExecutionProfile = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode profile failed: {err}")))?;
        prop_assert_eq!(decoded, profile);
    }

    #[test]
    fn profile_validate_rejects_below_floor_bounds(
        bad_wasm_mem in 0u64..(64 * 1024u64),
        bad_native_mem in 0u64..(16 * 1024 * 1024u64),
    ) {
        let cases = [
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
        for invalid in cases {
            prop_assert!(invalid.validate().is_err());
            prop_assert!(invalid.resolve(RuntimeLimits::default()).is_err());
        }
    }

    #[test]
    fn runtime_limits_from_args_accepts_in_range_and_scales_units(
        fuel in 1u64..=1_000_000_000u64,
        memory_mib in 1u64..=2048u64,
        message_kib in 1u64..=1024u64,
        native_memory_mib in 16u64..=65_536u64,
        native_cpu_secs in 1u64..=3_600u64,
        native_deadline_ms in 1u64..=600_000u64,
        total_memory_mib in 1u64..=65_536u64,
        burn_concurrency in 0usize..=128usize,
        per_account_concurrency in 0usize..=64usize,
    ) {
        let args = TestArgs {
            fuel,
            memory_mib,
            message_kib,
            native_memory_mib,
            native_cpu_secs,
            native_deadline_ms,
            total_memory_mib,
            burn_concurrency,
            per_account_concurrency,
        };
        let limits = match RuntimeLimits::from_args(&args) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("from_args failed: {err}"))),
        };
        prop_assert_eq!(limits.native.memory_bytes, native_memory_mib * 1024 * 1024);
        prop_assert_eq!(limits.native.cpu_seconds, native_cpu_secs);
        prop_assert_eq!(
            limits.native.call_deadline,
            Duration::from_millis(native_deadline_ms)
        );
        prop_assert_eq!(limits.total_memory_bytes, total_memory_mib * 1024 * 1024);
        prop_assert_eq!(limits.guest_burn_concurrency, burn_concurrency);
        prop_assert_eq!(
            limits.guest_burn_per_account_concurrency,
            per_account_concurrency
        );
        #[cfg(feature = "sandbox")]
        {
            prop_assert_eq!(limits.sandbox.module_bytes, MAX_WORLD_MODULE_BYTES);
            prop_assert_eq!(limits.sandbox.fuel, fuel);
            prop_assert_eq!(
                u64::try_from(limits.sandbox.memory_bytes).ok(),
                Some(memory_mib * 1024 * 1024)
            );
            prop_assert_eq!(
                u64::try_from(limits.sandbox.message_bytes).ok(),
                Some(message_kib * 1024)
            );
        }
    }
}

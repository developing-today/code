//! Property-based and boundary tests for `id_caps::world_limits`.
//!
//! Producer batch: `id-caps-world-limits-props-153350z-v1`
//! Refs #557, #1067, #3015, #3447.

use std::time::Duration;

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, NativeLimits, RuntimeLimits, SandboxLimits,
    WorldExecutionProfile, WorldLimitArgs, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

struct TestArgs {
    fuel: u64,
    memory_mib: u64,
    message_kib: u64,
    native_memory_mib: u64,
    native_cpu_secs: u64,
    native_deadline_ms: u64,
    total_memory_mib: u64,
    guest_burn_concurrency: usize,
    guest_burn_per_account_concurrency: usize,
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
        self.guest_burn_concurrency
    }
    fn world_guest_burn_per_account_concurrency(&self) -> usize {
        self.guest_burn_per_account_concurrency
    }
}

#[derive(Clone, Copy, Debug)]
enum BudgetOp {
    Charge(u64),
    Release(u64),
    SetLimit(u64),
}

fn arb_budget_op() -> impl Strategy<Value = BudgetOp> {
    prop_oneof![
        (0u64..=10_000).prop_map(BudgetOp::Charge),
        (0u64..=10_000).prop_map(BudgetOp::Release),
        (0u64..=10_000).prop_map(BudgetOp::SetLimit),
    ]
}

fn arb_valid_profile() -> impl Strategy<Value = WorldExecutionProfile> {
    (
        prop::option::of(1u64..=100_000_000),
        prop::option::of(64 * KIB..=256 * MIB),
        prop::option::of(1u64..=4 * MIB),
        prop::option::of(16 * MIB..=2 * 1024 * MIB),
        prop::option::of(1u64..=3600),
        prop::option::of(1u64..=120_000),
        prop::option::of(1u64..=4 * 1024 * MIB),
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
    /// Under arbitrary sequences of charges, releases, and live limit changes:
    /// - `high_water_bytes` is monotonically non-decreasing and `>= charged_bytes`.
    /// - `utilization_bps` and `high_water_bps` never exceed `10_000`.
    /// - Failed `try_charge` leaves `charged_bytes` unchanged, increments `refusal_count` by 1,
    ///   and reports an exact `deficit_bytes()`.
    /// - `remaining_bytes` equals `limit_bytes.saturating_sub(charged_bytes)`.
    #[test]
    fn memory_budget_invariants_hold_across_ops(
        initial_limit in 0u64..=10_000,
        ops in prop::collection::vec(arb_budget_op(), 0..=64),
    ) {
        let mut budget = WorldMemoryBudget::new(initial_limit);
        let mut prev_high_water = budget.high_water_bytes();
        let mut prev_refusals = budget.refusal_count();

        for op in ops {
            match op {
                BudgetOp::Charge(bytes) => {
                    let before_charged = budget.charged_bytes();
                    let limit = budget.limit_bytes();
                    let outcome = budget.try_charge(bytes);
                    match outcome {
                        Ok(()) => {
                            let expected = before_charged.checked_add(bytes);
                            prop_assert_eq!(expected, Some(budget.charged_bytes()));
                            prop_assert!(budget.charged_bytes() <= limit);
                            prop_assert_eq!(budget.refusal_count(), prev_refusals);
                        }
                        Err(refusal) => {
                            prop_assert_eq!(budget.charged_bytes(), before_charged);
                            prop_assert_eq!(budget.refusal_count(), prev_refusals + 1);
                            prop_assert_eq!(refusal.limit_bytes, limit);
                            prop_assert_eq!(refusal.charged_bytes, before_charged);
                            prop_assert_eq!(refusal.requested_bytes, bytes);
                            let expected_deficit =
                                before_charged.saturating_add(bytes).saturating_sub(limit);
                            prop_assert_eq!(refusal.deficit_bytes(), expected_deficit);
                            prop_assert!(budget.has_refusals());
                            prev_refusals += 1;
                        }
                    }
                }
                BudgetOp::Release(bytes) => {
                    let before_charged = budget.charged_bytes();
                    budget.release(bytes);
                    prop_assert_eq!(budget.charged_bytes(), before_charged.saturating_sub(bytes));
                }
                BudgetOp::SetLimit(new_limit) => {
                    budget.set_limit_bytes(new_limit);
                    prop_assert_eq!(budget.limit_bytes(), new_limit);
                }
            }

            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert_eq!(
                budget.remaining_bytes(),
                budget.limit_bytes().saturating_sub(budget.charged_bytes())
            );
            prop_assert_eq!(
                budget.is_at_limit(),
                budget.charged_bytes() >= budget.limit_bytes()
            );
            prev_high_water = budget.high_water_bytes();
        }
    }

    /// `WorldExecutionProfile::resolve` clamps every field beneath the server's hard limits
    /// and carries server-only burn concurrency bounds through unchanged.
    #[test]
    fn profile_resolve_clamps_beneath_hard_limits(
        profile in arb_valid_profile(),
        burn_conc in 0usize..=64,
        per_acct_conc in 0usize..=16,
    ) {
        let hard = RuntimeLimits {
            native: NativeLimits {
                memory_bytes: 256 * MIB,
                cpu_seconds: 30,
                call_deadline: Duration::from_millis(15_000),
            },
            total_memory_bytes: 512 * MIB,
            guest_burn_concurrency: burn_conc,
            guest_burn_per_account_concurrency: per_acct_conc,
            ..RuntimeLimits::default()
        };

        let resolved = profile.resolve(hard);
        prop_assert!(resolved.is_ok(), "valid profile failed resolve: {:?}", resolved.err());
        if let Ok(resolved) = resolved {
            prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
            prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
            prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert_eq!(resolved.guest_burn_concurrency, hard.guest_burn_concurrency);
            prop_assert_eq!(
                resolved.guest_burn_per_account_concurrency,
                hard.guest_burn_per_account_concurrency
            );

            #[cfg(feature = "sandbox")]
            {
                prop_assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
                prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
                prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
                prop_assert!(resolved.sandbox.message_bytes <= hard.sandbox.message_bytes);
            }
        }
    }

    /// `journal_entry_charge` never overflows and is monotonic in payload length.
    #[test]
    fn journal_entry_charge_monotonic_and_overflow_safe(a in 0usize..=1_000_000, b in 0usize..=1_000_000) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let c_lo = journal_entry_charge(lo);
        let c_hi = journal_entry_charge(hi);
        prop_assert!(c_lo >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(c_lo <= c_hi);
    }

    /// `RuntimeLimits::from_args` accepts all in-range CLI argument combinations.
    #[test]
    fn runtime_limits_from_args_accepts_valid_ranges(
        fuel in 1u64..=100_000_000,
        memory_mib in 1u64..=2048,
        message_kib in 1u64..=1024,
        native_memory_mib in 16u64..=65_536,
        native_cpu_secs in 1u64..=3600,
        native_deadline_ms in 1u64..=600_000,
        total_memory_mib in 1u64..=65_536,
        burn_conc in 0usize..=32,
        per_acct_conc in 0usize..=16,
    ) {
        let args = TestArgs {
            fuel,
            memory_mib,
            message_kib,
            native_memory_mib,
            native_cpu_secs,
            native_deadline_ms,
            total_memory_mib,
            guest_burn_concurrency: burn_conc,
            guest_burn_per_account_concurrency: per_acct_conc,
        };
        let res = RuntimeLimits::from_args(&args);
        prop_assert!(res.is_ok(), "valid args rejected: {:?}", res.err());
        if let Ok(limits) = res {
            prop_assert_eq!(limits.native.memory_bytes, native_memory_mib * MIB);
            prop_assert_eq!(limits.native.cpu_seconds, native_cpu_secs);
            prop_assert_eq!(limits.native.call_deadline, Duration::from_millis(native_deadline_ms));
            prop_assert_eq!(limits.total_memory_bytes, total_memory_mib * MIB);
            prop_assert_eq!(limits.guest_burn_concurrency, burn_conc);
            prop_assert_eq!(limits.guest_burn_per_account_concurrency, per_acct_conc);
        }
    }
}

#[test]
fn sandbox_limits_partial_eq_and_eq() {
    let a = SandboxLimits::default();
    let b = SandboxLimits::default();
    assert_eq!(a, b);
    let c = SandboxLimits {
        fuel: a.fuel + 1,
        ..a
    };
    assert_ne!(a, c);
}

#[test]
fn profile_validate_rejects_below_floor_values() {
    let zero_fuel = WorldExecutionProfile {
        wasm_fuel: Some(0),
        ..WorldExecutionProfile::default()
    };
    assert!(zero_fuel.validate().is_err());

    let tiny_wasm_mem = WorldExecutionProfile {
        wasm_memory_bytes: Some(64 * KIB - 1),
        ..WorldExecutionProfile::default()
    };
    assert!(tiny_wasm_mem.validate().is_err());

    let tiny_native_mem = WorldExecutionProfile {
        native_memory_bytes: Some(16 * MIB - 1),
        ..WorldExecutionProfile::default()
    };
    assert!(tiny_native_mem.validate().is_err());

    let zero_total = WorldExecutionProfile {
        total_memory_bytes: Some(0),
        ..WorldExecutionProfile::default()
    };
    assert!(zero_total.validate().is_err());
}

#[test]
fn memory_budget_overflow_charge_is_refused_without_panic() {
    let mut budget = WorldMemoryBudget::new(u64::MAX);
    assert!(budget.try_charge(100).is_ok());
    let refusal = budget.try_charge(u64::MAX);
    assert!(refusal.is_err());
    assert_eq!(budget.charged_bytes(), 100);
    assert_eq!(budget.refusal_count(), 1);
}

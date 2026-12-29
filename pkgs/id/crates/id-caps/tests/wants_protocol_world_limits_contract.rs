//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` execution
//! bounds, `WorldExecutionProfile`, `RuntimeLimits`, and `WorldMemoryBudget`
//! contract (`world_limits`, #20792, #20785, #28216).
//!
//! Covers Section 2b (`WorldLimits` Bounds & Defaults Contract):
//! - Policy constants and defaults (`MAX_WORLD_MODULE_BYTES`,
//!   `DEFAULT_WORLD_TOTAL_MEMORY_BYTES`, `WORLD_MEMORY_BASE_BYTES`,
//!   `JOURNAL_ENTRY_OVERHEAD_BYTES`, `SandboxLimits`, `NativeLimits`,
//!   `RuntimeLimits`, `WorldMemoryBudget`).
//! - `WorldMemoryBudget` atomic charging, overflow refusal, saturating
//!   release, `high_water_bytes` monotonicity, and `set_limit_bytes`.
//! - `WorldExecutionProfile` validation floors (64 KiB Wasm page, 16 MiB
//!   native address space, nonzero bounds), serde wire omissions, and
//!   ceiling-clamping semantics in `resolve`.
//! - `RuntimeLimits::from_args` exact inclusive range validation and
//!   defaulted `WorldLimitArgs` burn-concurrency methods.
//! - `ProviderBound::WorldLimit` parity in `PROVIDER_REGISTRY`.
//! - Property-based invariants (`proptest!`).

use std::time::Duration;

use id_caps::world_caps::{PROVIDER_REGISTRY, ProviderBound};
use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    NativeLimits, RuntimeLimits, SandboxLimits, WORLD_MEMORY_BASE_BYTES, WorldExecutionProfile,
    WorldLimitArgs, WorldMemoryBudget, WorldMemoryBudgetRefusal, journal_entry_charge,
};
use proptest::prelude::*;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

#[derive(Clone, Copy)]
struct TestLimitArgs {
    fuel: u64,
    memory_mib: u64,
    message_kib: u64,
    native_memory_mib: u64,
    native_cpu_secs: u64,
    native_deadline_ms: u64,
    total_memory_mib: u64,
}

impl Default for TestLimitArgs {
    fn default() -> Self {
        Self {
            fuel: 10_000_000,
            memory_mib: 16,
            message_kib: 1024,
            native_memory_mib: 256,
            native_cpu_secs: 10,
            native_deadline_ms: 10_000,
            total_memory_mib: 64,
        }
    }
}

impl WorldLimitArgs for TestLimitArgs {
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
}

#[test]
fn policy_constants_and_defaults_are_pinned() {
    assert_eq!(MAX_WORLD_MODULE_BYTES, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES, 64 * MIB);
    assert_eq!(WORLD_MEMORY_BASE_BYTES, 4 * KIB);
    assert_eq!(JOURNAL_ENTRY_OVERHEAD_BYTES, 64);

    let sandbox = SandboxLimits::default();
    assert_eq!(sandbox.module_bytes, 16 * 1024 * 1024);
    assert_eq!(sandbox.fuel, 10_000_000);
    assert_eq!(sandbox.memory_bytes, 16 * 1024 * 1024);
    assert_eq!(sandbox.message_bytes, 1024 * 1024);

    let native = NativeLimits::default();
    assert_eq!(native.memory_bytes, 256 * MIB);
    assert_eq!(native.cpu_seconds, 10);
    assert_eq!(native.call_deadline, Duration::from_secs(10));

    let runtime = RuntimeLimits::default();
    assert_eq!(runtime.total_memory_bytes, DEFAULT_WORLD_TOTAL_MEMORY_BYTES);
    assert_eq!(runtime.guest_burn_concurrency, 0);
    assert_eq!(runtime.guest_burn_per_account_concurrency, 0);
    #[cfg(feature = "sandbox")]
    {
        assert_eq!(runtime.sandbox.module_bytes, MAX_WORLD_MODULE_BYTES);
        assert_eq!(runtime.sandbox.fuel, sandbox.fuel);
        assert_eq!(runtime.sandbox.memory_bytes, sandbox.memory_bytes);
        assert_eq!(runtime.sandbox.message_bytes, sandbox.message_bytes);
    }

    let budget = WorldMemoryBudget::default();
    assert_eq!(budget.limit_bytes(), DEFAULT_WORLD_TOTAL_MEMORY_BYTES);
    assert_eq!(budget.charged_bytes(), 0);
    assert_eq!(budget.high_water_bytes(), 0);
    assert_eq!(budget.refusal_count(), 0);
}

#[test]
fn memory_budget_enforces_exact_cap_overflow_saturation_and_limit_lowering() {
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(
        journal_entry_charge(128),
        128 + JOURNAL_ENTRY_OVERHEAD_BYTES
    );
    assert!(journal_entry_charge(usize::MAX) >= JOURNAL_ENTRY_OVERHEAD_BYTES);

    let mut budget = WorldMemoryBudget::new(1_000);
    assert_eq!(budget.try_charge(600), Ok(()));
    assert_eq!(budget.try_charge(400), Ok(()));
    assert_eq!(budget.charged_bytes(), 1_000);
    assert_eq!(budget.high_water_bytes(), 1_000);

    let expected_refusal = WorldMemoryBudgetRefusal {
        limit_bytes: 1_000,
        charged_bytes: 1_000,
        requested_bytes: 1,
    };
    assert_eq!(budget.try_charge(1), Err(expected_refusal));
    assert_eq!(budget.refusal_count(), 1);
    assert_eq!(budget.charged_bytes(), 1_000);
    let display = expected_refusal.to_string();
    assert!(display.contains("1000"));
    assert!(display.contains('1'));

    // Overflowing charge fails closed without wrapping.
    let mut max_budget = WorldMemoryBudget::new(u64::MAX);
    assert_eq!(max_budget.try_charge(u64::MAX), Ok(()));
    assert!(max_budget.try_charge(1).is_err());
    assert_eq!(max_budget.charged_bytes(), u64::MAX);

    // Release saturates at zero and preserves high_water_bytes.
    budget.release(5_000);
    assert_eq!(budget.charged_bytes(), 0);
    assert_eq!(budget.high_water_bytes(), 1_000);

    // Lowering the limit applies to subsequent charges.
    budget.set_limit_bytes(500);
    assert_eq!(budget.limit_bytes(), 500);
    assert!(budget.try_charge(501).is_err());
    assert_eq!(budget.try_charge(500), Ok(()));
    assert_eq!(budget.high_water_bytes(), 1_000);
}

#[test]
fn execution_profile_validate_serde_and_resolve_enforce_floors_and_ceilings() {
    let empty = WorldExecutionProfile::default();
    assert!(empty.validate().is_ok());
    assert_eq!(serde_json::to_string(&empty).ok(), Some("{}".to_owned()));
    assert_eq!(
        serde_json::from_str::<WorldExecutionProfile>("{}").ok(),
        Some(empty)
    );

    // Exact floor rejections and acceptances.
    assert!(
        WorldExecutionProfile {
            wasm_fuel: Some(0),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            wasm_fuel: Some(1),
            ..empty
        }
        .validate()
        .is_ok()
    );
    assert!(
        WorldExecutionProfile {
            wasm_memory_bytes: Some(64 * KIB - 1),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            wasm_memory_bytes: Some(64 * KIB),
            ..empty
        }
        .validate()
        .is_ok()
    );
    assert!(
        WorldExecutionProfile {
            wasm_message_bytes: Some(0),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            native_memory_bytes: Some(16 * MIB - 1),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            native_memory_bytes: Some(16 * MIB),
            ..empty
        }
        .validate()
        .is_ok()
    );
    assert!(
        WorldExecutionProfile {
            native_cpu_seconds: Some(0),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            native_call_deadline_ms: Some(0),
            ..empty
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldExecutionProfile {
            total_memory_bytes: Some(0),
            ..empty
        }
        .validate()
        .is_err()
    );

    // Resolve clamps above hard ceilings and carries server-only concurrency bounds unchanged.
    let hard = RuntimeLimits {
        guest_burn_concurrency: 7,
        guest_burn_per_account_concurrency: 3,
        ..RuntimeLimits::default()
    };

    let oversized = WorldExecutionProfile {
        wasm_fuel: Some(hard.total_memory_bytes.saturating_add(999_999_999)),
        wasm_memory_bytes: Some(1024 * MIB),
        wasm_message_bytes: Some(1024 * MIB),
        native_memory_bytes: Some(1024 * MIB),
        native_cpu_seconds: Some(999),
        native_call_deadline_ms: Some(999_999),
        total_memory_bytes: Some(1024 * MIB),
    };
    let resolved_res = oversized.resolve(hard);
    assert!(resolved_res.is_ok(), "oversized profile must clamp cleanly");
    if let Ok(resolved) = resolved_res {
        assert_eq!(resolved.total_memory_bytes, hard.total_memory_bytes);
        assert_eq!(resolved.native.memory_bytes, hard.native.memory_bytes);
        assert_eq!(resolved.native.cpu_seconds, hard.native.cpu_seconds);
        assert_eq!(resolved.native.call_deadline, hard.native.call_deadline);
        assert_eq!(resolved.guest_burn_concurrency, 7);
        assert_eq!(resolved.guest_burn_per_account_concurrency, 3);
        #[cfg(feature = "sandbox")]
        {
            assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
            assert_eq!(resolved.sandbox.fuel, hard.sandbox.fuel);
            assert_eq!(resolved.sandbox.memory_bytes, hard.sandbox.memory_bytes);
            assert_eq!(resolved.sandbox.message_bytes, hard.sandbox.message_bytes);
        }
    }
}

#[test]
fn runtime_limits_from_args_enforces_exact_cli_ranges() {
    let base = TestLimitArgs::default();
    assert_eq!(base.world_guest_burn_concurrency(), 0);
    assert_eq!(base.world_guest_burn_per_account_concurrency(), 0);
    assert!(RuntimeLimits::from_args(&base).is_ok());

    let min_valid = TestLimitArgs {
        fuel: 1,
        memory_mib: 1,
        message_kib: 1,
        native_memory_mib: 16,
        native_cpu_secs: 1,
        native_deadline_ms: 1,
        total_memory_mib: 1,
    };
    assert!(RuntimeLimits::from_args(&min_valid).is_ok());

    let max_valid = TestLimitArgs {
        fuel: u64::MAX,
        memory_mib: 2048,
        message_kib: 1024,
        native_memory_mib: 65_536,
        native_cpu_secs: 3_600,
        native_deadline_ms: 600_000,
        total_memory_mib: 65_536,
    };
    assert!(RuntimeLimits::from_args(&max_valid).is_ok());

    let invalid_cases = [
        TestLimitArgs { fuel: 0, ..base },
        TestLimitArgs {
            memory_mib: 0,
            ..base
        },
        TestLimitArgs {
            memory_mib: 2049,
            ..base
        },
        TestLimitArgs {
            message_kib: 0,
            ..base
        },
        TestLimitArgs {
            message_kib: 1025,
            ..base
        },
        TestLimitArgs {
            native_memory_mib: 15,
            ..base
        },
        TestLimitArgs {
            native_memory_mib: 65_537,
            ..base
        },
        TestLimitArgs {
            native_cpu_secs: 0,
            ..base
        },
        TestLimitArgs {
            native_deadline_ms: 0,
            ..base
        },
        TestLimitArgs {
            total_memory_mib: 0,
            ..base
        },
        TestLimitArgs {
            total_memory_mib: 65_537,
            ..base
        },
    ];
    for case in invalid_cases {
        assert!(RuntimeLimits::from_args(&case).is_err());
    }
}

#[test]
fn provider_registry_world_limit_bounds_are_registered() {
    for (cap, expected_limit) in [
        ("chat.say", "chat_bytes"),
        ("notify", "chat_bytes"),
        ("time.tick", "min_tick_ms"),
    ] {
        let manifest = PROVIDER_REGISTRY.get(cap);
        assert!(manifest.is_some(), "provider {cap} must exist");
        if let Some(manifest) = manifest {
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::WorldLimit(expected_limit)),
                "provider {cap} must declare WorldLimit({expected_limit:?})"
            );
        }
    }
}

proptest! {
    #[test]
    fn prop_memory_budget_never_exceeds_limit_and_refusals_are_atomic(
        limit in 0u64..=100_000u64,
        ops in prop::collection::vec((any::<bool>(), 0u64..=50_000u64), 0..64),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_refusals = 0u64;
        for (is_charge, amount) in ops {
            if is_charge {
                let before_charged = budget.charged_bytes();
                let before_hw = budget.high_water_bytes();
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before_charged + amount);
                        prop_assert!(budget.charged_bytes() <= limit);
                        prop_assert!(budget.high_water_bytes() >= before_hw);
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, before_charged);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                        prop_assert_eq!(budget.charged_bytes(), before_charged);
                        prop_assert_eq!(budget.high_water_bytes(), before_hw);
                    }
                }
            } else {
                let before_hw = budget.high_water_bytes();
                budget.release(amount);
                prop_assert_eq!(budget.high_water_bytes(), before_hw);
            }
            prop_assert!(budget.charged_bytes() <= limit);
            prop_assert!(budget.high_water_bytes() <= limit);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }
    }

    #[test]
    fn prop_resolved_profile_never_exceeds_hard_limits(
        fuel in 1u64..=50_000_000u64,
        wasm_mem in (64 * KIB)..=(64 * MIB),
        wasm_msg in 1u64..=(8 * MIB),
        native_mem in (16 * MIB)..=(512 * MIB),
        native_cpu in 1u64..=100u64,
        native_deadline_ms in 1u64..=60_000u64,
        total_mem in 1u64..=(256 * MIB),
        hub_burn in 0usize..=16usize,
        acct_burn in 0usize..=8usize,
    ) {
        let hard = RuntimeLimits {
            guest_burn_concurrency: hub_burn,
            guest_burn_per_account_concurrency: acct_burn,
            ..RuntimeLimits::default()
        };

        let profile = WorldExecutionProfile {
            wasm_fuel: Some(fuel),
            wasm_memory_bytes: Some(wasm_mem),
            wasm_message_bytes: Some(wasm_msg),
            native_memory_bytes: Some(native_mem),
            native_cpu_seconds: Some(native_cpu),
            native_call_deadline_ms: Some(native_deadline_ms),
            total_memory_bytes: Some(total_mem),
        };
        let resolved = profile.resolve(hard);
        prop_assert!(resolved.is_ok());
        if let Ok(r) = resolved {
            prop_assert!(r.total_memory_bytes <= hard.total_memory_bytes);
            prop_assert!(r.native.memory_bytes <= hard.native.memory_bytes);
            prop_assert!(r.native.cpu_seconds <= hard.native.cpu_seconds);
            prop_assert!(r.native.call_deadline <= hard.native.call_deadline);
            prop_assert_eq!(r.guest_burn_concurrency, hub_burn);
            prop_assert_eq!(r.guest_burn_per_account_concurrency, acct_burn);
            #[cfg(feature = "sandbox")]
            {
                prop_assert_eq!(r.sandbox.module_bytes, hard.sandbox.module_bytes);
                prop_assert!(r.sandbox.fuel <= hard.sandbox.fuel);
                prop_assert!(r.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
                prop_assert!(r.sandbox.message_bytes <= hard.sandbox.message_bytes);
            }
        }
    }
}

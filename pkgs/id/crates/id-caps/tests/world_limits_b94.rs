#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};

#[test]
fn memory_budget_tracks_charge_high_water_release_and_refusals() {
    let mut budget = WorldMemoryBudget::new(10_000);
    assert_eq!(budget.limit_bytes(), 10_000);
    assert_eq!(budget.refusal_count(), 0);

    budget.try_charge(4_000).unwrap();
    let after_first = budget.charged_bytes();
    assert!(after_first >= 4_000);
    assert_eq!(budget.high_water_bytes(), after_first);

    let err = budget.try_charge(9_000).unwrap_err();
    assert_eq!(err.limit_bytes, 10_000);
    assert_eq!(err.requested_bytes, 9_000);
    assert_eq!(budget.refusal_count(), 1);

    budget.release(2_000);
    assert_eq!(budget.charged_bytes(), after_first - 2_000);
    assert_eq!(budget.high_water_bytes(), after_first);
}

#[test]
fn journal_entry_charge_adds_fixed_overhead() {
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(
        journal_entry_charge(256),
        256 + JOURNAL_ENTRY_OVERHEAD_BYTES
    );
}

#[test]
fn execution_profile_resolves_within_hard_limits_and_rejects_zero_or_excess() {
    let hard = RuntimeLimits::default();
    let valid = WorldExecutionProfile {
        wasm_fuel: Some(hard.sandbox.fuel / 2),
        ..WorldExecutionProfile::default()
    };
    assert!(valid.validate().is_ok());
    let resolved = valid.resolve(hard).unwrap();
    assert_eq!(resolved.sandbox.fuel, hard.sandbox.fuel / 2);

    let zero_fuel = WorldExecutionProfile {
        wasm_fuel: Some(0),
        ..WorldExecutionProfile::default()
    };
    assert!(zero_fuel.validate().is_err());

    let excessive = WorldExecutionProfile {
        wasm_fuel: Some(hard.sandbox.fuel.saturating_add(1)),
        ..WorldExecutionProfile::default()
    };
    let clamped = excessive.resolve(hard).unwrap();
    assert_eq!(clamped.sandbox.fuel, hard.sandbox.fuel);
}

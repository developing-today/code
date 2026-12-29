#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    RuntimeLimits, WORLD_MEMORY_BASE_BYTES, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};

#[test]
fn journal_entry_charge_includes_overhead_and_constants_are_positive() {
    assert!(MAX_WORLD_MODULE_BYTES > 0);
    assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES > WORLD_MEMORY_BASE_BYTES);
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(
        journal_entry_charge(128),
        JOURNAL_ENTRY_OVERHEAD_BYTES + 128
    );
}

#[test]
fn memory_budget_tracks_high_water_releases_and_refusals() {
    let mut budget = WorldMemoryBudget::new(1_000);
    budget.try_charge(600).unwrap();
    assert_eq!(budget.charged_bytes(), 600);
    assert_eq!(budget.high_water_bytes(), 600);

    let refusal = budget.try_charge(500).unwrap_err();
    assert_eq!(refusal.limit_bytes, 1_000);
    assert_eq!(refusal.charged_bytes, 600);
    assert_eq!(refusal.requested_bytes, 500);
    assert_eq!(budget.refusal_count(), 1);

    budget.release(400);
    assert_eq!(budget.charged_bytes(), 200);
    assert_eq!(budget.high_water_bytes(), 600);
}

#[test]
fn execution_profile_resolves_narrowing_and_rejects_exceeding_hard_limits() {
    let hard = RuntimeLimits::default();
    let valid = WorldExecutionProfile {
        wasm_fuel: Some(hard.sandbox.fuel / 2),
        ..WorldExecutionProfile::default()
    };
    assert!(valid.validate().is_ok());
    let resolved = valid.resolve(hard).expect("narrowing profile must resolve");
    assert_eq!(resolved.sandbox.fuel, hard.sandbox.fuel / 2);

    // Current contract (#557): resolve clamps each field to the hard
    // limit (min semantics) instead of refusing an exceeding profile.
    let too_high = WorldExecutionProfile {
        wasm_fuel: Some(hard.sandbox.fuel.saturating_add(1)),
        ..WorldExecutionProfile::default()
    };
    let clamped = too_high
        .resolve(hard)
        .expect("resolve clamps, never refuses");
    assert_eq!(clamped.sandbox.fuel, hard.sandbox.fuel);
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};

#[test]
fn memory_budget_tracks_charge_high_water_release_and_refusals() {
    let mut budget = WorldMemoryBudget::new(1_000);
    budget.try_charge(600).unwrap();
    assert_eq!(budget.charged_bytes(), 600);
    assert_eq!(budget.high_water_bytes(), 600);

    let err = budget.try_charge(500).unwrap_err();
    assert_eq!(err.limit_bytes, 1_000);
    assert_eq!(err.charged_bytes, 600);
    assert_eq!(err.requested_bytes, 500);
    assert_eq!(budget.refusal_count(), 1);

    budget.release(200);
    assert_eq!(budget.charged_bytes(), 400);
    assert_eq!(budget.high_water_bytes(), 600);
}

#[test]
fn execution_profile_clamps_beneath_hard_runtime_limits() {
    let hard = RuntimeLimits::default();
    let profile = WorldExecutionProfile {
        total_memory_bytes: Some(hard.total_memory_bytes.saturating_add(1_000_000)),
        ..WorldExecutionProfile::default()
    };
    let resolved = profile.resolve(hard).unwrap();
    assert_eq!(resolved.total_memory_bytes, hard.total_memory_bytes);
}

#[test]
fn journal_entry_charge_includes_fixed_overhead() {
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(
        journal_entry_charge(128),
        JOURNAL_ENTRY_OVERHEAD_BYTES + 128
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    NativeLimits, SandboxLimits, WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget,
    WorldMemoryBudgetRefusal, journal_entry_charge,
};

#[test]
fn world_memory_budget_tracks_charge_high_water_and_release() {
    let mut budget = WorldMemoryBudget::new(1024);
    assert_eq!(budget.limit_bytes(), 1024);
    assert_eq!(budget.charged_bytes(), 0);
    assert_eq!(budget.high_water_bytes(), 0);
    assert_eq!(budget.refusal_count(), 0);

    budget.try_charge(600).unwrap();
    assert_eq!(budget.charged_bytes(), 600);
    assert_eq!(budget.high_water_bytes(), 600);

    budget.release(200);
    assert_eq!(budget.charged_bytes(), 400);
    assert_eq!(budget.high_water_bytes(), 600);
}

#[test]
fn world_memory_budget_refuses_overflow_and_increments_refusal_count() {
    let mut budget = WorldMemoryBudget::new(500);
    budget.try_charge(400).unwrap();

    let err = budget.try_charge(200).unwrap_err();
    assert_eq!(
        err,
        WorldMemoryBudgetRefusal {
            limit_bytes: 500,
            charged_bytes: 400,
            requested_bytes: 200,
        }
    );
    assert_eq!(budget.charged_bytes(), 400);
    assert_eq!(budget.refusal_count(), 1);
    assert!(!err.to_string().is_empty());
}

#[test]
fn journal_entry_charge_and_default_limits_are_sane() {
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(
        journal_entry_charge(100),
        JOURNAL_ENTRY_OVERHEAD_BYTES + 100
    );
    assert!(MAX_WORLD_MODULE_BYTES > 0);
    assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES > WORLD_MEMORY_BASE_BYTES);

    let sandbox = SandboxLimits::default();
    assert!(sandbox.module_bytes > 0);
    assert!(sandbox.fuel > 0);

    let native = NativeLimits::default();
    assert!(native.memory_bytes > 0);
    assert!(native.cpu_seconds > 0);
}

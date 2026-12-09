#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, WorldMemoryBudgetRefusal, journal_entry_charge,
};

#[test]
fn world_memory_budget_tracks_charge_high_water_and_release() {
    let mut budget = WorldMemoryBudget::new(10_000);
    assert_eq!(budget.limit_bytes(), 10_000);
    assert_eq!(budget.charged_bytes(), WORLD_MEMORY_BASE_BYTES);

    budget.try_charge(2_000).expect("within budget");
    let peak = budget.high_water_bytes();
    assert_eq!(peak, WORLD_MEMORY_BASE_BYTES + 2_000);

    budget.release(1_000);
    assert_eq!(budget.charged_bytes(), WORLD_MEMORY_BASE_BYTES + 1_000);
    assert_eq!(budget.high_water_bytes(), peak);
}

#[test]
fn world_memory_budget_refuses_over_limit_and_counts_refusals() {
    let mut budget = WorldMemoryBudget::new(WORLD_MEMORY_BASE_BYTES + 500);
    let err = budget
        .try_charge(501)
        .expect_err("exceeding budget must refuse");
    assert_eq!(
        err,
        WorldMemoryBudgetRefusal {
            limit_bytes: WORLD_MEMORY_BASE_BYTES + 500,
            charged_bytes: WORLD_MEMORY_BASE_BYTES,
            requested_bytes: 501,
        }
    );
    assert_eq!(budget.refusal_count(), 1);
    assert!(!err.to_string().is_empty());
}

#[test]
fn journal_entry_charge_adds_overhead_and_constants_hold() {
    assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(journal_entry_charge(128), 128 + JOURNAL_ENTRY_OVERHEAD_BYTES);
    assert_eq!(MAX_WORLD_MODULE_BYTES, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES, 64 * 1024 * 1024);
}

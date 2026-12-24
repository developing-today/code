#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    RuntimeLimits, WORLD_MEMORY_BASE_BYTES, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};

#[test]
fn memory_budget_tracks_charge_high_water_release_and_refusals() {
    assert!(MAX_WORLD_MODULE_BYTES > 0);
    assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES >= WORLD_MEMORY_BASE_BYTES);
    assert_eq!(
        journal_entry_charge(100),
        JOURNAL_ENTRY_OVERHEAD_BYTES + 100
    );

    let mut budget = WorldMemoryBudget::new(1_000);
    assert_eq!(budget.limit_bytes(), 1_000);
    assert_eq!(budget.charged_bytes(), 0);
    assert_eq!(budget.high_water_bytes(), 0);
    assert_eq!(budget.refusal_count(), 0);

    budget.try_charge(400).unwrap();
    budget.try_charge(300).unwrap();
    assert_eq!(budget.charged_bytes(), 700);
    assert_eq!(budget.high_water_bytes(), 700);

    let err = budget.try_charge(400).unwrap_err();
    assert_eq!(err.limit_bytes, 1_000);
    assert_eq!(err.charged_bytes, 700);
    assert_eq!(err.requested_bytes, 400);
    assert_eq!(budget.refusal_count(), 1);

    budget.release(500);
    assert_eq!(budget.charged_bytes(), 200);
    assert_eq!(budget.high_water_bytes(), 700);

    budget.set_limit_bytes(2_000);
    assert_eq!(budget.limit_bytes(), 2_000);
}

#[test]
fn execution_profile_validate_and_resolve_respects_hard_limits() {
    let hard = RuntimeLimits::default();
    let profile = WorldExecutionProfile {
        wasm_fuel: Some(1_000),
        wasm_memory_bytes: Some(1024 * 1024),
        wasm_message_bytes: Some(4096),
        native_memory_bytes: Some(hard.native.memory_bytes / 2),
        native_cpu_seconds: Some(1),
        native_call_deadline_ms: Some(500),
        total_memory_bytes: Some(hard.total_memory_bytes / 2),
    };
    profile.validate().unwrap();
    let resolved = profile.resolve(hard.clone()).unwrap();
    assert_eq!(resolved.total_memory_bytes, hard.total_memory_bytes / 2);

    let zero_profile = WorldExecutionProfile {
        wasm_fuel: Some(0),
        wasm_memory_bytes: None,
        wasm_message_bytes: None,
        native_memory_bytes: None,
        native_cpu_seconds: None,
        native_call_deadline_ms: None,
        total_memory_bytes: None,
    };
    assert!(zero_profile.validate().is_err());
}

//! Integration regression tests for `id_worlds::runtime_memo` (#18747).
//!
//! Verifies domain-separated `RuntimeMemoKey` derivation, entrypoint syntax
//! boundaries, `RuntimeMemoRecord` fuel-ceiling and payload-hash checks, and
//! `RuntimeMemoSlot` scope isolation, payload size limits, and clear/replace
//! invariants.

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSlot,
    RuntimeMemoSlotError,
};

fn sample_input(scope_byte: u8, input_byte: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: [scope_byte; 32],
        program: [0x11; 32],
        runtime_profile: [0x22; 32],
        state: [0x33; 32],
        input: [input_byte; 32],
    }
}

#[test]
fn memo_key_validates_entrypoint_boundaries_and_separates_all_fields() {
    let base = sample_input(1, 10);

    // Invalid entrypoints: empty, >64 bytes, whitespace, or non-portable punctuation.
    assert_eq!(
        RuntimeMemoKey::derive(base, ""),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    let long_name = "a".repeat(65);
    assert_eq!(
        RuntimeMemoKey::derive(base, &long_name),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    assert_eq!(
        RuntimeMemoKey::derive(base, "render main"),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    assert_eq!(
        RuntimeMemoKey::derive(base, "render$main"),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );

    // Exact 64-byte portable ASCII entrypoint succeeds.
    let exact_max = "a".repeat(64);
    let k_max = RuntimeMemoKey::derive(base, &exact_max);
    assert!(k_max.is_ok());

    let k1 = RuntimeMemoKey::derive(base, "app/view:v1_0-main.roc");
    let k2 = RuntimeMemoKey::derive(base, "app/view:v1_0-main.roc");
    let k_other_scope = RuntimeMemoKey::derive(sample_input(2, 10), "app/view:v1_0-main.roc");
    let k_other_input = RuntimeMemoKey::derive(sample_input(1, 11), "app/view:v1_0-main.roc");
    let k_other_entry = RuntimeMemoKey::derive(base, "app/view:v2_0-main.roc");

    assert!(
        k1.is_ok()
            && k2.is_ok()
            && k_other_scope.is_ok()
            && k_other_input.is_ok()
            && k_other_entry.is_ok()
    );
    if let (Ok(a), Ok(b), Ok(s), Ok(i), Ok(e)) =
        (k1, k2, k_other_scope, k_other_input, k_other_entry)
    {
        assert_eq!(a, b);
        assert_eq!(a.bytes(), b.bytes());
        assert_ne!(a, s);
        assert_ne!(a, i);
        assert_ne!(a, e);
    }
}

#[test]
fn memo_record_enforces_call_identity_fuel_ceiling_and_payload_integrity() {
    let Ok(call_a) = RuntimeMemoKey::derive(sample_input(1, 1), "tick") else {
        assert!(false, "expected valid key");
        return;
    };
    let Ok(call_b) = RuntimeMemoKey::derive(sample_input(1, 2), "tick") else {
        assert!(false, "expected valid key");
        return;
    };

    let payload = b"deterministic-frame-output";
    let record = RuntimeMemoRecord::from_execution(call_a, 500, payload);
    assert_eq!(record.call(), call_a);
    assert_eq!(record.fuel_spent(), 500);

    // Exact ceiling and higher ceiling pass; lower ceiling fails.
    assert_eq!(record.verify(call_a, 500, payload), Ok(()));
    assert_eq!(record.verify(call_a, 1_000, payload), Ok(()));
    assert_eq!(
        record.verify(call_a, 499, payload),
        Err(RuntimeMemoError::FuelCeiling)
    );

    // Wrong call identity and tampered bytes fail closed.
    assert_eq!(
        record.verify(call_b, 1_000, payload),
        Err(RuntimeMemoError::WrongCall)
    );
    assert_eq!(
        record.verify(call_a, 1_000, b"tampered-frame-output"),
        Err(RuntimeMemoError::ResultMismatch)
    );
}

#[test]
fn memo_slot_enforces_scope_size_limits_and_lookup_invariants() {
    let scope = [7_u8; 32];
    let mut slot = RuntimeMemoSlot::new(scope, 16);
    assert!(slot.is_empty());
    assert_eq!(slot.retained_bytes(), 0);
    assert_eq!(slot.max_result_bytes(), 16);

    let in_scope = sample_input(7, 1);
    let other_call = sample_input(7, 2);
    let wrong_scope = sample_input(8, 1);

    // Wrong scope is refused on both store and lookup.
    assert_eq!(
        slot.store_execution(wrong_scope, "step", 10, b"ok"),
        Err(RuntimeMemoSlotError::WrongScope)
    );
    assert_eq!(
        slot.lookup(wrong_scope, "step", 100),
        Err(RuntimeMemoSlotError::WrongScope)
    );

    // Oversized result (> 16 bytes) is refused and leaves slot empty.
    assert_eq!(
        slot.store_execution(in_scope, "step", 10, &[0_u8; 17]),
        Err(RuntimeMemoSlotError::ResultTooLarge)
    );
    assert!(slot.is_empty());

    // Exact 16-byte result succeeds and can be looked up under sufficient fuel.
    let exact_bytes = [0xAB_u8; 16];
    assert_eq!(
        slot.store_execution(in_scope, "step", 250, &exact_bytes),
        Ok(())
    );
    assert!(!slot.is_empty());
    assert_eq!(slot.retained_bytes(), 16);

    assert_eq!(
        slot.lookup(in_scope, "step", 250),
        Ok(Some(exact_bytes.as_slice()))
    );
    assert_eq!(
        slot.lookup(in_scope, "step", 249),
        Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
    );

    // Different call in the same scope is a clean miss (Ok(None)).
    assert_eq!(slot.lookup(other_call, "step", 500), Ok(None));

    // Clear resets entry while preserving scope and max_result_bytes.
    slot.clear();
    assert!(slot.is_empty());
    assert_eq!(slot.retained_bytes(), 0);
    assert_eq!(slot.max_result_bytes(), 16);
    assert_eq!(slot.lookup(in_scope, "step", 500), Ok(None));
}

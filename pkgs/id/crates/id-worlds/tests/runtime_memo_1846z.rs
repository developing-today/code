#![allow(missing_docs)]

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};

fn sample_input(scope: u8, input_byte: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: [scope; 32],
        program: [0x11; 32],
        runtime_profile: [0x22; 32],
        state: [0x33; 32],
        input: [input_byte; 32],
    }
}

#[test]
fn key_derivation_validates_entrypoint_and_domain_separates_fields() {
    let base = sample_input(1, 10);

    // Invalid entrypoints rejected.
    assert_eq!(
        RuntimeMemoKey::derive(base, ""),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    assert_eq!(
        RuntimeMemoKey::derive(base, &"a".repeat(65)),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    assert_eq!(
        RuntimeMemoKey::derive(base, "bad space"),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );
    assert_eq!(
        RuntimeMemoKey::derive(base, "bad?query"),
        Err(RuntimeMemoError::InvalidEntrypoint)
    );

    // Portable ASCII up to 64 bytes accepted and deterministic.
    let valid_ep = "world/v1:render_frame-2.0";
    let k1 = RuntimeMemoKey::derive(base, valid_ep);
    let k2 = RuntimeMemoKey::derive(base, valid_ep);
    assert!(k1.is_ok());
    assert_eq!(k1, k2);
    assert!(RuntimeMemoKey::derive(base, &"x".repeat(64)).is_ok());

    // Changing any field or entrypoint produces a distinct 32-byte key.
    let Ok(key_base) = k1 else {
        assert!(k1.is_ok());
        return;
    };
    let mut diff_prog = base;
    diff_prog.program[0] ^= 0xff;
    let mut diff_profile = base;
    diff_profile.runtime_profile[0] ^= 0xff;
    let mut diff_state = base;
    diff_state.state[0] ^= 0xff;
    let mut diff_input = base;
    diff_input.input[0] ^= 0xff;
    let diff_scope = sample_input(2, 10);

    for other in [
        RuntimeMemoKey::derive(diff_scope, valid_ep),
        RuntimeMemoKey::derive(diff_prog, valid_ep),
        RuntimeMemoKey::derive(diff_profile, valid_ep),
        RuntimeMemoKey::derive(diff_state, valid_ep),
        RuntimeMemoKey::derive(diff_input, valid_ep),
        RuntimeMemoKey::derive(base, "world/v1:other"),
    ] {
        if let Ok(other_key) = other {
            assert_ne!(key_base.bytes(), other_key.bytes());
        } else {
            assert!(other.is_ok());
        }
    }
}

#[test]
fn record_verification_enforces_call_fuel_and_payload_integrity() {
    let Ok(k1) = RuntimeMemoKey::derive(sample_input(1, 1), "step") else {
        return;
    };
    let Ok(k2) = RuntimeMemoKey::derive(sample_input(1, 2), "step") else {
        return;
    };

    let record = RuntimeMemoRecord::from_execution(k1, 500, b"deterministic-out");
    assert_eq!(record.call(), k1);
    assert_eq!(record.fuel_spent(), 500);

    assert_eq!(record.verify(k1, 500, b"deterministic-out"), Ok(()));
    assert_eq!(record.verify(k1, 1000, b"deterministic-out"), Ok(()));
    assert_eq!(
        record.verify(k2, 1000, b"deterministic-out"),
        Err(RuntimeMemoError::WrongCall)
    );
    assert_eq!(
        record.verify(k1, 499, b"deterministic-out"),
        Err(RuntimeMemoError::FuelCeiling)
    );
    assert_eq!(
        record.verify(k1, 1000, b"tampered-out"),
        Err(RuntimeMemoError::ResultMismatch)
    );
}

#[test]
fn memo_slot_enforces_scope_size_and_fuel_ceiling() {
    let scope = [7u8; 32];
    let mut slot = RuntimeMemoSlot::new(scope, 16);
    assert!(slot.is_empty());
    assert_eq!(slot.retained_bytes(), 0);
    assert_eq!(slot.max_result_bytes(), 16);

    let in_scope = sample_input(7, 1);
    let other_call = sample_input(7, 2);
    let wrong_scope = sample_input(8, 1);

    assert_eq!(
        slot.store_execution(wrong_scope, "run", 10, b"ok"),
        Err(RuntimeMemoSlotError::WrongScope)
    );
    assert_eq!(
        slot.lookup(wrong_scope, "run", 100),
        Err(RuntimeMemoSlotError::WrongScope)
    );
    assert_eq!(
        slot.store_execution(in_scope, "run", 10, &[0u8; 17]),
        Err(RuntimeMemoSlotError::ResultTooLarge)
    );
    assert!(slot.is_empty());

    assert_eq!(
        slot.store_execution(in_scope, "run", 250, b"cached"),
        Ok(())
    );
    assert!(!slot.is_empty());
    assert_eq!(slot.retained_bytes(), 6);
    assert_eq!(
        slot.lookup(in_scope, "run", 250),
        Ok(Some(b"cached".as_slice()))
    );
    assert_eq!(slot.lookup(other_call, "run", 250), Ok(None));
    assert_eq!(
        slot.lookup(in_scope, "run", 249),
        Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
    );

    // Oversize store leaves prior entry intact.
    assert_eq!(
        slot.store_execution(other_call, "run", 10, &[1u8; 20]),
        Err(RuntimeMemoSlotError::ResultTooLarge)
    );
    assert_eq!(
        slot.lookup(in_scope, "run", 250),
        Ok(Some(b"cached".as_slice()))
    );

    slot.clear();
    assert!(slot.is_empty());
    assert_eq!(slot.retained_bytes(), 0);
}

#[test]
fn memo_set_enforces_entry_and_byte_budgets_without_eviction() {
    let scope = [3u8; 32];
    let mut set = RuntimeMemoSet::new(scope, 2, 10);
    assert!(set.is_empty());
    assert_eq!(set.len(), 0);
    assert_eq!(set.max_entries(), 2);
    assert_eq!(set.max_result_bytes(), 10);
    assert_eq!(set.remaining_entries(), 2);
    assert_eq!(set.remaining_bytes(), 10);

    let a = sample_input(3, 1);
    let b = sample_input(3, 2);
    let c = sample_input(3, 3);

    assert_eq!(set.store_execution(a, "eval", 100, b"1234"), Ok(()));
    assert_eq!(set.store_execution(b, "eval", 200, b"5678"), Ok(()));
    assert_eq!(set.len(), 2);
    assert_eq!(set.retained_bytes(), 8);
    assert_eq!(set.remaining_entries(), 0);
    assert_eq!(set.remaining_bytes(), 2);

    // Third distinct call hits EntryLimit without evicting a or b.
    assert_eq!(
        set.store_execution(c, "eval", 50, b"9"),
        Err(RuntimeMemoSetError::EntryLimit)
    );
    assert_eq!(set.lookup(a, "eval", 100), Ok(Some(b"1234".as_slice())));
    assert_eq!(set.lookup(b, "eval", 200), Ok(Some(b"5678".as_slice())));

    // Replacing a with 7 bytes (7 + 4 = 11 > 10) hits ByteLimit and preserves a.
    assert_eq!(
        set.store_execution(a, "eval", 100, b"1234567"),
        Err(RuntimeMemoSetError::ByteLimit)
    );
    assert_eq!(set.lookup(a, "eval", 100), Ok(Some(b"1234".as_slice())));

    // Replacing a with 2 bytes succeeds and updates byte accounting.
    assert_eq!(set.store_execution(a, "eval", 80, b"ab"), Ok(()));
    assert_eq!(set.retained_bytes(), 6);
    assert_eq!(set.remaining_bytes(), 4);

    assert_eq!(set.remove(a, "eval"), Ok(true));
    assert_eq!(set.remove(a, "eval"), Ok(false));
    assert_eq!(set.len(), 1);
    assert_eq!(set.retained_bytes(), 4);

    set.clear();
    assert!(set.is_empty());
    assert_eq!(set.retained_bytes(), 0);

    // Module ceiling clamps excessively large max_entries.
    let clamped = RuntimeMemoSet::new(scope, 100_000, 1024);
    assert_eq!(clamped.max_entries(), 4096);
}

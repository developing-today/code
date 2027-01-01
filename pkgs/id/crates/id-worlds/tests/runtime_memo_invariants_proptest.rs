//! Property-based tests for `id_worlds::runtime_memo` key derivation,
//! record verification, `RuntimeMemoSlot` scope/size/fuel enforcement, and
//! `RuntimeMemoSet` entry/byte budgets without eviction (`src/runtime_memo.rs`,
//! Refs #20785).

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_entrypoint() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{1,64}".prop_map(String::from)
}

fn make_input(
    visibility_scope: [u8; 32],
    program: [u8; 32],
    runtime_profile: [u8; 32],
    state: [u8; 32],
    input: [u8; 32],
) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope,
        program,
        runtime_profile,
        state,
        input,
    }
}

proptest! {
    #[test]
    fn key_derivation_is_deterministic_and_rejects_bad_entrypoints(
        scope in arb_bytes32(),
        prog in arb_bytes32(),
        prof in arb_bytes32(),
        state in arb_bytes32(),
        inp in arb_bytes32(),
        ep in arb_entrypoint(),
        bad_char in prop_oneof![Just(' '), Just('\n'), Just('!'), Just('?'), Just('@')],
    ) {
        let memo_input = make_input(scope, prog, prof, state, inp);
        let k1 = RuntimeMemoKey::derive(memo_input, &ep);
        let k2 = RuntimeMemoKey::derive(memo_input, &ep);
        prop_assert!(k1.is_ok());
        prop_assert_eq!(k1, k2);

        // Empty, >64 bytes, or non-portable ASCII characters are rejected.
        prop_assert_eq!(
            RuntimeMemoKey::derive(memo_input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let too_long = "a".repeat(65);
        prop_assert_eq!(
            RuntimeMemoKey::derive(memo_input, &too_long),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let bad_ep = format!("ok{bad_char}bad");
        prop_assert_eq!(
            RuntimeMemoKey::derive(memo_input, &bad_ep),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    #[test]
    fn record_verify_enforces_call_fuel_and_result_bytes(
        scope in arb_bytes32(),
        prog in arb_bytes32(),
        prof in arb_bytes32(),
        state_a in arb_bytes32(),
        state_b in arb_bytes32(),
        inp in arb_bytes32(),
        ep in arb_entrypoint(),
        fuel_spent in 1u64..100_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(state_a != state_b);
        let call_a = match RuntimeMemoKey::derive(make_input(scope, prog, prof, state_a, inp), &ep) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("derive failed: {err:?}"))),
        };
        let call_b = match RuntimeMemoKey::derive(make_input(scope, prog, prof, state_b, inp), &ep) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("derive failed: {err:?}"))),
        };

        let record = RuntimeMemoRecord::from_execution(call_a, fuel_spent, &payload);
        prop_assert_eq!(record.call(), call_a);
        prop_assert_eq!(record.fuel_spent(), fuel_spent);

        // Exact call + sufficient fuel + exact payload succeeds.
        prop_assert_eq!(record.verify(call_a, fuel_spent, &payload), Ok(()));
        // Wrong call fails with WrongCall.
        prop_assert_eq!(
            record.verify(call_b, fuel_spent, &payload),
            Err(RuntimeMemoError::WrongCall)
        );
        // Fuel ceiling below spent fails with FuelCeiling.
        prop_assert_eq!(
            record.verify(call_a, fuel_spent.saturating_sub(1), &payload),
            Err(RuntimeMemoError::FuelCeiling)
        );
        // Flipped payload byte fails with ResultMismatch.
        let mut tampered = payload;
        if let Some(first) = tampered.first_mut() {
            *first ^= 0xff;
        }
        prop_assert_eq!(
            record.verify(call_a, fuel_spent, &tampered),
            Err(RuntimeMemoError::ResultMismatch)
        );
    }

    #[test]
    fn slot_enforces_scope_size_fuel_and_atomic_replacement(
        scope_a in arb_bytes32(),
        scope_b in arb_bytes32(),
        prog in arb_bytes32(),
        prof in arb_bytes32(),
        state in arb_bytes32(),
        inp in arb_bytes32(),
        ep in arb_entrypoint(),
        max_bytes in 8usize..64,
        fuel in 1u64..10_000,
    ) {
        prop_assume!(scope_a != scope_b);
        let mut slot = RuntimeMemoSlot::new(scope_a, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        let good_input = make_input(scope_a, prog, prof, state, inp);
        let wrong_scope_input = make_input(scope_b, prog, prof, state, inp);

        // Wrong scope refused on both store and lookup.
        prop_assert_eq!(
            slot.store_execution(wrong_scope_input, &ep, fuel, &[1, 2, 3]),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_scope_input, &ep, fuel),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let ok_bytes = vec![7u8; max_bytes];
        prop_assert_eq!(slot.store_execution(good_input, &ep, fuel, &ok_bytes), Ok(()));
        prop_assert!(!slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), max_bytes);
        prop_assert_eq!(slot.lookup(good_input, &ep, fuel), Ok(Some(ok_bytes.as_slice())));

        // Failed oversized replacement leaves prior entry intact.
        let too_big = vec![9u8; max_bytes.saturating_add(1)];
        prop_assert_eq!(
            slot.store_execution(good_input, &ep, fuel, &too_big),
            Err(RuntimeMemoSlotError::ResultTooLarge)
        );
        prop_assert_eq!(slot.lookup(good_input, &ep, fuel), Ok(Some(ok_bytes.as_slice())));

        // Clear drops retained bytes cleanly.
        slot.clear();
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
    }

    #[test]
    fn memo_set_tracks_entry_and_byte_budgets_without_evicting(
        scope in arb_bytes32(),
        prog in arb_bytes32(),
        prof in arb_bytes32(),
        state in arb_bytes32(),
        max_entries in 1usize..5,
        chunk_len in 4usize..20,
    ) {
        let byte_budget = max_entries.saturating_mul(chunk_len);
        let mut set = RuntimeMemoSet::new(scope, max_entries, byte_budget);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.max_entries(), max_entries);
        prop_assert_eq!(set.max_result_bytes(), byte_budget);
        prop_assert_eq!(set.remaining_entries(), max_entries);
        prop_assert_eq!(set.remaining_bytes(), byte_budget);

        let payload = vec![0x42u8; chunk_len];
        for idx in 0..max_entries {
            let mut inp = [0u8; 32];
            inp[0] = u8::try_from(idx).unwrap_or(0);
            let call = make_input(scope, prog, prof, state, inp);
            prop_assert_eq!(set.store_execution(call, "run", 10, &payload), Ok(()));
        }
        prop_assert_eq!(set.len(), max_entries);
        prop_assert_eq!(set.retained_bytes(), byte_budget);
        prop_assert_eq!(set.remaining_entries(), 0);
        prop_assert_eq!(set.remaining_bytes(), 0);

        // One more distinct call hits EntryLimit without evicting existing entries.
        let mut extra_inp = [0u8; 32];
        extra_inp[0] = u8::try_from(max_entries).unwrap_or(255);
        let extra_call = make_input(scope, prog, prof, state, extra_inp);
        prop_assert_eq!(
            set.store_execution(extra_call, "run", 10, &[]),
            Err(RuntimeMemoSetError::EntryLimit)
        );
        prop_assert_eq!(set.len(), max_entries);

        // Removing the first entry frees both its slot and its exact bytes.
        let first_call = make_input(scope, prog, prof, state, [0u8; 32]);
        prop_assert_eq!(set.remove(first_call, "run"), Ok(true));
        prop_assert_eq!(set.remove(first_call, "run"), Ok(false));
        prop_assert_eq!(set.remaining_entries(), 1);
        prop_assert_eq!(set.remaining_bytes(), chunk_len);

        // Inserting a payload 1 byte over remaining budget hits ByteLimit.
        let over_budget = vec![0x11u8; chunk_len.saturating_add(1)];
        prop_assert_eq!(
            set.store_execution(extra_call, "run", 10, &over_budget),
            Err(RuntimeMemoSetError::ByteLimit)
        );
        prop_assert_eq!(set.store_execution(extra_call, "run", 10, &payload), Ok(()));
        prop_assert_eq!(set.retained_bytes(), byte_budget);

        set.clear();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.retained_bytes(), 0);
    }
}

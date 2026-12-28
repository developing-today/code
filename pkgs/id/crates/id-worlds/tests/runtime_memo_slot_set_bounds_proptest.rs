//! Property-based tests for `runtime_memo` key derivation, entrypoint validation,
//! `RuntimeMemoRecord` verification, `RuntimeMemoSlot` scope/payload bounds,
//! and `RuntimeMemoSet` entry/byte accounting and pushback.
//!
//! Refs #20785.

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn make_input(scope: [u8; 32], seed: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: scope,
        program: [seed; 32],
        runtime_profile: [seed.wrapping_add(1); 32],
        state: [seed.wrapping_add(2); 32],
        input: [seed.wrapping_add(3); 32],
    }
}

fn valid_entrypoint_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_.:/-]{1,64}"
}

proptest! {
    #[test]
    fn entrypoint_validation_accepts_portable_ascii_and_rejects_empty_or_oversize(
        scope in prop::array::uniform32(any::<u8>()),
        seed in any::<u8>(),
        valid_ep in valid_entrypoint_strategy(),
        extra_len in 65_usize..=100_usize,
        bad_char in prop::sample::select(vec![' ', '\t', '\n', '@', '#', '!', '$', '\\', '?']),
    ) {
        let input = make_input(scope, seed);
        let k1 = RuntimeMemoKey::derive(input, &valid_ep);
        let k2 = RuntimeMemoKey::derive(input, &valid_ep);
        prop_assert!(k1.is_ok());
        prop_assert_eq!(k1, k2);

        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let too_long = "a".repeat(extra_len);
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &too_long),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let bad_ep = format!("ep{bad_char}name");
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &bad_ep),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    #[test]
    fn record_verify_enforces_call_fuel_and_payload_integrity(
        scope in prop::array::uniform32(any::<u8>()),
        seed_a in any::<u8>(),
        fuel_spent in 1_u64..=u64::MAX,
        ceiling in 0_u64..=u64::MAX,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        ep in valid_entrypoint_strategy(),
    ) {
        let input_a = make_input(scope, seed_a);
        let input_b = make_input(scope, seed_a.wrapping_add(1));
        let Ok(key_a) = RuntimeMemoKey::derive(input_a, &ep) else {
            prop_assert!(false, "valid entrypoint derivation failed");
            return Ok(());
        };
        let Ok(key_b) = RuntimeMemoKey::derive(input_b, &ep) else {
            prop_assert!(false, "valid entrypoint derivation failed");
            return Ok(());
        };

        let record = RuntimeMemoRecord::from_execution(key_a, fuel_spent, &payload);
        prop_assert_eq!(record.call(), key_a);
        prop_assert_eq!(record.fuel_spent(), fuel_spent);

        // Wrong call is refused first.
        prop_assert_eq!(
            record.verify(key_b, u64::MAX, &payload),
            Err(RuntimeMemoError::WrongCall)
        );

        // Fuel ceiling check.
        let verify_res = record.verify(key_a, ceiling, &payload);
        if fuel_spent > ceiling {
            prop_assert_eq!(verify_res, Err(RuntimeMemoError::FuelCeiling));
        } else {
            prop_assert_eq!(verify_res, Ok(()));
        }

        // Tampered payload is refused when call and fuel match.
        let mut tampered = payload;
        if let Some(first) = tampered.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert_eq!(
            record.verify(key_a, fuel_spent, &tampered),
            Err(RuntimeMemoError::ResultMismatch)
        );
    }

    #[test]
    fn memo_slot_enforces_scope_size_limit_and_fuel_ceiling(
        scope in prop::array::uniform32(any::<u8>()),
        max_bytes in 0_usize..=128_usize,
        fuel_spent in 0_u64..=10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..160),
        ep in valid_entrypoint_strategy(),
    ) {
        let mut slot = RuntimeMemoSlot::new(scope, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        let mut wrong_scope = scope;
        wrong_scope[0] ^= 0x01;
        let wrong_input = make_input(wrong_scope, 1);
        prop_assert_eq!(
            slot.store_execution(wrong_input, &ep, fuel_spent, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert!(slot.is_empty());

        let valid_input = make_input(scope, 2);
        let store_res = slot.store_execution(valid_input, &ep, fuel_spent, &payload);
        if payload.len() > max_bytes {
            prop_assert_eq!(store_res, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
        } else {
            prop_assert_eq!(store_res, Ok(()));
            prop_assert!(!slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), payload.len());
            prop_assert_eq!(
                slot.lookup(valid_input, &ep, fuel_spent),
                Ok(Some(payload.as_slice()))
            );
            // Different call in same scope is a miss, never returns stored bytes.
            let other_input = make_input(scope, 3);
            prop_assert_eq!(slot.lookup(other_input, &ep, u64::MAX), Ok(None));

            if fuel_spent > 0 {
                prop_assert_eq!(
                    slot.lookup(valid_input, &ep, fuel_spent - 1),
                    Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
                );
            }
            slot.clear();
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), 0);
        }
    }

    #[test]
    fn memo_set_tracks_entries_bytes_replacement_and_removal_without_eviction(
        scope in prop::array::uniform32(any::<u8>()),
        max_entries in 0_usize..=6_usize,
        max_bytes in 0_usize..=128_usize,
        ops in prop::collection::vec(
            (0_u8..=8_u8, prop::collection::vec(any::<u8>(), 0..48), 0_u64..=500_u64),
            1..20,
        ),
    ) {
        let mut set = RuntimeMemoSet::new(scope, max_entries, max_bytes);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.max_entries(), max_entries);
        prop_assert_eq!(set.max_result_bytes(), max_bytes);

        let mut stored_seeds = Vec::new();
        for (seed, payload, fuel) in ops {
            let input = make_input(scope, seed);
            let prev_len = set.len();
            let prev_bytes = set.retained_bytes();
            let res = set.store_execution(input, "step", fuel, &payload);
            match res {
                Ok(()) => {
                    prop_assert!(set.len() <= max_entries);
                    prop_assert!(set.retained_bytes() <= max_bytes);
                    prop_assert_eq!(
                        set.lookup(input, "step", fuel),
                        Ok(Some(payload.as_slice()))
                    );
                    if !stored_seeds.contains(&seed) {
                        stored_seeds.push(seed);
                    }
                }
                Err(RuntimeMemoSetError::EntryLimit) => {
                    prop_assert_eq!(set.len(), prev_len);
                    prop_assert_eq!(set.retained_bytes(), prev_bytes);
                    prop_assert_eq!(set.remaining_entries(), 0);
                }
                Err(RuntimeMemoSetError::ByteLimit) => {
                    prop_assert_eq!(set.len(), prev_len);
                    prop_assert_eq!(set.retained_bytes(), prev_bytes);
                }
                Err(other) => {
                    prop_assert!(false, "unexpected RuntimeMemoSetError: {:?}", other);
                }
            }
            prop_assert_eq!(set.remaining_entries(), max_entries.saturating_sub(set.len()));
            prop_assert_eq!(set.remaining_bytes(), max_bytes.saturating_sub(set.retained_bytes()));
        }

        // Remove every stored seed and verify exact accounting returns to zero.
        for seed in stored_seeds {
            let input = make_input(scope, seed);
            let removed = set.remove(input, "step");
            prop_assert_eq!(removed, Ok(true));
            prop_assert_eq!(set.remove(input, "step"), Ok(false));
        }
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.retained_bytes(), 0);
        prop_assert_eq!(set.remaining_bytes(), max_bytes);
    }
}

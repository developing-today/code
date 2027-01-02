//! Property-based invariant tests for `id_worlds::runtime_memo` (`Refs #20785`).
//!
//! Exercises `RuntimeMemoKey::derive` entrypoint validation and input-field
//! sensitivity, `RuntimeMemoRecord::verify` error precedence (`WrongCall` >
//! `FuelCeiling` > `ResultMismatch`), `RuntimeMemoSlot` scope/payload-limit/clear
//! semantics, and `RuntimeMemoSet` entry/byte budget accounting, in-place
//! overwrite byte-delta semantics, and cap clamping.

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    proptest::array::uniform32(any::<u8>())
}

fn arb_input() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        arb_bytes32(),
        arb_bytes32(),
        arb_bytes32(),
        arb_bytes32(),
        arb_bytes32(),
    )
        .prop_map(
            |(visibility_scope, program, runtime_profile, state, input)| RuntimeMemoInput {
                visibility_scope,
                program,
                runtime_profile,
                state,
                input,
            },
        )
}

fn arb_valid_entrypoint() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{1,64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_key_derive_deterministic_and_rejects_empty_or_oversize_entrypoint(
        input in arb_input(),
        ep in arb_valid_entrypoint(),
        extra_len in 65_usize..100,
    ) {
        let Ok(k1) = RuntimeMemoKey::derive(input, &ep) else {
            prop_assert!(false, "valid ASCII entrypoint <= 64 bytes must derive");
            return Ok(());
        };
        let Ok(k2) = RuntimeMemoKey::derive(input, &ep) else {
            prop_assert!(false, "second derive must also succeed");
            return Ok(());
        };
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1.bytes(), k2.bytes());

        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let too_long = "a".repeat(extra_len);
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &too_long),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, "bad space"),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    #[test]
    fn prop_key_derive_sensitive_to_every_input_field(
        input in arb_input(),
        ep in arb_valid_entrypoint(),
        byte_idx in 0_usize..32,
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let Ok(base) = RuntimeMemoKey::derive(input, &ep) else {
            prop_assert!(false, "base derive must succeed");
            return Ok(());
        };

        let mut mod_scope = input;
        mod_scope.visibility_scope[byte_idx] ^= xor_mask;
        prop_assert_ne!(RuntimeMemoKey::derive(mod_scope, &ep), Ok(base));

        let mut mod_prog = input;
        mod_prog.program[byte_idx] ^= xor_mask;
        prop_assert_ne!(RuntimeMemoKey::derive(mod_prog, &ep), Ok(base));

        let mut mod_prof = input;
        mod_prof.runtime_profile[byte_idx] ^= xor_mask;
        prop_assert_ne!(RuntimeMemoKey::derive(mod_prof, &ep), Ok(base));

        let mut mod_state = input;
        mod_state.state[byte_idx] ^= xor_mask;
        prop_assert_ne!(RuntimeMemoKey::derive(mod_state, &ep), Ok(base));

        let mut mod_in = input;
        mod_in.input[byte_idx] ^= xor_mask;
        prop_assert_ne!(RuntimeMemoKey::derive(mod_in, &ep), Ok(base));
    }

    #[test]
    fn prop_record_verify_error_precedence_wrong_call_fuel_then_result(
        input in arb_input(),
        ep1 in "[a-z]{1,12}",
        ep2 in "[A-Z]{1,12}",
        fuel_spent in 1_u64..100_000,
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        tamper_byte in any::<u8>(),
    ) {
        let (Ok(k1), Ok(k2)) = (
            RuntimeMemoKey::derive(input, &ep1),
            RuntimeMemoKey::derive(input, &ep2),
        ) else {
            prop_assert!(false, "distinct ASCII entrypoints must derive");
            return Ok(());
        };
        let record = RuntimeMemoRecord::from_execution(k1, fuel_spent, &payload);
        prop_assert_eq!(record.call(), k1);
        prop_assert_eq!(record.fuel_spent(), fuel_spent);

        // Exact match at exact fuel ceiling succeeds.
        prop_assert_eq!(record.verify(k1, fuel_spent, &payload), Ok(()));
        prop_assert_eq!(record.verify(k1, fuel_spent.saturating_add(1), &payload), Ok(()));

        let mut bad_payload = payload.clone();
        bad_payload.push(tamper_byte);

        // WrongCall beats both FuelCeiling and ResultMismatch.
        prop_assert_eq!(
            record.verify(k2, fuel_spent - 1, &bad_payload),
            Err(RuntimeMemoError::WrongCall)
        );
        // FuelCeiling beats ResultMismatch.
        prop_assert_eq!(
            record.verify(k1, fuel_spent - 1, &bad_payload),
            Err(RuntimeMemoError::FuelCeiling)
        );
        // ResultMismatch fires when call and fuel pass.
        prop_assert_eq!(
            record.verify(k1, fuel_spent, &bad_payload),
            Err(RuntimeMemoError::ResultMismatch)
        );
    }

    #[test]
    fn prop_memo_slot_scope_size_limit_and_clear_invariants(
        input in arb_input(),
        ep in arb_valid_entrypoint(),
        fuel_spent in 1_u64..10_000,
        max_bytes in 0_usize..64,
        payload in proptest::collection::vec(any::<u8>(), 0..96),
    ) {
        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        // Wrong scope is refused before touching slot state.
        let mut wrong_scope_input = input;
        wrong_scope_input.visibility_scope[0] ^= 0xFF;
        prop_assert_eq!(
            slot.store_execution(wrong_scope_input, &ep, fuel_spent, &[]),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_scope_input, &ep, fuel_spent),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let store_res = slot.store_execution(input, &ep, fuel_spent, &payload);
        if payload.len() > max_bytes {
            prop_assert_eq!(store_res, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), 0);
        } else {
            prop_assert_eq!(store_res, Ok(()));
            prop_assert!(!slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), payload.len());
            prop_assert_eq!(
                slot.lookup(input, &ep, fuel_spent),
                Ok(Some(payload.as_slice()))
            );
            prop_assert_eq!(
                slot.lookup(input, &ep, fuel_spent - 1),
                Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
            );

            slot.clear();
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), 0);
            prop_assert_eq!(slot.lookup(input, &ep, fuel_spent), Ok(None));
        }
    }

    #[test]
    fn prop_memo_set_budget_accounting_overwrite_and_remove(
        input in arb_input(),
        max_entries in 1_usize..6,
        max_bytes in 16_usize..128,
        p1 in proptest::collection::vec(any::<u8>(), 0..32),
        p2 in proptest::collection::vec(any::<u8>(), 0..32),
        p3 in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut set = RuntimeMemoSet::new(input.visibility_scope, max_entries, max_bytes);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.len(), 0);
        prop_assert_eq!(set.max_entries(), max_entries);
        prop_assert_eq!(set.max_result_bytes(), max_bytes);
        prop_assert_eq!(set.remaining_entries(), max_entries);
        prop_assert_eq!(set.remaining_bytes(), max_bytes);

        // First store under ep1.
        let r1 = set.store_execution(input, "ep1", 10, &p1);
        if p1.len() > max_bytes {
            prop_assert_eq!(r1, Err(RuntimeMemoSetError::ByteLimit));
            prop_assert_eq!(set.len(), 0);
            prop_assert_eq!(set.retained_bytes(), 0);
        } else {
            prop_assert_eq!(r1, Ok(()));
            prop_assert_eq!(set.len(), 1);
            prop_assert_eq!(set.retained_bytes(), p1.len());
            prop_assert_eq!(set.remaining_bytes(), max_bytes - p1.len());

            // Overwriting ep1 with p2 replaces its byte contribution (not additive).
            let r2 = set.store_execution(input, "ep1", 20, &p2);
            if p2.len() > max_bytes {
                prop_assert_eq!(r2, Err(RuntimeMemoSetError::ByteLimit));
                // Original entry remains intact on failed overwrite.
                prop_assert_eq!(set.retained_bytes(), p1.len());
                prop_assert_eq!(set.lookup(input, "ep1", 10), Ok(Some(p1.as_slice())));
            } else {
                prop_assert_eq!(r2, Ok(()));
                prop_assert_eq!(set.len(), 1);
                prop_assert_eq!(set.retained_bytes(), p2.len());
                prop_assert_eq!(set.lookup(input, "ep1", 20), Ok(Some(p2.as_slice())));

                // Distinct ep2 tests entry limit (when max_entries == 1) or byte limit.
                let r3 = set.store_execution(input, "ep2", 5, &p3);
                if max_entries == 1 {
                    prop_assert_eq!(r3, Err(RuntimeMemoSetError::EntryLimit));
                } else if p2.len() + p3.len() > max_bytes {
                    prop_assert_eq!(r3, Err(RuntimeMemoSetError::ByteLimit));
                } else {
                    prop_assert_eq!(r3, Ok(()));
                    prop_assert_eq!(set.len(), 2);
                    prop_assert_eq!(set.retained_bytes(), p2.len() + p3.len());
                    prop_assert_eq!(set.remove(input, "ep2"), Ok(true));
                    prop_assert_eq!(set.remove(input, "ep2"), Ok(false));
                    prop_assert_eq!(set.retained_bytes(), p2.len());
                }
            }
        }

        set.clear();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.retained_bytes(), 0);
        prop_assert_eq!(set.remaining_entries(), max_entries);
        prop_assert_eq!(set.remaining_bytes(), max_bytes);
    }

    #[test]
    fn prop_memo_set_clamps_max_entries_to_module_ceiling(
        scope in arb_bytes32(),
        requested in 4096_usize..100_000,
    ) {
        let set = RuntimeMemoSet::new(scope, requested, 1024);
        prop_assert_eq!(set.max_entries(), 4096);
    }
}

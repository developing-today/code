//! Property-based tests for [`id_worlds::runtime_memo`] (Refs #20785).

use std::collections::BTreeMap;

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn arb_digest() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_input() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        arb_digest(),
        arb_digest(),
        arb_digest(),
        arb_digest(),
        arb_digest(),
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
    "[A-Za-z0-9_.\\-:/]{1,64}"
}

#[derive(Debug, Clone)]
enum SetOp {
    Store {
        key_idx: u8,
        fuel: u64,
        payload: Vec<u8>,
    },
    Lookup {
        key_idx: u8,
        ceiling: u64,
    },
    Remove {
        key_idx: u8,
    },
    Clear,
}

fn arb_set_op() -> impl Strategy<Value = SetOp> {
    prop_oneof![
        (
            0u8..8,
            any::<u64>(),
            prop::collection::vec(any::<u8>(), 0..32)
        )
            .prop_map(|(key_idx, fuel, payload)| SetOp::Store {
                key_idx,
                fuel,
                payload,
            }),
        (0u8..8, any::<u64>()).prop_map(|(key_idx, ceiling)| SetOp::Lookup { key_idx, ceiling }),
        (0u8..8).prop_map(|key_idx| SetOp::Remove { key_idx }),
        Just(SetOp::Clear),
    ]
}

fn scoped_input(scope: [u8; 32], idx: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: scope,
        program: [idx; 32],
        runtime_profile: [0x11; 32],
        state: [0x22; 32],
        input: [idx.wrapping_mul(3); 32],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn derive_key_is_deterministic_and_sensitive_to_every_input_field(
        input in arb_input(),
        entrypoint in arb_valid_entrypoint(),
        field_idx in 0usize..5,
        byte_idx in 0usize..32,
        bit_idx in 0u8..8,
    ) {
        let key_a = RuntimeMemoKey::derive(input, &entrypoint);
        let key_b = RuntimeMemoKey::derive(input, &entrypoint);
        prop_assert_eq!(key_a, key_b);
        let Ok(base) = key_a else {
            prop_assert!(false, "valid entrypoint should derive a key");
            return Ok(());
        };

        let mut mutated = input;
        let mask = 1u8 << bit_idx;
        match field_idx {
            0 => mutated.visibility_scope[byte_idx] ^= mask,
            1 => mutated.program[byte_idx] ^= mask,
            2 => mutated.runtime_profile[byte_idx] ^= mask,
            3 => mutated.state[byte_idx] ^= mask,
            _ => mutated.input[byte_idx] ^= mask,
        }
        let Ok(changed) = RuntimeMemoKey::derive(mutated, &entrypoint) else {
            prop_assert!(false, "valid entrypoint with mutated digest should derive a key");
            return Ok(());
        };
        prop_assert_ne!(base.bytes(), changed.bytes());
    }

    #[test]
    fn derive_key_rejects_empty_oversized_and_disallowed_entrypoints(
        input in arb_input(),
        extra_len in 65usize..128,
        bad_byte in prop_oneof![Just(b' '), Just(b'?'), Just(b'#'), Just(b'\0'), Just(b'\n'), Just(b'@')],
    ) {
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let oversized = "a".repeat(extra_len);
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &oversized),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let bad_char = char::from(bad_byte);
        let invalid = format!("entry{bad_char}point");
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &invalid),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    #[test]
    fn record_verify_enforces_call_fuel_ceiling_and_payload_integrity(
        input in arb_input(),
        entrypoint in arb_valid_entrypoint(),
        fuel_spent in any::<u64>(),
        extra_ceiling in 0u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let Ok(call) = RuntimeMemoKey::derive(input, &entrypoint) else {
            prop_assert!(false, "valid entrypoint should derive a key");
            return Ok(());
        };
        let record = RuntimeMemoRecord::from_execution(call, fuel_spent, &payload);
        prop_assert_eq!(record.call(), call);
        prop_assert_eq!(record.fuel_spent(), fuel_spent);

        let ceiling = fuel_spent.saturating_add(extra_ceiling);
        prop_assert_eq!(record.verify(call, ceiling, &payload), Ok(()));

        if fuel_spent > 0 {
            prop_assert_eq!(
                record.verify(call, fuel_spent - 1, &payload),
                Err(RuntimeMemoError::FuelCeiling)
            );
        }

        let mut other_input = input;
        other_input.input[0] ^= 0xFF;
        if let Ok(other_call) = RuntimeMemoKey::derive(other_input, &entrypoint) {
            prop_assert_eq!(
                record.verify(other_call, ceiling, &payload),
                Err(RuntimeMemoError::WrongCall)
            );
        }

        let mut tampered = payload;
        tampered.push(0xA5);
        prop_assert_eq!(
            record.verify(call, ceiling, &tampered),
            Err(RuntimeMemoError::ResultMismatch)
        );
    }

    #[test]
    fn slot_enforces_scope_isolation_payload_limit_and_replace_on_success(
        scope in arb_digest(),
        max_bytes in 0usize..64,
        fuel_spent in any::<u64>(),
        payload_ok in prop::collection::vec(any::<u8>(), 0..64),
        payload_big_extra in 1usize..32,
        entrypoint in arb_valid_entrypoint(),
    ) {
        let mut slot = RuntimeMemoSlot::new(scope, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        let mut wrong_scope = scope;
        wrong_scope[0] ^= 1;
        let wrong_input = scoped_input(wrong_scope, 1);
        prop_assert_eq!(
            slot.store_execution(wrong_input, &entrypoint, fuel_spent, &[]),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_input, &entrypoint, u64::MAX),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let good_input = scoped_input(scope, 1);
        let bounded: Vec<u8> = payload_ok.into_iter().take(max_bytes).collect();
        prop_assert_eq!(
            slot.store_execution(good_input, &entrypoint, fuel_spent, &bounded),
            Ok(())
        );
        prop_assert!(!slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), bounded.len());
        prop_assert_eq!(
            slot.lookup(good_input, &entrypoint, fuel_spent),
            Ok(Some(bounded.as_slice()))
        );

        let oversized = vec![0x5Au8; max_bytes.saturating_add(payload_big_extra)];
        prop_assert_eq!(
            slot.store_execution(good_input, &entrypoint, fuel_spent, &oversized),
            Err(RuntimeMemoSlotError::ResultTooLarge)
        );
        // Failed store must preserve prior entry intact.
        prop_assert_eq!(
            slot.lookup(good_input, &entrypoint, fuel_spent),
            Ok(Some(bounded.as_slice()))
        );

        slot.clear();
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.lookup(good_input, &entrypoint, u64::MAX), Ok(None));
    }

    #[test]
    fn memo_set_preserves_entry_and_byte_budget_invariants_across_operations(
        scope in arb_digest(),
        max_entries in 0usize..6,
        max_bytes in 0usize..96,
        ops in prop::collection::vec(arb_set_op(), 1..40),
    ) {
        let mut set = RuntimeMemoSet::new(scope, max_entries, max_bytes);
        let mut model: BTreeMap<u8, (u64, Vec<u8>)> = BTreeMap::new();

        for op in ops {
            match op {
                SetOp::Store {
                    key_idx,
                    fuel,
                    payload,
                } => {
                    let input = scoped_input(scope, key_idx);
                    let res = set.store_execution(input, "step", fuel, &payload);
                    let exists = model.contains_key(&key_idx);
                    let current_bytes: usize = model.values().map(|(_, v)| v.len()).sum();
                    let old_len = model.get(&key_idx).map_or(0, |(_, v)| v.len());
                    let remaining_after_drop = current_bytes.saturating_sub(old_len);

                    if !exists && model.len() >= max_entries {
                        prop_assert_eq!(res, Err(RuntimeMemoSetError::EntryLimit));
                    } else if payload.len() > max_bytes.saturating_sub(remaining_after_drop) {
                        prop_assert_eq!(res, Err(RuntimeMemoSetError::ByteLimit));
                    } else {
                        prop_assert_eq!(res, Ok(()));
                        model.insert(key_idx, (fuel, payload));
                    }
                }
                SetOp::Lookup { key_idx, ceiling } => {
                    let input = scoped_input(scope, key_idx);
                    let res = set.lookup(input, "step", ceiling);
                    match model.get(&key_idx) {
                        None => prop_assert_eq!(res, Ok(None)),
                        Some((fuel, payload)) if *fuel <= ceiling => {
                            prop_assert_eq!(res, Ok(Some(payload.as_slice())));
                        }
                        Some(_) => {
                            prop_assert_eq!(
                                res,
                                Err(RuntimeMemoSetError::Memo(RuntimeMemoSlotError::Memo(
                                    RuntimeMemoError::FuelCeiling
                                )))
                            );
                        }
                    }
                }
                SetOp::Remove { key_idx } => {
                    let input = scoped_input(scope, key_idx);
                    let res = set.remove(input, "step");
                    let existed = model.remove(&key_idx).is_some();
                    prop_assert_eq!(res, Ok(existed));
                }
                SetOp::Clear => {
                    set.clear();
                    model.clear();
                }
            }

            let expected_bytes: usize = model.values().map(|(_, v)| v.len()).sum();
            prop_assert_eq!(set.len(), model.len());
            prop_assert_eq!(set.is_empty(), model.is_empty());
            prop_assert_eq!(set.retained_bytes(), expected_bytes);
            prop_assert!(set.len() <= set.max_entries());
            prop_assert!(set.retained_bytes() <= set.max_result_bytes());
            prop_assert_eq!(set.remaining_entries(), set.max_entries() - set.len());
            prop_assert_eq!(
                set.remaining_bytes(),
                set.max_result_bytes() - set.retained_bytes()
            );
        }
    }
}

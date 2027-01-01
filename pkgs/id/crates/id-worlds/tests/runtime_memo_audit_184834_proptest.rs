//! Property-based and boundary integration tests for `id_worlds::runtime_memo`.
//!
//! Covers `RuntimeMemoKey::derive` determinism/sensitivity/validation,
//! `RuntimeMemoRecord::verify` error precedence, `RuntimeMemoSlot` transactional
//! replacement and scope isolation, stateful `RuntimeMemoSet` reference-model
//! accounting without eviction, and boundary limits (`MAX_MEMO_SET_ENTRIES`,
//! zero caps, 64-byte entrypoints, and `Debug` output).

use std::collections::BTreeMap;

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

const ALLOWED_ENTRYPOINT_BYTES: &[u8] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-:/";

fn input_strategy() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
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

fn valid_entrypoint_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(0usize..ALLOWED_ENTRYPOINT_BYTES.len(), 1..=64).prop_map(|indices| {
        indices
            .into_iter()
            .map(|idx| char::from(ALLOWED_ENTRYPOINT_BYTES[idx]))
            .collect()
    })
}

fn make_scoped_input(scope: [u8; 32], tag: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: scope,
        program: [tag; 32],
        runtime_profile: [tag.wrapping_add(1); 32],
        state: [tag.wrapping_add(2); 32],
        input: [tag.wrapping_add(3); 32],
    }
}

#[derive(Clone, Debug)]
enum SetOp {
    Store {
        slot_id: u8,
        fuel_spent: u64,
        bytes: Vec<u8>,
    },
    Lookup {
        slot_id: u8,
        fuel_ceiling: u64,
    },
    Remove {
        slot_id: u8,
    },
    Clear,
}

fn set_op_strategy() -> impl Strategy<Value = SetOp> {
    prop_oneof![
        (
            0u8..6u8,
            0u64..100u64,
            prop::collection::vec(any::<u8>(), 0..=24)
        )
            .prop_map(|(slot_id, fuel_spent, bytes)| SetOp::Store {
                slot_id,
                fuel_spent,
                bytes,
            }),
        (0u8..6u8, 0u64..100u64).prop_map(|(slot_id, fuel_ceiling)| SetOp::Lookup {
            slot_id,
            fuel_ceiling,
        }),
        (0u8..6u8).prop_map(|slot_id| SetOp::Remove { slot_id }),
        Just(SetOp::Clear),
    ]
}

proptest! {
    #[test]
    fn prop_key_derivation_determinism_sensitivity_and_entrypoint_validation(
        input in input_strategy(),
        entrypoint in valid_entrypoint_strategy(),
    ) {
        let Ok(key_a) = RuntimeMemoKey::derive(input, &entrypoint) else {
            return Err(TestCaseError::fail("valid entrypoint must derive a key"));
        };
        let Ok(key_b) = RuntimeMemoKey::derive(input, &entrypoint) else {
            return Err(TestCaseError::fail("second derive must succeed"));
        };
        prop_assert_eq!(key_a, key_b);
        prop_assert_eq!(key_a.bytes(), key_b.bytes());

        let mut flipped_scope = input;
        flipped_scope.visibility_scope[0] ^= 1;
        let mut flipped_program = input;
        flipped_program.program[0] ^= 1;
        let mut flipped_profile = input;
        flipped_profile.runtime_profile[0] ^= 1;
        let mut flipped_state = input;
        flipped_state.state[0] ^= 1;
        let mut flipped_input = input;
        flipped_input.input[0] ^= 1;

        for mutated in [
            flipped_scope,
            flipped_program,
            flipped_profile,
            flipped_state,
            flipped_input,
        ] {
            let Ok(mutated_key) = RuntimeMemoKey::derive(mutated, &entrypoint) else {
                return Err(TestCaseError::fail("mutated input with valid entrypoint must derive"));
            };
            prop_assert_ne!(key_a, mutated_key);
        }

        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let too_long = "a".repeat(65);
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
    fn prop_memo_record_verify_enforces_call_fuel_and_payload_precedence(
        input_a in input_strategy(),
        input_b in input_strategy(),
        fuel_spent in any::<u64>(),
        fuel_ceiling in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        candidate in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let Ok(call_a) = RuntimeMemoKey::derive(input_a, "run") else {
            return Err(TestCaseError::fail("derive call_a failed"));
        };
        let Ok(call_b) = RuntimeMemoKey::derive(input_b, "run") else {
            return Err(TestCaseError::fail("derive call_b failed"));
        };

        let record = RuntimeMemoRecord::from_execution(call_a, fuel_spent, &payload);
        prop_assert_eq!(record.call(), call_a);
        prop_assert_eq!(record.fuel_spent(), fuel_spent);

        let result = record.verify(call_b, fuel_ceiling, &candidate);
        if call_a != call_b {
            prop_assert_eq!(result, Err(RuntimeMemoError::WrongCall));
        } else if fuel_spent > fuel_ceiling {
            prop_assert_eq!(result, Err(RuntimeMemoError::FuelCeiling));
        } else if payload != candidate {
            prop_assert_eq!(result, Err(RuntimeMemoError::ResultMismatch));
        } else {
            prop_assert_eq!(result, Ok(()));
        }
    }

    #[test]
    fn prop_memo_slot_transactional_replace_scope_and_budget_invariants(
        scope in any::<[u8; 32]>(),
        max_result_bytes in 0usize..48usize,
        fuel_spent in 0u64..500u64,
        fuel_ceiling in 0u64..500u64,
        bytes_a in prop::collection::vec(any::<u8>(), 0..=48),
        bytes_b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut other_scope = scope;
        other_scope[0] ^= 1;

        let input_a = make_scoped_input(scope, 1);
        let input_b = make_scoped_input(scope, 2);
        let wrong_input = make_scoped_input(other_scope, 1);

        let mut slot = RuntimeMemoSlot::new(scope, max_result_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_result_bytes);

        prop_assert_eq!(
            slot.store_execution(wrong_input, "ep", fuel_spent, &bytes_a),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_input, "ep", fuel_ceiling),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let store_a = slot.store_execution(input_a, "ep", fuel_spent, &bytes_a);
        if bytes_a.len() > max_result_bytes {
            prop_assert_eq!(store_a, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), 0);
        } else {
            prop_assert_eq!(store_a, Ok(()));
            prop_assert!(!slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), bytes_a.len());

            prop_assert_eq!(slot.lookup(input_b, "ep", fuel_ceiling), Ok(None));
            let lookup_a = slot.lookup(input_a, "ep", fuel_ceiling);
            if fuel_ceiling < fuel_spent {
                prop_assert_eq!(
                    lookup_a,
                    Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
                );
            } else {
                prop_assert_eq!(lookup_a, Ok(Some(bytes_a.as_slice())));
            }

            // Failed replacement must preserve existing entry verbatim.
            let store_b = slot.store_execution(input_b, "ep", fuel_spent, &bytes_b);
            if bytes_b.len() > max_result_bytes {
                prop_assert_eq!(store_b, Err(RuntimeMemoSlotError::ResultTooLarge));
                prop_assert_eq!(slot.retained_bytes(), bytes_a.len());
                prop_assert_eq!(slot.lookup(input_a, "ep", fuel_spent), Ok(Some(bytes_a.as_slice())));
            } else {
                prop_assert_eq!(store_b, Ok(()));
                prop_assert_eq!(slot.retained_bytes(), bytes_b.len());
                prop_assert_eq!(slot.lookup(input_a, "ep", fuel_spent), Ok(None));
                prop_assert_eq!(slot.lookup(input_b, "ep", fuel_spent), Ok(Some(bytes_b.as_slice())));
            }
        }

        slot.clear();
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
    }

    #[test]
    fn prop_memo_set_model_conserves_entries_bytes_and_no_eviction_pushback(
        scope in any::<[u8; 32]>(),
        max_entries in 0usize..8usize,
        max_result_bytes in 0usize..96usize,
        ops in prop::collection::vec(set_op_strategy(), 0..=32),
    ) {
        let mut set = RuntimeMemoSet::new(scope, max_entries, max_result_bytes);
        let mut model: BTreeMap<u8, (u64, Vec<u8>)> = BTreeMap::new();

        for op in ops {
            match op {
                SetOp::Store {
                    slot_id,
                    fuel_spent,
                    bytes,
                } => {
                    let input = make_scoped_input(scope, slot_id);
                    let res = set.store_execution(input, "run", fuel_spent, &bytes);
                    let old_len = model.get(&slot_id).map_or(0, |(_, b)| b.len());
                    let model_bytes: usize = model.values().map(|(_, b)| b.len()).sum();
                    if !model.contains_key(&slot_id) && model.len() >= max_entries {
                        prop_assert_eq!(res, Err(RuntimeMemoSetError::EntryLimit));
                    } else if bytes.len() > max_result_bytes.saturating_sub(model_bytes.saturating_sub(old_len)) {
                        prop_assert_eq!(res, Err(RuntimeMemoSetError::ByteLimit));
                    } else {
                        prop_assert_eq!(res, Ok(()));
                        model.insert(slot_id, (fuel_spent, bytes));
                    }
                }
                SetOp::Lookup {
                    slot_id,
                    fuel_ceiling,
                } => {
                    let input = make_scoped_input(scope, slot_id);
                    let res = set.lookup(input, "run", fuel_ceiling);
                    match model.get(&slot_id) {
                        None => prop_assert_eq!(res, Ok(None)),
                        Some((fuel_spent, bytes)) => {
                            if fuel_ceiling < *fuel_spent {
                                prop_assert_eq!(
                                    res,
                                    Err(RuntimeMemoSetError::Memo(RuntimeMemoSlotError::Memo(
                                        RuntimeMemoError::FuelCeiling
                                    )))
                                );
                            } else {
                                prop_assert_eq!(res, Ok(Some(bytes.as_slice())));
                            }
                        }
                    }
                }
                SetOp::Remove { slot_id } => {
                    let input = make_scoped_input(scope, slot_id);
                    let res = set.remove(input, "run");
                    let existed = model.remove(&slot_id).is_some();
                    prop_assert_eq!(res, Ok(existed));
                }
                SetOp::Clear => {
                    set.clear();
                    model.clear();
                }
            }

            let model_bytes: usize = model.values().map(|(_, b)| b.len()).sum();
            prop_assert_eq!(set.len(), model.len());
            prop_assert_eq!(set.is_empty(), model.is_empty());
            prop_assert_eq!(set.retained_bytes(), model_bytes);
            prop_assert_eq!(set.remaining_entries(), set.max_entries().saturating_sub(model.len()));
            prop_assert_eq!(
                set.remaining_bytes(),
                set.max_result_bytes().saturating_sub(model_bytes)
            );
            prop_assert!(set.len() <= set.max_entries());
            prop_assert!(set.retained_bytes() <= set.max_result_bytes());
        }
    }
}

#[test]
fn memo_set_clamps_max_entries_and_handles_zero_caps_and_inplace_replacement() -> Result<(), String>
{
    let scope = [7u8; 32];
    let clamped = RuntimeMemoSet::new(scope, usize::MAX, 1024);
    if clamped.max_entries() != 4096 {
        return Err(format!(
            "expected max_entries clamped to 4096, got {}",
            clamped.max_entries()
        ));
    }

    let mut zero_cap = RuntimeMemoSet::new(scope, 0, 1024);
    if zero_cap.store_execution(make_scoped_input(scope, 1), "run", 1, b"x")
        != Err(RuntimeMemoSetError::EntryLimit)
    {
        return Err(String::from(
            "zero entry cap must reject insertions with EntryLimit",
        ));
    }

    let mut tight = RuntimeMemoSet::new(scope, 1, 8);
    let call_a = make_scoped_input(scope, 1);
    let call_b = make_scoped_input(scope, 2);

    if tight
        .store_execution(call_a, "run", 10, b"12345678")
        .is_err()
    {
        return Err(String::from(
            "initial 8-byte store must fit in 1-entry 8-byte set",
        ));
    }
    if tight.store_execution(call_b, "run", 10, b"a") != Err(RuntimeMemoSetError::EntryLimit) {
        return Err(String::from(
            "second distinct call must hit EntryLimit without evicting",
        ));
    }
    if tight
        .store_execution(call_a, "run", 12, b"abcdefgh")
        .is_err()
    {
        return Err(String::from(
            "in-place 8-byte replacement must reuse old entry budget",
        ));
    }
    if tight.store_execution(call_a, "run", 12, b"123456789") != Err(RuntimeMemoSetError::ByteLimit)
    {
        return Err(String::from(
            "oversized in-place replacement must fail with ByteLimit",
        ));
    }
    if tight.lookup(call_a, "run", 12) != Ok(Some(b"abcdefgh".as_slice())) {
        return Err(String::from(
            "failed replacement must not corrupt existing entry",
        ));
    }
    if tight.remove(call_a, "run") != Ok(true) || tight.remove(call_a, "run") != Ok(false) {
        return Err(String::from("remove must report true once then false"));
    }
    if !tight.is_empty() || tight.retained_bytes() != 0 || tight.remaining_entries() != 1 {
        return Err(String::from(
            "set must be empty with full budget after remove",
        ));
    }
    Ok(())
}

#[test]
fn entrypoint_length_and_charset_boundaries_and_debug_formatting() -> Result<(), String> {
    let scope = [9u8; 32];
    let input = make_scoped_input(scope, 3);
    let exact_64 = "Az09_.-:/Az09_.-:/Az09_.-:/Az09_.-:/Az09_.-:/Az09_.-:/Az09_.-:/A";
    if exact_64.len() != 64 {
        return Err(format!("test fixture length mismatch: {}", exact_64.len()));
    }
    if RuntimeMemoKey::derive(input, exact_64).is_err() {
        return Err(String::from(
            "64-byte ASCII entrypoint with all allowed chars must succeed",
        ));
    }
    let over_64 = format!("{exact_64}z");
    if RuntimeMemoKey::derive(input, &over_64) != Err(RuntimeMemoError::InvalidEntrypoint) {
        return Err(String::from(
            "65-byte entrypoint must fail with InvalidEntrypoint",
        ));
    }

    let slot = RuntimeMemoSlot::new(scope, 16);
    let set = RuntimeMemoSet::new(scope, 4, 64);
    let slot_dbg = format!("{slot:?}");
    let set_dbg = format!("{set:?}");
    if !slot_dbg.contains("RuntimeMemoSlot") || !set_dbg.contains("RuntimeMemoSet") {
        return Err(String::from("Debug output missing struct names"));
    }
    Ok(())
}

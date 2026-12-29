//! Property-based tests for `id_worlds::runtime_memo` key derivation,
//! entrypoint validation, `RuntimeMemoRecord::verify` refusal precedence,
//! `RuntimeMemoSlot` atomicity, and `RuntimeMemoSet` entry/byte budget accounting
//! (Refs #20785).

use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn arb_input() -> impl Strategy<Value = RuntimeMemoInput> {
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

fn arb_entrypoint() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{1,64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RuntimeMemoKey::derive` is deterministic, sensitive to entrypoint and
    /// scope changes, and rejects empty, >64-byte, or non-portable entrypoints.
    #[test]
    fn prop_runtime_memo_key_domain_separation_and_entrypoint_validation(
        input in arb_input(),
        entrypoint in arb_entrypoint(),
        overlong_tail in "[a-z]{65,96}",
        bad_prefix in "[a-z]{0,8}",
    ) {
        let k1 = RuntimeMemoKey::derive(input, &entrypoint);
        let k2 = RuntimeMemoKey::derive(input, &entrypoint);
        prop_assert!(k1.is_ok());
        prop_assert_eq!(k1, k2);

        // Flipping one bit in visibility_scope must produce a distinct key.
        let mut alt_scope = input;
        alt_scope.visibility_scope[0] ^= 0x01;
        let k_alt = RuntimeMemoKey::derive(alt_scope, &entrypoint);
        prop_assert!(k_alt.is_ok());
        prop_assert_ne!(k1.ok().map(RuntimeMemoKey::bytes), k_alt.ok().map(RuntimeMemoKey::bytes));

        // Empty, >64-byte, and space-containing entrypoints must be rejected.
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &overlong_tail),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let with_space = format!("{bad_prefix} bad");
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &with_space),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    /// `RuntimeMemoRecord::verify` enforces exact error precedence:
    /// `WrongCall` before `FuelCeiling` before `ResultMismatch`.
    #[test]
    fn prop_runtime_memo_record_verify_precedence(
        input in arb_input(),
        entrypoint in arb_entrypoint(),
        fuel_spent in 1u64..100_000u64,
        result_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let key_res = RuntimeMemoKey::derive(input, &entrypoint);
        prop_assert!(key_res.is_ok());
        let mut alt_input = input;
        alt_input.input[0] ^= 0xFF;
        let other_key_res = RuntimeMemoKey::derive(alt_input, &entrypoint);
        prop_assert!(other_key_res.is_ok());

        if let (Ok(key), Ok(other_key)) = (key_res, other_key_res) {
            let rec = RuntimeMemoRecord::from_execution(key, fuel_spent, &result_bytes);
            prop_assert_eq!(rec.call(), key);
            prop_assert_eq!(rec.fuel_spent(), fuel_spent);

            // Exact match succeeds.
            prop_assert_eq!(rec.verify(key, fuel_spent, &result_bytes), Ok(()));

            // WrongCall beats both FuelCeiling and ResultMismatch.
            let mut wrong_bytes = result_bytes.clone();
            wrong_bytes[0] ^= 0x01;
            prop_assert_eq!(
                rec.verify(other_key, fuel_spent - 1, &wrong_bytes),
                Err(RuntimeMemoError::WrongCall)
            );

            // FuelCeiling beats ResultMismatch when call matches.
            prop_assert_eq!(
                rec.verify(key, fuel_spent - 1, &wrong_bytes),
                Err(RuntimeMemoError::FuelCeiling)
            );

            // ResultMismatch triggers when call and fuel ceiling pass.
            prop_assert_eq!(
                rec.verify(key, fuel_spent, &wrong_bytes),
                Err(RuntimeMemoError::ResultMismatch)
            );
        }
    }

    /// `RuntimeMemoSlot` enforces scope isolation, max payload bounds without
    /// clobbering the prior entry on error, fuel ceilings, and `clear()`.
    #[test]
    fn prop_runtime_memo_slot_scope_size_and_lookup_invariants(
        input in arb_input(),
        entrypoint in arb_entrypoint(),
        fuel_spent in 1u64..50_000u64,
        max_bytes in 4usize..64usize,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        let mut wrong_scope_input = input;
        wrong_scope_input.visibility_scope[0] ^= 0x80;
        prop_assert_eq!(
            slot.store_execution(wrong_scope_input, &entrypoint, fuel_spent, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_scope_input, &entrypoint, fuel_spent),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let store_res = slot.store_execution(input, &entrypoint, fuel_spent, &payload);
        if payload.len() > max_bytes {
            prop_assert_eq!(store_res, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
        } else {
            prop_assert_eq!(store_res, Ok(()));
            prop_assert!(!slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), payload.len());
            prop_assert_eq!(
                slot.lookup(input, &entrypoint, fuel_spent),
                Ok(Some(payload.as_slice()))
            );
            prop_assert_eq!(
                slot.lookup(input, &entrypoint, fuel_spent - 1),
                Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
            );

            // An oversize store must not erase the previously retained entry.
            let oversized = vec![0u8; max_bytes + 1];
            prop_assert_eq!(
                slot.store_execution(input, &entrypoint, fuel_spent, &oversized),
                Err(RuntimeMemoSlotError::ResultTooLarge)
            );
            prop_assert_eq!(
                slot.lookup(input, &entrypoint, fuel_spent),
                Ok(Some(payload.as_slice()))
            );

            slot.clear();
            prop_assert!(slot.is_empty());
            prop_assert_eq!(slot.retained_bytes(), 0);
            prop_assert_eq!(slot.lookup(input, &entrypoint, fuel_spent), Ok(None));
        }
    }

    /// `RuntimeMemoSet` clamps `max_entries` at 4096, tracks `retained_bytes`
    /// and `remaining_entries`/`remaining_bytes` exactly across inserts,
    /// in-place replacements, explicit `EntryLimit`/`ByteLimit` pushback,
    /// `remove`, and `clear`.
    #[test]
    fn prop_runtime_memo_set_entry_and_byte_budget_accounting(
        base_input in arb_input(),
        requested_max_entries in 1usize..5000usize,
        payload_a in prop::collection::vec(any::<u8>(), 1..24),
        payload_b in prop::collection::vec(any::<u8>(), 1..24),
        fuel_a in 1u64..1000u64,
    ) {
        let clamped_check = RuntimeMemoSet::new(base_input.visibility_scope, requested_max_entries, 1024);
        prop_assert!(clamped_check.max_entries() <= 4096);
        prop_assert_eq!(clamped_check.max_entries(), requested_max_entries.min(4096));

        let budget = payload_a.len() + payload_b.len();
        let mut set = RuntimeMemoSet::new(base_input.visibility_scope, 1, budget);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.remaining_entries(), 1);
        prop_assert_eq!(set.remaining_bytes(), budget);

        let mut second_input = base_input;
        second_input.input[0] ^= 0x55;

        // First insert succeeds.
        prop_assert_eq!(
            set.store_execution(base_input, "run", fuel_a, &payload_a),
            Ok(())
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.remaining_entries(), 0);
        prop_assert_eq!(set.retained_bytes(), payload_a.len());
        prop_assert_eq!(set.remaining_bytes(), budget - payload_a.len());

        // Distinct second key hits EntryLimit without evicting the first key.
        prop_assert_eq!(
            set.store_execution(second_input, "run", fuel_a, &payload_b),
            Err(RuntimeMemoSetError::EntryLimit)
        );
        prop_assert_eq!(
            set.lookup(base_input, "run", fuel_a),
            Ok(Some(payload_a.as_slice()))
        );

        // Replacing the existing key updates retained_bytes without hitting EntryLimit.
        prop_assert_eq!(
            set.store_execution(base_input, "run", fuel_a, &payload_b),
            Ok(())
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.retained_bytes(), payload_b.len());

        // Over-budget replacement hits ByteLimit and preserves payload_b.
        let too_big = vec![9u8; budget + 1];
        prop_assert_eq!(
            set.store_execution(base_input, "run", fuel_a, &too_big),
            Err(RuntimeMemoSetError::ByteLimit)
        );
        prop_assert_eq!(
            set.lookup(base_input, "run", fuel_a),
            Ok(Some(payload_b.as_slice()))
        );

        // Removing the key reclaims both entry slot and retained bytes.
        prop_assert_eq!(set.remove(base_input, "run"), Ok(true));
        prop_assert_eq!(set.remove(base_input, "run"), Ok(false));
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.retained_bytes(), 0);
        prop_assert_eq!(set.remaining_entries(), 1);
        prop_assert_eq!(set.remaining_bytes(), budget);
    }
}

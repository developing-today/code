//! Deep edge-case property-based tests for [`id_worlds::runtime_memo`].
//!
//! Exercises multi-error precedence in `RuntimeMemoRecord::verify`,
//! `RuntimeMemoSlot::store_execution`, and `RuntimeMemoSet::store_execution`,
//! entry-cap clamping (`MAX_MEMO_SET_ENTRIES = 4096`), zero-capacity and
//! exact-boundary replacement semantics, entrypoint punctuation/UTF-8 bounds,
//! and custom `Debug` payload redaction.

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn record_verify_enforces_wrong_call_then_fuel_ceiling_then_result_mismatch(
        input in arb_input(),
        fuel_spent in 1_u64..=u64::MAX,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let call = RuntimeMemoKey::derive(input, "step")
            .map_err(|e| TestCaseError::fail(format!("derive call failed: {e:?}")))?;
        let wrong_call = RuntimeMemoKey::derive(input, "view")
            .map_err(|e| TestCaseError::fail(format!("derive wrong_call failed: {e:?}")))?;
        let record = RuntimeMemoRecord::from_execution(call, fuel_spent, &payload);

        let mut bad_payload = payload.clone();
        bad_payload[0] ^= 0xFF;
        let low_ceiling = fuel_spent.saturating_sub(1);

        // WrongCall takes precedence over FuelCeiling and ResultMismatch.
        prop_assert_eq!(
            record.verify(wrong_call, low_ceiling, &bad_payload),
            Err(RuntimeMemoError::WrongCall)
        );
        // FuelCeiling takes precedence over ResultMismatch when call matches.
        prop_assert_eq!(
            record.verify(call, low_ceiling, &bad_payload),
            Err(RuntimeMemoError::FuelCeiling)
        );
        // ResultMismatch fires when call and fuel ceiling are satisfied.
        prop_assert_eq!(
            record.verify(call, fuel_spent, &bad_payload),
            Err(RuntimeMemoError::ResultMismatch)
        );
        // Exact match succeeds.
        prop_assert_eq!(record.verify(call, fuel_spent, &payload), Ok(()));
    }

    #[test]
    fn slot_and_set_error_precedence_and_zero_capacity_behavior(
        scope in arb_digest(),
        fuel in any::<u64>(),
        oversized_len in 1_usize..32,
    ) {
        let mut wrong_scope = scope;
        wrong_scope[31] ^= 0x01;
        let foreign = RuntimeMemoInput {
            visibility_scope: wrong_scope,
            program: [1; 32],
            runtime_profile: [2; 32],
            state: [3; 32],
            input: [4; 32],
        };
        let local = RuntimeMemoInput {
            visibility_scope: scope,
            ..foreign
        };
        let payload = vec![0xAB_u8; oversized_len];

        // Slot: WrongScope > InvalidEntrypoint > ResultTooLarge.
        let mut slot = RuntimeMemoSlot::new(scope, 0);
        prop_assert_eq!(
            slot.store_execution(foreign, "bad name!", fuel, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.store_execution(local, "bad name!", fuel, &payload),
            Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::InvalidEntrypoint))
        );
        prop_assert_eq!(
            slot.store_execution(local, "ok_name", fuel, &payload),
            Err(RuntimeMemoSlotError::ResultTooLarge)
        );
        // Zero-byte payload still fits in a 0-byte slot.
        prop_assert_eq!(slot.store_execution(local, "ok_name", fuel, &[]), Ok(()));
        prop_assert_eq!(slot.lookup(local, "ok_name", fuel), Ok(Some(&[][..])));

        // Set with 0 max_entries: WrongScope > InvalidEntrypoint > EntryLimit > ByteLimit.
        let mut zero_set = RuntimeMemoSet::new(scope, 0, 0);
        prop_assert_eq!(
            zero_set.store_execution(foreign, "", fuel, &payload),
            Err(RuntimeMemoSetError::Memo(RuntimeMemoSlotError::WrongScope))
        );
        prop_assert_eq!(
            zero_set.store_execution(local, "", fuel, &payload),
            Err(RuntimeMemoSetError::Memo(RuntimeMemoSlotError::Memo(
                RuntimeMemoError::InvalidEntrypoint
            )))
        );
        prop_assert_eq!(
            zero_set.store_execution(local, "ok_name", fuel, &payload),
            Err(RuntimeMemoSetError::EntryLimit)
        );
        prop_assert_eq!(
            zero_set.store_execution(local, "ok_name", fuel, &[]),
            Err(RuntimeMemoSetError::EntryLimit)
        );
    }

    #[test]
    fn set_clamps_max_entries_and_allows_in_place_replacement_at_entry_cap(
        scope in arb_digest(),
        requested_cap in 4097_usize..=100_000_usize,
        old_len in 1_usize..=16,
        new_len in 1_usize..=16,
    ) {
        let clamped = RuntimeMemoSet::new(scope, requested_cap, 1024);
        prop_assert_eq!(clamped.max_entries(), 4096);
        prop_assert_eq!(clamped.remaining_entries(), 4096);

        let budget = old_len.max(new_len);
        let mut set = RuntimeMemoSet::new(scope, 1, budget);
        let input = RuntimeMemoInput {
            visibility_scope: scope,
            program: [0x10; 32],
            runtime_profile: [0x20; 32],
            state: [0x30; 32],
            input: [0x40; 32],
        };
        let old_bytes = vec![0x11_u8; old_len];
        let new_bytes = vec![0x22_u8; new_len];

        prop_assert_eq!(set.store_execution(input, "ep:1", 5, &old_bytes), Ok(()));
        prop_assert_eq!(set.remaining_entries(), 0);

        // Distinct key hits EntryLimit even with 0-byte payload.
        prop_assert_eq!(
            set.store_execution(input, "ep:2", 5, &[]),
            Err(RuntimeMemoSetError::EntryLimit)
        );

        // Replacing existing key at entry cap succeeds when new payload fits total budget.
        prop_assert_eq!(set.store_execution(input, "ep:1", 7, &new_bytes), Ok(()));
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.retained_bytes(), new_len);
        prop_assert_eq!(
            set.lookup(input, "ep:1", 7),
            Ok(Some(new_bytes.as_slice()))
        );

        // Over-budget replacement on existing key returns ByteLimit and preserves previous bytes.
        let too_big = vec![0x33_u8; budget.saturating_add(1)];
        prop_assert_eq!(
            set.store_execution(input, "ep:1", 7, &too_big),
            Err(RuntimeMemoSetError::ByteLimit)
        );
        prop_assert_eq!(
            set.lookup(input, "ep:1", 7),
            Ok(Some(new_bytes.as_slice()))
        );
    }

    #[test]
    fn entrypoint_exact_boundaries_and_debug_payload_redaction(
        scope in arb_digest(),
        prefix in "[A-Za-z0-9_.:/-]{1,63}",
        secret_token in "[A-Z]{8,16}",
    ) {
        let input = RuntimeMemoInput {
            visibility_scope: scope,
            program: [0xAA; 32],
            runtime_profile: [0xBB; 32],
            state: [0xCC; 32],
            input: [0xDD; 32],
        };

        // Exact 64-byte ASCII entrypoint succeeds; 65-byte and non-ASCII fail.
        let pad_len = 64_usize.saturating_sub(prefix.len());
        let exact_64 = format!("{prefix}{}", "_".repeat(pad_len));
        prop_assert_eq!(exact_64.len(), 64);
        prop_assert!(RuntimeMemoKey::derive(input, &exact_64).is_ok());

        let exact_65 = format!("{exact_64}a");
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &exact_65),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let non_ascii = format!("ep_\u{00E9}");
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &non_ascii),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        // Custom Debug on Slot and Set must never expose raw payload contents.
        let payload = format!("SECRET_PAYLOAD_{secret_token}");
        let mut slot = RuntimeMemoSlot::new(scope, payload.len());
        slot.store_execution(input, &exact_64, 1, payload.as_bytes())
            .map_err(|e| TestCaseError::fail(format!("slot store failed: {e:?}")))?;
        let slot_dbg = format!("{slot:?}");
        prop_assert!(slot_dbg.contains("RuntimeMemoSlot"));
        prop_assert!(!slot_dbg.contains(&secret_token));

        let mut set = RuntimeMemoSet::new(scope, 2, payload.len());
        set.store_execution(input, &exact_64, 1, payload.as_bytes())
            .map_err(|e| TestCaseError::fail(format!("set store failed: {e:?}")))?;
        let set_dbg = format!("{set:?}");
        prop_assert!(set_dbg.contains("RuntimeMemoSet"));
        prop_assert!(!set_dbg.contains(&secret_token));
    }
}

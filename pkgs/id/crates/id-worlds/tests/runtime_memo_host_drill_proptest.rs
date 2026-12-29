//! Property-based tests for [`id_worlds::runtime_memo`] and
//! [`id_worlds::host_drill`] pure fingerprint, tombstone, and drill-record invariants.
//!
//! Wave 65 audit batch (`Refs #20785`).

use id_worlds::host_drill::{
    DeletionTombstone, DrillOutcome, DrillRecord, DrillRecordKind, ReplayFingerprint,
    WorldTombstone,
};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use proptest::prelude::*;

fn make_input(scope: u8, prog: u8, prof: u8, state: u8, inp: u8) -> RuntimeMemoInput {
    RuntimeMemoInput {
        visibility_scope: [scope; 32],
        program: [prog; 32],
        runtime_profile: [prof; 32],
        state: [state; 32],
        input: [inp; 32],
    }
}

fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        proptest::option::of("[a-f0-9]{8,16}"),
        proptest::option::of("[a-z0-9 _-]{1,24}"),
    )
        .prop_map(
            |(sequence, journal_entries, replayed_inputs, module_hash, program_error)| {
                ReplayFingerprint {
                    sequence,
                    journal_entries,
                    replayed_inputs,
                    module_hash,
                    program_error,
                }
            },
        )
}

proptest! {
    /// `RuntimeMemoKey::derive` is deterministic, sensitive to every input digest and
    /// entrypoint, and rejects empty, overlong (>64 bytes), and non-portable entrypoints.
    #[test]
    fn runtime_memo_key_and_record_verification(
        scope in any::<u8>(),
        prog in any::<u8>(),
        state in any::<u8>(),
        inp in any::<u8>(),
        entrypoint in "[a-zA-Z0-9_.:/-]{1,32}",
        fuel_spent in 0_u64..=100_000,
        fuel_ceiling in 0_u64..=100_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let input = make_input(scope, prog, 1, state, inp);
        let k1 = RuntimeMemoKey::derive(input, &entrypoint);
        let k2 = RuntimeMemoKey::derive(input, &entrypoint);
        prop_assert!(k1.is_ok());
        prop_assert_eq!(k1, k2);

        if let Ok(key) = k1 {
            // Mutating visibility_scope changes the derived key.
            let diff_scope = make_input(scope.wrapping_add(1), prog, 1, state, inp);
            if let Ok(other_key) = RuntimeMemoKey::derive(diff_scope, &entrypoint) {
                prop_assert_ne!(key, other_key);

                let record = RuntimeMemoRecord::from_execution(key, fuel_spent, &payload);
                prop_assert_eq!(record.call(), key);
                prop_assert_eq!(record.fuel_spent(), fuel_spent);

                // Wrong call key always fails with WrongCall.
                prop_assert_eq!(
                    record.verify(other_key, u64::MAX, &payload),
                    Err(RuntimeMemoError::WrongCall)
                );

                // Fuel ceiling check matches exact inequality.
                let res = record.verify(key, fuel_ceiling, &payload);
                if fuel_spent > fuel_ceiling {
                    prop_assert_eq!(res, Err(RuntimeMemoError::FuelCeiling));
                } else {
                    prop_assert_eq!(res, Ok(()));
                }

                // Mutated candidate bytes fail with ResultMismatch when fuel suffices.
                let mut altered = payload.clone();
                altered.push(0xAA);
                prop_assert_eq!(
                    record.verify(key, fuel_spent, &altered),
                    Err(RuntimeMemoError::ResultMismatch)
                );
            }
        }

        // Empty, >64 byte, and whitespace entrypoints are rejected.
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
            RuntimeMemoKey::derive(input, "bad name"),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    /// `RuntimeMemoSlot` and `RuntimeMemoSet` enforce scope isolation, payload/entry
    /// budgets without evicting existing entries, and exact byte accounting on store/remove/clear.
    #[test]
    fn runtime_memo_slot_and_set_budget_invariants(
        scope in any::<u8>(),
        max_bytes in 8_usize..=128,
        p1 in prop::collection::vec(any::<u8>(), 0..64),
        p2 in prop::collection::vec(any::<u8>(), 0..64),
        fuel in 0_u64..=1_000,
    ) {
        let mut slot = RuntimeMemoSlot::new([scope; 32], max_bytes);
        prop_assert!(slot.is_empty());
        prop_assert_eq!(slot.retained_bytes(), 0);
        prop_assert_eq!(slot.max_result_bytes(), max_bytes);

        let in1 = make_input(scope, 1, 1, 1, 1);
        let in2 = make_input(scope, 1, 1, 1, 2);
        let wrong_scope = make_input(scope.wrapping_add(1), 1, 1, 1, 1);

        prop_assert_eq!(
            slot.store_execution(wrong_scope, "step", fuel, &p1),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        let r1 = slot.store_execution(in1, "step", fuel, &p1);
        if p1.len() <= max_bytes {
            prop_assert_eq!(r1, Ok(()));
            prop_assert_eq!(slot.retained_bytes(), p1.len());
            prop_assert_eq!(slot.lookup(in1, "step", fuel), Ok(Some(p1.as_slice())));
            prop_assert_eq!(slot.lookup(in2, "step", fuel), Ok(None));
        } else {
            prop_assert_eq!(r1, Err(RuntimeMemoSlotError::ResultTooLarge));
            prop_assert!(slot.is_empty());
        }
        slot.clear();
        prop_assert!(slot.is_empty());

        // RuntimeMemoSet with max_entries = 1 rejects a second distinct key with EntryLimit.
        let mut set = RuntimeMemoSet::new([scope; 32], 1, max_bytes);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.remaining_entries(), 1);
        prop_assert_eq!(set.remaining_bytes(), max_bytes);

        if p1.len() <= max_bytes {
            prop_assert_eq!(set.store_execution(in1, "step", fuel, &p1), Ok(()));
            prop_assert_eq!(set.len(), 1);
            prop_assert_eq!(set.retained_bytes(), p1.len());
            prop_assert_eq!(set.retained_bytes() + set.remaining_bytes(), max_bytes);

            // Second distinct key hits EntryLimit and never evicts in1.
            prop_assert_eq!(
                set.store_execution(in2, "step", fuel, &p2),
                Err(RuntimeMemoSetError::EntryLimit)
            );
            prop_assert_eq!(set.lookup(in1, "step", fuel), Ok(Some(p1.as_slice())));

            // Removing in1 restores full capacity and byte budget.
            prop_assert_eq!(set.remove(in1, "step"), Ok(true));
            prop_assert_eq!(set.remove(in1, "step"), Ok(false));
            prop_assert!(set.is_empty());
            prop_assert_eq!(set.retained_bytes(), 0);
            prop_assert_eq!(set.remaining_entries(), 1);
        }
    }

    /// `ReplayFingerprint::diff` is symmetric, sorted, and empty iff equal;
    /// `WorldTombstone::covers_export_head` is downward-closed; `DrillRecord` JSON round-trips.
    #[test]
    fn host_drill_fingerprint_tombstone_and_record_invariants(
        fp_a in arb_fingerprint(),
        fp_b in arb_fingerprint(),
        tomb_head in any::<u64>(),
        export_head in any::<u64>(),
        at_secs in any::<u64>(),
        world in "[a-z0-9-]{1,16}",
        is_pass in any::<bool>(),
    ) {
        let diff_ab = fp_a.diff(&fp_b);
        let diff_ba = fp_b.diff(&fp_a);
        prop_assert_eq!(&diff_ab, &diff_ba);
        prop_assert_eq!(diff_ab.is_empty(), fp_a == fp_b);
        for pair in diff_ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let tomb = WorldTombstone {
            world: world.clone(),
            at_secs,
            journal_head: tomb_head,
            journal_digest: "aa".repeat(32),
        };
        prop_assert_eq!(tomb.covers_export_head(export_head), tomb_head >= export_head);
        prop_assert!(tomb.covers_export_head(0));
        prop_assert!(tomb.covers_export_head(tomb_head));

        let record = DrillRecord {
            kind: DrillRecordKind::Tombstone,
            tombstone: Some(DeletionTombstone {
                journal_head: tomb_head,
                journal_digest: "bb".repeat(32),
            }),
            at_secs,
            world,
            outcome: if is_pass { DrillOutcome::Pass } else { DrillOutcome::Fail },
            stage: "compare".to_owned(),
            source: Some(fp_a),
            restored: Some(fp_b),
            journal_identical: is_pass,
            mismatches: diff_ab,
            export_entries: Some(tomb_head),
            error: None,
        };
        let encoded = serde_json::to_string(&record);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<DrillRecord, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(record));
        }
    }
}

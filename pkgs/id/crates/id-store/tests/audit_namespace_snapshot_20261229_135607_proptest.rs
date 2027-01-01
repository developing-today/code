//! Property-based tests for `id_store::namespace_snapshot` invariants.

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

fn namespace_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn key_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/-]{1,24}"
}

fn state_and_head_strategy() -> impl Strategy<Value = (BTreeMap<String, (Vec<u8>, u64)>, u64)> {
    (
        prop::collection::btree_map(
            key_strategy(),
            (
                prop::collection::vec(any::<u8>(), 0..64),
                0u64..=1_000_000u64,
            ),
            0..12,
        ),
        0u64..=10_000u64,
    )
        .prop_map(|(state, slack)| {
            let max_seq = state.values().map(|(_, seq)| *seq).max().unwrap_or(0);
            let journal_head = max_seq.saturating_add(slack);
            (state, journal_head)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn export_read_verify_round_trip_matches_replayed_state(
        namespace in namespace_strategy(),
        (state, journal_head) in state_and_head_strategy(),
    ) {
        let records = rows_of(&state);
        prop_assert_eq!(records.len(), state.len());

        let snapshot = match export(&namespace, journal_head, &records) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("export failed: {err}"))),
        };

        prop_assert_eq!(&snapshot.namespace, &namespace);
        prop_assert_eq!(snapshot.journal_head, journal_head);
        prop_assert_eq!(snapshot.rows, records.len());
        prop_assert_eq!(&snapshot.digest, &snapshot_digest(&snapshot.bytes));
        prop_assert!(snapshot.digest.starts_with("blake3:"));
        prop_assert_eq!(snapshot.digest.len(), 71);

        let decoded = match read(&snapshot.bytes) {
            Ok(opt) => opt,
            Err(err) => return Err(TestCaseError::fail(format!("read failed: {err}"))),
        };

        if records.is_empty() {
            prop_assert_eq!(decoded, None);
        } else {
            let Some(contents) = decoded else {
                return Err(TestCaseError::fail("non-empty snapshot decoded as None"));
            };
            prop_assert_eq!(&contents.namespace, &namespace);
            prop_assert_eq!(contents.journal_head, journal_head);
            prop_assert_eq!(&contents.records, &records);
        }

        let verify_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &namespace,
            journal_head,
            &records,
        );
        prop_assert!(verify_res.is_ok(), "verify_rebuild failed: {:?}", verify_res);
    }

    #[test]
    fn export_is_byte_deterministic_across_input_permutations(
        namespace in namespace_strategy(),
        (state, journal_head) in state_and_head_strategy(),
        rotate_seed in 0usize..32usize,
    ) {
        let records = rows_of(&state);
        let first = match export(&namespace, journal_head, &records) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("first export failed: {err}"))),
        };

        let mut reversed = records.clone();
        reversed.reverse();
        let second = match export(&namespace, journal_head, &reversed) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("reversed export failed: {err}"))),
        };

        prop_assert_eq!(&first.bytes, &second.bytes);
        prop_assert_eq!(&first.digest, &second.digest);

        if !records.is_empty() {
            let mut rotated = records;
            let shift = rotate_seed % rotated.len();
            rotated.rotate_left(shift);
            let third = match export(&namespace, journal_head, &rotated) {
                Ok(snap) => snap,
                Err(err) => return Err(TestCaseError::fail(format!("rotated export failed: {err}"))),
            };
            prop_assert_eq!(&first.bytes, &third.bytes);
            prop_assert_eq!(&first.digest, &third.digest);
        }
    }

    #[test]
    fn export_rejects_duplicate_keys_and_records_after_head(
        namespace in namespace_strategy(),
        key in key_strategy(),
        val_a in prop::collection::vec(any::<u8>(), 0..32),
        val_b in prop::collection::vec(any::<u8>(), 0..32),
        journal_head in 1u64..=1_000_000u64,
        delta in 1u64..=1_000u64,
    ) {
        let dup_a = SnapshotRecord::of(key.clone(), &val_a, 0);
        let dup_b = SnapshotRecord::of(key.clone(), &val_b, journal_head);
        let dup_res = export(&namespace, journal_head, &[dup_a, dup_b]);
        prop_assert!(
            matches!(dup_res, Err(NamespaceSnapshotError::DuplicateKey(ref k)) if k == &key),
            "expected DuplicateKey({key}), got {:?}",
            dup_res
        );

        let late_seq = journal_head.saturating_add(delta);
        let late_rec = SnapshotRecord::of(key.clone(), &val_a, late_seq);
        let late_res = export(&namespace, journal_head, &[late_rec]);
        prop_assert!(
            matches!(
                late_res,
                Err(NamespaceSnapshotError::AfterHead {
                    key: ref k,
                    last_seq,
                    journal_head: head,
                }) if k == &key && last_seq == late_seq && head == journal_head
            ),
            "expected AfterHead, got {:?}",
            late_res
        );
    }

    #[test]
    fn export_rejects_values_exceeding_i64_max(
        namespace in namespace_strategy(),
        key in key_strategy(),
        excess in 1u64..=1_000_000u64,
    ) {
        let over = i64::MAX.unsigned_abs().saturating_add(excess);

        let head_res = export(&namespace, over, &[]);
        prop_assert!(
            matches!(head_res, Err(NamespaceSnapshotError::TooLarge("journal_head"))),
            "expected TooLarge(journal_head), got {:?}",
            head_res
        );

        let mut rec = SnapshotRecord::of(key, b"payload", 0);
        rec.value_len = over;
        let len_res = export(&namespace, 1, &[rec]);
        prop_assert!(
            matches!(len_res, Err(NamespaceSnapshotError::TooLarge("value_len"))),
            "expected TooLarge(value_len), got {:?}",
            len_res
        );
    }

    #[test]
    fn verify_rebuild_rejects_tampered_bytes_wrong_namespace_and_wrong_head(
        namespace in namespace_strategy(),
        key in key_strategy(),
        value in prop::collection::vec(any::<u8>(), 0..64),
        last_seq in 0u64..=500_000u64,
        slack in 0u64..=10_000u64,
        flip_idx in 0usize..4096usize,
    ) {
        let journal_head = last_seq.saturating_add(slack);
        let records = vec![SnapshotRecord::of(key, &value, last_seq)];
        let snapshot = match export(&namespace, journal_head, &records) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("export failed: {err}"))),
        };

        prop_assert!(!snapshot.bytes.is_empty());
        let mut tampered = snapshot.bytes.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 0x01;

        let tamper_res = verify_rebuild(
            &tampered,
            &snapshot.digest,
            &namespace,
            journal_head,
            &records,
        );
        prop_assert!(
            matches!(
                tamper_res,
                Err(NamespaceSnapshotError::DigestMismatch { ref actual, ref expected })
                    if actual != expected && expected == &snapshot.digest
            ),
            "expected DigestMismatch, got {:?}",
            tamper_res
        );

        let other_ns = format!("{namespace}-other");
        let ns_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &other_ns,
            journal_head,
            &records,
        );
        prop_assert!(
            matches!(ns_res, Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == journal_head),
            "expected RebuildMismatch for wrong namespace, got {:?}",
            ns_res
        );

        let other_head = journal_head.saturating_add(1);
        let head_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &namespace,
            other_head,
            &records,
        );
        prop_assert!(
            matches!(head_res, Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == other_head),
            "expected RebuildMismatch for wrong head, got {:?}",
            head_res
        );
    }

    #[test]
    fn read_rejects_arbitrary_non_parquet_bytes_without_panicking(
        garbage in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let res = read(&garbage);
        prop_assert!(
            matches!(
                res,
                Err(NamespaceSnapshotError::Parquet(_) | NamespaceSnapshotError::Shape(_))
            ),
            "expected Parquet or Shape error on arbitrary bytes, got {:?}",
            res
        );
    }
}

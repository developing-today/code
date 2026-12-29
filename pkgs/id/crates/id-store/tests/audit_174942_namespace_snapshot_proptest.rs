#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::namespace_snapshot` covering
//! deterministic Parquet export/read round-trips, input-order independence,
//! digest sensitivity, and validation error paths.

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

fn state_strategy() -> impl Strategy<Value = BTreeMap<String, (Vec<u8>, u64)>> {
    prop::collection::btree_map(
        "[a-z0-9/_.-]{1,24}",
        (prop::collection::vec(any::<u8>(), 0..96), 0u64..10_000),
        1..16,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn export_is_deterministic_and_permutation_invariant(
        namespace in "[a-z0-9_-]{1,20}",
        state in state_strategy(),
        head_slack in 0u64..500,
    ) {
        let max_seq = state.values().map(|(_, s)| *s).max().unwrap_or(0);
        let journal_head = max_seq.saturating_add(head_slack);

        let forward = rows_of(&state);
        let mut reversed = forward.clone();
        reversed.reverse();

        let snap_a = export(&namespace, journal_head, &forward).unwrap();
        let snap_b = export(&namespace, journal_head, &reversed).unwrap();

        prop_assert_eq!(&snap_a.bytes, &snap_b.bytes);
        prop_assert_eq!(&snap_a.digest, &snap_b.digest);
        prop_assert_eq!(&snap_a.digest, &snapshot_digest(&snap_a.bytes));
        prop_assert_eq!(snap_a.rows, state.len());

        let contents = read(&snap_a.bytes).unwrap().unwrap();
        prop_assert_eq!(&contents.namespace, &namespace);
        prop_assert_eq!(contents.journal_head, journal_head);
        prop_assert_eq!(&contents.records, &forward);

        prop_assert!(
            verify_rebuild(&snap_a.bytes, &snap_a.digest, &contents.namespace, journal_head, &contents.records)
                .is_ok()
        );
    }

    #[test]
    fn duplicate_key_and_after_head_records_are_rejected(
        namespace in "[a-z0-9_-]{1,16}",
        key in "[a-z0-9/_.-]{1,16}",
        val_a in prop::collection::vec(any::<u8>(), 0..32),
        val_b in prop::collection::vec(any::<u8>(), 0..32),
        head in 0u64..1000,
        delta in 1u64..500,
    ) {
        let dup_records = vec![
            SnapshotRecord::of(&key, &val_a, head),
            SnapshotRecord::of(&key, &val_b, head),
        ];
        let dup_err = export(&namespace, head, &dup_records).unwrap_err();
        prop_assert!(matches!(dup_err, NamespaceSnapshotError::DuplicateKey(_)));

        let future_record = vec![SnapshotRecord::of(&key, &val_a, head.saturating_add(delta))];
        let head_err = export(&namespace, head, &future_record).unwrap_err();
        prop_assert!(matches!(head_err, NamespaceSnapshotError::AfterHead { .. }), "expected AfterHead");
    }

    #[test]
    fn verify_rebuild_detects_digest_scope_and_record_mismatches(
        namespace in "[a-z0-9_-]{1,16}",
        state in state_strategy(),
        bit_pos in any::<prop::sample::Index>(),
    ) {
        let journal_head = state.values().map(|(_, s)| *s).max().unwrap_or(0);
        let records = rows_of(&state);
        let snap = export(&namespace, journal_head, &records).unwrap();

        // Single-bit flip in snapshot bytes must trigger DigestMismatch.
        let mut tampered = snap.bytes.clone();
        let idx = bit_pos.index(tampered.len());
        tampered[idx] ^= 0x01;
        let digest_err = verify_rebuild(&tampered, &snap.digest, &namespace, journal_head, &records)
            .unwrap_err();
        prop_assert!(matches!(digest_err, NamespaceSnapshotError::DigestMismatch { .. }), "expected DigestMismatch");

        // Wrong namespace or wrong journal_head must trigger RebuildMismatch.
        let wrong_ns = format!("{namespace}-other");
        let ns_err = verify_rebuild(&snap.bytes, &snap.digest, &wrong_ns, journal_head, &records)
            .unwrap_err();
        prop_assert!(matches!(ns_err, NamespaceSnapshotError::RebuildMismatch { .. }), "expected RebuildMismatch");

        let head_err = verify_rebuild(
            &snap.bytes,
            &snap.digest,
            &namespace,
            journal_head.saturating_add(1),
            &records,
        )
        .unwrap_err();
        prop_assert!(matches!(head_err, NamespaceSnapshotError::RebuildMismatch { .. }), "expected RebuildMismatch");

        // Dropping a row from rebuilt must trigger RebuildMismatch.
        let mut fewer = records.clone();
        fewer.pop();
        let row_err = verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &fewer)
            .unwrap_err();
        prop_assert!(matches!(row_err, NamespaceSnapshotError::RebuildMismatch { .. }), "expected RebuildMismatch");
    }

    #[test]
    fn empty_snapshot_roundtrips_as_none_and_rejects_nonempty_rebuild(
        namespace in "[a-z0-9_-]{1,16}",
        journal_head in 0u64..1000,
        key in "[a-z0-9/_.-]{1,12}",
        val in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let snap = export(&namespace, journal_head, &[]).unwrap();
        prop_assert_eq!(snap.rows, 0);
        prop_assert!(read(&snap.bytes).unwrap().is_none());
        prop_assert!(verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &[]).is_ok());

        let non_empty = vec![SnapshotRecord::of(&key, &val, journal_head)];
        let err = verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &non_empty)
            .unwrap_err();
        prop_assert!(matches!(err, NamespaceSnapshotError::RebuildMismatch { .. }), "expected RebuildMismatch");
    }
}

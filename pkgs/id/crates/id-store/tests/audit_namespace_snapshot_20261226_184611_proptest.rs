//! Property-based tests for [`id_store::namespace_snapshot`] (Refs #4405, #20785).
//!
//! Validates deterministic Parquet export, permutation invariance, empty-snapshot
//! semantics, duplicate-key / after-head / INT64-overflow rejection, rebuild
//! verification under byte or state tampering, and malformed-input resilience.

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

const MAX_I64_U64: u64 = 9_223_372_036_854_775_807;

fn key_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_./-]{1,24}"
}

fn namespace_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}"
}

fn state_strategy(
    min_entries: usize,
    max_entries: usize,
) -> impl Strategy<Value = (u64, BTreeMap<String, (Vec<u8>, u64)>)> {
    (0_u64..=1_000_000_u64).prop_flat_map(move |head| {
        prop::collection::btree_map(
            key_strategy(),
            (prop::collection::vec(any::<u8>(), 0..=64), 0_u64..=head),
            min_entries..=max_entries,
        )
        .prop_map(move |map| (head, map))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn export_is_deterministic_under_permutations_and_roundtrips_via_read(
        namespace in namespace_strategy(),
        (journal_head, state) in state_strategy(1, 16),
        rotate_by in 0_usize..32,
    ) {
        let canonical_rows = rows_of(&state);
        let mut permuted = canonical_rows.clone();
        permuted.reverse();
        if !permuted.is_empty() {
            let shift = rotate_by % permuted.len();
            permuted.rotate_left(shift);
        }

        let snap_a = export(&namespace, journal_head, &canonical_rows)
            .map_err(|err| TestCaseError::fail(format!("canonical export failed: {err}")))?;
        let snap_b = export(&namespace, journal_head, &permuted)
            .map_err(|err| TestCaseError::fail(format!("permuted export failed: {err}")))?;

        prop_assert_eq!(&snap_a.bytes, &snap_b.bytes);
        prop_assert_eq!(&snap_a.digest, &snap_b.digest);
        prop_assert_eq!(snap_a.rows, state.len());
        prop_assert_eq!(&snap_a.namespace, &namespace);
        prop_assert_eq!(snap_a.journal_head, journal_head);
        prop_assert_eq!(&snap_a.digest, &snapshot_digest(&snap_a.bytes));
        prop_assert!(snap_a.digest.starts_with("blake3:"));
        prop_assert_eq!(snap_a.digest.len(), 71);

        let decoded = read(&snap_a.bytes)
            .map_err(|err| TestCaseError::fail(format!("read failed: {err}")))?;
        let Some(contents) = decoded else {
            return Err(TestCaseError::fail("non-empty snapshot decoded as None"));
        };
        prop_assert_eq!(&contents.namespace, &namespace);
        prop_assert_eq!(contents.journal_head, journal_head);
        prop_assert_eq!(&contents.records, &canonical_rows);

        verify_rebuild(
            &snap_a.bytes,
            &snap_a.digest,
            &namespace,
            journal_head,
            &permuted,
        )
        .map_err(|err| TestCaseError::fail(format!("verify_rebuild failed: {err}")))?;
    }

    #[test]
    fn empty_export_roundtrips_to_none_and_verifies_empty_rebuild(
        namespace in namespace_strategy(),
        journal_head in 0_u64..=MAX_I64_U64,
        extra_key in key_strategy(),
        extra_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let snap = export(&namespace, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("empty export failed: {err}")))?;
        prop_assert_eq!(snap.rows, 0);
        prop_assert_eq!(&snap.namespace, &namespace);
        prop_assert_eq!(snap.journal_head, journal_head);
        prop_assert_eq!(&snap.digest, &snapshot_digest(&snap.bytes));

        let decoded = read(&snap.bytes)
            .map_err(|err| TestCaseError::fail(format!("empty read failed: {err}")))?;
        prop_assert_eq!(decoded, None);

        verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("empty verify_rebuild failed: {err}")))?;

        let extra = SnapshotRecord::of(extra_key, &extra_val, 0);
        let mismatch = verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &[extra]);
        prop_assert!(matches!(
            mismatch,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == journal_head
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn export_rejects_duplicate_keys_after_head_and_int64_overflow(
        namespace in namespace_strategy(),
        (journal_head, state) in state_strategy(1, 8),
        late_delta in 1_u64..=10_000_u64,
        overflow_extra in 1_u64..=10_000_u64,
        dup_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let rows = rows_of(&state);
        let Some(first) = rows.first() else {
            return Err(TestCaseError::fail("expected non-empty rows"));
        };

        // Duplicate key rejection
        let mut with_dup = rows.clone();
        with_dup.push(SnapshotRecord::of(first.key.clone(), &dup_val, first.last_seq));
        let dup_err = export(&namespace, journal_head, &with_dup);
        prop_assert!(matches!(
            dup_err,
            Err(NamespaceSnapshotError::DuplicateKey(ref key)) if key == &first.key
        ));

        // After-head rejection
        let late_seq = journal_head.saturating_add(late_delta);
        if late_seq > journal_head {
            let mut with_late = rows.clone();
            if let Some(slot) = with_late.first_mut() {
                slot.last_seq = late_seq;
            }
            let late_err = export(&namespace, journal_head, &with_late);
            prop_assert!(matches!(
                late_err,
                Err(NamespaceSnapshotError::AfterHead {
                    ref key,
                    last_seq,
                    journal_head: err_head,
                }) if key == &first.key && last_seq == late_seq && err_head == journal_head
            ), "expected the asserted condition to hold");
        }

        // INT64 overflow on journal_head
        let huge_head = MAX_I64_U64.saturating_add(overflow_extra);
        let head_err = export(&namespace, huge_head, &rows);
        prop_assert!(matches!(
            head_err,
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ));

        // INT64 overflow on value_len
        let mut with_huge_len = rows;
        if let Some(slot) = with_huge_len.first_mut() {
            slot.value_len = MAX_I64_U64.saturating_add(overflow_extra);
        }
        let len_err = export(&namespace, journal_head, &with_huge_len);
        prop_assert!(matches!(
            len_err,
            Err(NamespaceSnapshotError::TooLarge("value_len"))
        ));
    }

    #[test]
    fn verify_rebuild_detects_byte_tampering_and_state_divergence(
        namespace in namespace_strategy(),
        (journal_head, state) in state_strategy(1, 10),
        flip_pos in 0_usize..4096,
        flip_bit in 0_u8..8,
    ) {
        let rows = rows_of(&state);
        let snap = export(&namespace, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        // Byte tampering is caught by DigestMismatch
        if !snap.bytes.is_empty() {
            let mut tampered = snap.bytes.clone();
            let idx = flip_pos % tampered.len();
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 1_u8 << flip_bit;
            }
            let err = verify_rebuild(&tampered, &snap.digest, &namespace, journal_head, &rows);
            prop_assert!(matches!(
                err,
                Err(NamespaceSnapshotError::DigestMismatch { ref actual, ref expected })
                    if expected == &snap.digest && actual != &snap.digest
            ), "expected the asserted condition to hold");
        }

        // Wrong namespace is caught by RebuildMismatch
        let other_ns = format!("{namespace}-other");
        let ns_err = verify_rebuild(&snap.bytes, &snap.digest, &other_ns, journal_head, &rows);
        prop_assert!(matches!(
            ns_err,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == journal_head
        ), "expected the asserted condition to hold");

        // Wrong journal_head is caught by RebuildMismatch
        let other_head = journal_head.saturating_add(1);
        let head_err = verify_rebuild(&snap.bytes, &snap.digest, &namespace, other_head, &rows);
        prop_assert!(matches!(
            head_err,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == other_head
        ), "expected the asserted condition to hold");

        // Divergent record payload is caught by RebuildMismatch
        let mut altered_rows = rows;
        if let Some(slot) = altered_rows.first_mut() {
            slot.value_len = slot.value_len.saturating_add(1);
        }
        let rec_err = verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &altered_rows);
        prop_assert!(matches!(
            rec_err,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == journal_head
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn read_rejects_arbitrary_non_parquet_bytes_without_panicking(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        prop_assume!(!bytes.ends_with(b"PAR1"));
        let res = read(&bytes);
        prop_assert!(res.is_err());
    }

    #[test]
    fn rows_of_preserves_key_order_lengths_and_blake3_digests(
        (_, state) in state_strategy(0, 20),
    ) {
        let rows = rows_of(&state);
        prop_assert_eq!(rows.len(), state.len());
        for pair in rows.windows(2) {
            prop_assert!(pair[0].key < pair[1].key);
        }
        for (row, (key, (value, seq))) in rows.iter().zip(state.iter()) {
            prop_assert_eq!(&row.key, key);
            prop_assert_eq!(row.last_seq, *seq);
            let expected_len = u64::try_from(value.len()).unwrap_or(u64::MAX);
            prop_assert_eq!(row.value_len, expected_len);
            let value_hex = blake3::hash(value).to_hex();
            prop_assert_eq!(&row.value_digest, value_hex.as_str());
        }
    }
}

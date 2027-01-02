//! Property-based tests for `id_store::namespace_snapshot`
//! (run `20270102-102757`, Refs #4405, #25105).

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

const MAX_I64_AS_U64: u64 = i64::MAX.cast_unsigned();

fn arb_namespace() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,23}"
}

fn arb_key() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9/_.-]{0,23}"
}

fn arb_state(
    max_head: u64,
    min_entries: usize,
    max_entries: usize,
) -> impl Strategy<Value = BTreeMap<String, (Vec<u8>, u64)>> {
    prop::collection::btree_map(
        arb_key(),
        (prop::collection::vec(any::<u8>(), 0..=64), 0u64..=max_head),
        min_entries..=max_entries,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn snapshot_record_of_and_digest_are_deterministic_and_well_formed(
        key in arb_key(),
        value in prop::collection::vec(any::<u8>(), 0..=128),
        last_seq in 0u64..=MAX_I64_AS_U64,
        raw in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let rec = SnapshotRecord::of(key.clone(), &value, last_seq);
        prop_assert_eq!(&rec.key, &key);
        prop_assert_eq!(rec.last_seq, last_seq);
        let expected_len = u64::try_from(value.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion: {err}")))?;
        prop_assert_eq!(rec.value_len, expected_len);
        prop_assert_eq!(rec.value_digest.len(), 64);
        prop_assert!(
            rec.value_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );

        let d1 = snapshot_digest(&raw);
        let d2 = snapshot_digest(&raw);
        prop_assert_eq!(&d1, &d2);
        prop_assert!(d1.starts_with("blake3:"));
        prop_assert_eq!(d1.len(), 71);
    }

    #[test]
    fn export_read_roundtrip_and_verify_rebuild_succeed(
        ns in arb_namespace(),
        head in 0u64..=10_000,
        state in arb_state(10_000, 1, 8),
    ) {
        let max_seq = state.values().map(|(_, seq)| *seq).max().unwrap_or(0);
        let journal_head = head.max(max_seq);
        let rows = rows_of(&state);

        let snap = export(&ns, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("export: {err}")))?;
        prop_assert_eq!(&snap.namespace, &ns);
        prop_assert_eq!(snap.journal_head, journal_head);
        prop_assert_eq!(snap.rows, rows.len());
        prop_assert_eq!(&snap.digest, &snapshot_digest(&snap.bytes));

        let contents = read(&snap.bytes)
            .map_err(|err| TestCaseError::fail(format!("read: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected non-empty snapshot contents"))?;
        prop_assert_eq!(&contents.namespace, &ns);
        prop_assert_eq!(contents.journal_head, journal_head);
        prop_assert_eq!(&contents.records, &rows);

        verify_rebuild(&snap.bytes, &snap.digest, &ns, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("verify_rebuild: {err}")))?;
    }

    #[test]
    fn export_is_permutation_invariant_for_bytes_and_digest(
        ns in arb_namespace(),
        state in arb_state(5_000, 2, 8),
        rotate_by in 0usize..16,
    ) {
        let journal_head = state.values().map(|(_, seq)| *seq).max().unwrap_or(0);
        let forward = rows_of(&state);
        let mut reversed = forward.clone();
        reversed.reverse();
        let mut rotated = forward.clone();
        let rot = rotate_by % rotated.len();
        rotated.rotate_left(rot);

        let s_fwd = export(&ns, journal_head, &forward)
            .map_err(|err| TestCaseError::fail(format!("export fwd: {err}")))?;
        let s_rev = export(&ns, journal_head, &reversed)
            .map_err(|err| TestCaseError::fail(format!("export rev: {err}")))?;
        let s_rot = export(&ns, journal_head, &rotated)
            .map_err(|err| TestCaseError::fail(format!("export rot: {err}")))?;

        prop_assert_eq!(&s_fwd.bytes, &s_rev.bytes);
        prop_assert_eq!(&s_fwd.digest, &s_rev.digest);
        prop_assert_eq!(&s_fwd.bytes, &s_rot.bytes);
        prop_assert_eq!(&s_fwd.digest, &s_rot.digest);
    }

    #[test]
    fn empty_export_reads_none_and_rejects_nonempty_rebuild(
        ns in arb_namespace(),
        journal_head in 0u64..=MAX_I64_AS_U64,
        extra_key in arb_key(),
    ) {
        let empty = export(&ns, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("export empty: {err}")))?;
        prop_assert_eq!(empty.rows, 0);
        let parsed = read(&empty.bytes)
            .map_err(|err| TestCaseError::fail(format!("read empty: {err}")))?;
        prop_assert!(parsed.is_none());

        verify_rebuild(&empty.bytes, &empty.digest, &ns, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("verify empty: {err}")))?;

        let extra = SnapshotRecord::of(extra_key, b"payload", 0);
        match verify_rebuild(&empty.bytes, &empty.digest, &ns, journal_head, &[extra]) {
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: got }) => {
                prop_assert_eq!(got, journal_head);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RebuildMismatch for non-empty rebuild against empty snapshot, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn export_rejects_duplicate_keys_and_after_head_records(
        ns in arb_namespace(),
        dup_key in arb_key(),
        val_a in prop::collection::vec(any::<u8>(), 0..=16),
        val_b in prop::collection::vec(any::<u8>(), 0..=16),
        head in 0u64..=10_000,
        delta in 1u64..=1_000,
    ) {
        let r1 = SnapshotRecord::of(dup_key.clone(), &val_a, 0);
        let r2 = SnapshotRecord::of(dup_key.clone(), &val_b, head);
        match export(&ns, head, &[r1, r2]) {
            Err(NamespaceSnapshotError::DuplicateKey(got)) => prop_assert_eq!(got, dup_key.clone()),
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected DuplicateKey, got {other:?}"
                )));
            }
        }

        let late_seq = head.saturating_add(delta);
        let late = SnapshotRecord::of(dup_key.clone(), &val_a, late_seq);
        match export(&ns, head, &[late]) {
            Err(NamespaceSnapshotError::AfterHead {
                key,
                last_seq,
                journal_head,
            }) => {
                prop_assert_eq!(key, dup_key);
                prop_assert_eq!(last_seq, late_seq);
                prop_assert_eq!(journal_head, head);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected AfterHead, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn export_rejects_int64_overflow_for_head_and_value_len(
        ns in arb_namespace(),
        key in arb_key(),
        over in 1u64..=100_000,
    ) {
        let bad_head = MAX_I64_AS_U64.saturating_add(over);
        match export(&ns, bad_head, &[]) {
            Err(NamespaceSnapshotError::TooLarge(field)) => {
                prop_assert_eq!(field, "journal_head");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected TooLarge(journal_head), got {other:?}"
                )));
            }
        }

        let bad_len_record = SnapshotRecord {
            key,
            value_digest: "0".repeat(64),
            value_len: MAX_I64_AS_U64.saturating_add(over),
            last_seq: 0,
        };
        match export(&ns, 0, &[bad_len_record]) {
            Err(NamespaceSnapshotError::TooLarge(field)) => {
                prop_assert_eq!(field, "value_len");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected TooLarge(value_len), got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn verify_rebuild_rejects_tampered_bytes_wrong_scope_and_wrong_head(
        ns in arb_namespace(),
        state in arb_state(5_000, 1, 6),
        flip_pos in 0usize..256,
    ) {
        let journal_head = state.values().map(|(_, seq)| *seq).max().unwrap_or(0);
        let rows = rows_of(&state);
        let snap = export(&ns, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("export: {err}")))?;

        let mut tampered = snap.bytes.clone();
        let idx = flip_pos % tampered.len();
        if let Some(byte) = tampered.get_mut(idx) {
            *byte ^= 0x01;
        }
        match verify_rebuild(&tampered, &snap.digest, &ns, journal_head, &rows) {
            Err(NamespaceSnapshotError::DigestMismatch { actual, expected }) => {
                prop_assert_eq!(expected, snap.digest.clone());
                prop_assert_ne!(&actual, &snap.digest);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected DigestMismatch on byte flip, got {other:?}"
                )));
            }
        }

        let other_ns = format!("{ns}-other");
        match verify_rebuild(&snap.bytes, &snap.digest, &other_ns, journal_head, &rows) {
            Err(NamespaceSnapshotError::RebuildMismatch { .. }) => {}
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RebuildMismatch on wrong namespace, got {other:?}"
                )));
            }
        }

        let other_head = journal_head.saturating_add(1);
        match verify_rebuild(&snap.bytes, &snap.digest, &ns, other_head, &rows) {
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: got }) => {
                prop_assert_eq!(got, other_head);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RebuildMismatch on wrong head, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn read_rejects_arbitrary_non_parquet_bytes_without_panicking(
        garbage in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(!garbage.starts_with(b"PAR1"));
        prop_assert!(read(&garbage).is_err());
    }
}

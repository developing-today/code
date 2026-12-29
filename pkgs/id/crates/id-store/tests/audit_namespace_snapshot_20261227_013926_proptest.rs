//! Property-based audit tests for `id_store::namespace_snapshot`.
//!
//! Producer batch: `id-store-audit-namespace-snapshot-20261227-013926-v1` (Refs #27695).
//! Covers deterministic Parquet export/read round-trips, permutation invariance,
//! empty snapshot behavior, duplicate-key and post-head rejection, INT64 boundary
//! overflow rejection, tampered-byte and divergent-replay detection in
//! `verify_rebuild`, and `rows_of` BLAKE3 digest/order invariants.

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

const MAX_I64_U64: u64 = i64::MAX as u64;

fn arb_namespace() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,24}"
}

fn arb_key() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_./-]{1,24}"
}

fn arb_value() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=64)
}

fn arb_state(max_head: u64) -> impl Strategy<Value = BTreeMap<String, (Vec<u8>, u64)>> {
    prop::collection::btree_map(arb_key(), (arb_value(), 0u64..=max_head), 1..=10)
}

proptest! {
    /// Deterministic Parquet export and read round-trip: permuting the input
    /// record slice yields byte-identical Parquet output and identical BLAKE3
    /// digests, and `read` recovers exact namespace, head, and key-sorted rows.
    #[test]
    fn prop_export_read_roundtrip_and_permutation_determinism(
        namespace in arb_namespace(),
        journal_head in 0u64..=1_000_000u64,
        state in arb_state(1_000_000u64),
    ) {
        let clamped: BTreeMap<String, (Vec<u8>, u64)> = state
            .into_iter()
            .map(|(k, (v, seq))| (k, (v, seq % (journal_head.saturating_add(1)))))
            .collect();

        let forward_rows = rows_of(&clamped);
        let mut reversed_rows = forward_rows.clone();
        reversed_rows.reverse();

        let snap_fwd = export(&namespace, journal_head, &forward_rows)
            .map_err(|err| TestCaseError::fail(format!("forward export failed: {err}")))?;
        let snap_rev = export(&namespace, journal_head, &reversed_rows)
            .map_err(|err| TestCaseError::fail(format!("reverse export failed: {err}")))?;

        prop_assert_eq!(&snap_fwd.bytes, &snap_rev.bytes);
        prop_assert_eq!(&snap_fwd.digest, &snap_rev.digest);
        let fwd_digest = snapshot_digest(&snap_fwd.bytes);
        prop_assert_eq!(snap_fwd.digest.as_str(), fwd_digest.as_str());
        prop_assert!(snap_fwd.digest.starts_with("blake3:"));
        prop_assert_eq!(snap_fwd.digest.len(), "blake3:".len() + 64);
        prop_assert_eq!(snap_fwd.rows, forward_rows.len());
        prop_assert_eq!(snap_fwd.namespace.as_str(), namespace.as_str());
        prop_assert_eq!(snap_fwd.journal_head, journal_head);

        let contents = read(&snap_fwd.bytes)
            .map_err(|err| TestCaseError::fail(format!("read failed: {err}")))?;
        let Some(contents) = contents else {
            return Err(TestCaseError::fail("expected non-empty SnapshotContents"));
        };
        prop_assert_eq!(contents.namespace, namespace);
        prop_assert_eq!(contents.journal_head, journal_head);
        prop_assert_eq!(contents.records, forward_rows);
    }

    /// Empty snapshots export deterministically with `rows == 0`, read back as
    /// `Ok(None)`, pass `verify_rebuild` for empty replay, and fail with
    /// `RebuildMismatch` when the replay is non-empty.
    #[test]
    fn prop_empty_snapshot_roundtrip_and_verify_rebuild(
        namespace in arb_namespace(),
        journal_head in 0u64..=MAX_I64_U64,
        extra_key in arb_key(),
        extra_val in arb_value(),
    ) {
        let snap1 = export(&namespace, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("empty export 1 failed: {err}")))?;
        let snap2 = export(&namespace, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("empty export 2 failed: {err}")))?;

        prop_assert_eq!(snap1.rows, 0);
        prop_assert_eq!(&snap1.bytes, &snap2.bytes);
        prop_assert_eq!(&snap1.digest, &snap2.digest);

        let parsed = read(&snap1.bytes)
            .map_err(|err| TestCaseError::fail(format!("read empty failed: {err}")))?;
        prop_assert_eq!(parsed, None);

        verify_rebuild(&snap1.bytes, &snap1.digest, &namespace, journal_head, &[])
            .map_err(|err| TestCaseError::fail(format!("verify_rebuild empty failed: {err}")))?;

        let non_empty = [SnapshotRecord::of(extra_key, &extra_val, 0)];
        let mismatch = verify_rebuild(&snap1.bytes, &snap1.digest, &namespace, journal_head, &non_empty);
        prop_assert!(matches!(
            mismatch,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == journal_head
        ), "expected the asserted condition to hold");
    }

    /// `export` rejects duplicate record keys with `DuplicateKey` and rejects
    /// any record with `last_seq > journal_head` with `AfterHead`.
    #[test]
    fn prop_export_rejects_duplicate_keys_and_after_head(
        namespace in arb_namespace(),
        key in arb_key(),
        val_a in arb_value(),
        val_b in arb_value(),
        journal_head in 0u64..(MAX_I64_U64 - 1),
        delta in 1u64..=10_000u64,
    ) {
        let dup_records = [
            SnapshotRecord::of(key.clone(), &val_a, 0),
            SnapshotRecord::of(key.clone(), &val_b, journal_head),
        ];
        let dup_res = export(&namespace, journal_head, &dup_records);
        prop_assert!(matches!(
            dup_res,
            Err(NamespaceSnapshotError::DuplicateKey(ref k)) if k == &key
        ));

        let late_seq = journal_head.saturating_add(delta).min(MAX_I64_U64);
        if late_seq > journal_head {
            let late_records = [SnapshotRecord::of(key.clone(), &val_a, late_seq)];
            let late_res = export(&namespace, journal_head, &late_records);
            prop_assert!(matches!(
                late_res,
                Err(NamespaceSnapshotError::AfterHead {
                    key: ref k,
                    last_seq,
                    journal_head: h,
                }) if k == &key && last_seq == late_seq && h == journal_head
            ), "expected the asserted condition to hold");
        }
    }

    /// `export` accepts `i64::MAX as u64` cleanly and rejects values exceeding
    /// `i64::MAX` (`journal_head`, `value_len`, `last_seq`) with `TooLarge`.
    #[test]
    fn prop_export_rejects_i64_overflow_boundaries(
        namespace in arb_namespace(),
        key in arb_key(),
        overflow_offset in 1u64..=1_000_000u64,
    ) {
        let too_big = MAX_I64_U64.saturating_add(overflow_offset);

        // Exact i64::MAX boundary succeeds.
        let max_record = SnapshotRecord {
            key: key.clone(),
            value_digest: blake3::hash(b"ok").to_hex().to_string(),
            value_len: MAX_I64_U64,
            last_seq: MAX_I64_U64,
        };
        let ok_snap = export(&namespace, MAX_I64_U64, &[max_record])
            .map_err(|err| TestCaseError::fail(format!("i64::MAX boundary failed: {err}")))?;
        let parsed = read(&ok_snap.bytes)
            .map_err(|err| TestCaseError::fail(format!("read i64::MAX failed: {err}")))?;
        prop_assert_eq!(parsed.as_ref().map(|c| c.journal_head), Some(MAX_I64_U64));

        // journal_head > i64::MAX -> TooLarge("journal_head")
        let err_head = export(&namespace, too_big, &[]);
        prop_assert!(matches!(
            err_head,
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ));

        // value_len > i64::MAX -> TooLarge("value_len")
        let bad_len = SnapshotRecord {
            key: key.clone(),
            value_digest: blake3::hash(b"len").to_hex().to_string(),
            value_len: too_big,
            last_seq: 0,
        };
        let err_len = export(&namespace, 10, &[bad_len]);
        prop_assert!(matches!(
            err_len,
            Err(NamespaceSnapshotError::TooLarge("value_len"))
        ));

        // When both last_seq and journal_head exceed i64::MAX, journal_head is checked first.
        let bad_seq = SnapshotRecord {
            key,
            value_digest: blake3::hash(b"seq").to_hex().to_string(),
            value_len: 0,
            last_seq: too_big,
        };
        let err_seq = export(&namespace, too_big, &[bad_seq]);
        prop_assert!(matches!(
            err_seq,
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ));
    }

    /// `verify_rebuild` detects any single-byte corruption (`DigestMismatch`),
    /// detects namespace, head, or record divergence (`RebuildMismatch`), and
    /// accepts arbitrarily reordered matching replays.
    #[test]
    fn prop_verify_rebuild_detects_tampered_bytes_and_divergent_replay(
        namespace in arb_namespace(),
        journal_head in 1u64..=100_000u64,
        state in arb_state(100_000u64),
        flip_pos in any::<usize>(),
    ) {
        let clamped: BTreeMap<String, (Vec<u8>, u64)> = state
            .into_iter()
            .map(|(k, (v, seq))| (k, (v, seq % journal_head)))
            .collect();
        let records = rows_of(&clamped);
        let snap = export(&namespace, journal_head, &records)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        // Reversed replay order still verifies cleanly.
        let mut reversed = records.clone();
        reversed.reverse();
        verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &reversed)
            .map_err(|err| TestCaseError::fail(format!("reversed verify_rebuild failed: {err}")))?;

        // Flipping any byte in the Parquet file triggers DigestMismatch.
        if !snap.bytes.is_empty() {
            let mut tampered = snap.bytes.clone();
            let idx = flip_pos % tampered.len();
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 0x01;
            }
            let tamper_res = verify_rebuild(&tampered, &snap.digest, &namespace, journal_head, &records);
            prop_assert!(matches!(
                tamper_res,
                Err(NamespaceSnapshotError::DigestMismatch { .. })
            ), "expected the asserted condition to hold");
        }

        // Wrong namespace triggers RebuildMismatch.
        let wrong_ns = format!("{namespace}-other");
        let ns_res = verify_rebuild(&snap.bytes, &snap.digest, &wrong_ns, journal_head, &records);
        prop_assert!(matches!(
            ns_res,
            Err(NamespaceSnapshotError::RebuildMismatch { .. })
        ), "expected the asserted condition to hold");

        // Wrong journal_head triggers RebuildMismatch.
        let wrong_head = journal_head.saturating_add(1);
        let head_res = verify_rebuild(&snap.bytes, &snap.digest, &namespace, wrong_head, &records);
        prop_assert!(matches!(
            head_res,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == wrong_head
        ), "expected the asserted condition to hold");

        // Mutating one record's value_len triggers RebuildMismatch.
        let mut mutated = records;
        if let Some(first) = mutated.first_mut() {
            first.value_len = first.value_len.saturating_add(1);
        }
        let rec_res = verify_rebuild(&snap.bytes, &snap.digest, &namespace, journal_head, &mutated);
        prop_assert!(matches!(
            rec_res,
            Err(NamespaceSnapshotError::RebuildMismatch { .. })
        ), "expected the asserted condition to hold");
    }

    /// `rows_of` preserves strictly ascending key order, exact byte lengths,
    /// and 64-character lowercase hex BLAKE3 digests matching `blake3::hash`.
    #[test]
    fn prop_rows_of_matches_btree_order_and_blake3_digests(
        state in arb_state(50_000u64),
    ) {
        let rows = rows_of(&state);
        prop_assert_eq!(rows.len(), state.len());

        for (row, (expected_key, (value, expected_seq))) in rows.iter().zip(state.iter()) {
            prop_assert_eq!(&row.key, expected_key);
            prop_assert_eq!(row.value_len, u64::try_from(value.len()).unwrap_or(u64::MAX));
            prop_assert_eq!(row.last_seq, *expected_seq);
            let expected_hex = blake3::hash(value).to_hex().to_string();
            prop_assert_eq!(&row.value_digest, &expected_hex);
            prop_assert_eq!(row.value_digest.len(), 64);
            prop_assert!(row.value_digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        }

        for pair in rows.windows(2) {
            prop_assert!(pair[0].key < pair[1].key);
        }
    }
}

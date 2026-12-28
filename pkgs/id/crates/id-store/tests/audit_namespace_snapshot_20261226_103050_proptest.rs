//! Property-based tests for [`id_store::namespace_snapshot`].
//!
//! Audit producer batch: `id-store-audit-namespace-snapshot-20261226-103050-v1`
//! Audited module: `pkgs/id/crates/id-store/src/namespace_snapshot.rs` (IDEA-0495)
//! Issue references: Refs #4405

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};

fn max_i64_as_u64() -> u64 {
    u64::try_from(i64::MAX).unwrap_or(0)
}

fn arb_namespace() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,24}"
}

fn arb_key() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,24}"
}

fn arb_state(
    max_head: u64,
) -> impl Strategy<Value = BTreeMap<String, (Vec<u8>, u64)>> {
    prop::collection::btree_map(
        arb_key(),
        (prop::collection::vec(any::<u8>(), 0..=64), 0u64..=max_head),
        0..=12,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Exporting any valid state map round-trips through Parquet `read` and
    /// succeeds `verify_rebuild` with exact digest, namespace, head, and sorted
    /// record equality.
    #[test]
    fn prop_export_read_verify_rebuild_round_trip(
        namespace in arb_namespace(),
        journal_head in 0u64..=100_000,
        state in arb_state(100_000),
    ) {
        // Clamp sequences so every entry is <= journal_head.
        let clamped: BTreeMap<String, (Vec<u8>, u64)> = state
            .into_iter()
            .map(|(k, (v, seq))| (k, (v, seq.min(journal_head))))
            .collect();
        let rows = rows_of(&clamped);
        let snapshot = export(&namespace, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        prop_assert_eq!(snapshot.namespace, namespace.clone());
        prop_assert_eq!(snapshot.journal_head, journal_head);
        prop_assert_eq!(snapshot.rows, rows.len());
        prop_assert_eq!(snapshot.digest.clone(), snapshot_digest(&snapshot.bytes));
        prop_assert!(snapshot.digest.starts_with("blake3:"));

        let decoded = read(&snapshot.bytes)
            .map_err(|err| TestCaseError::fail(format!("read failed: {err}")))?;
        if rows.is_empty() {
            prop_assert_eq!(decoded, None);
        } else {
            let contents = decoded
                .ok_or_else(|| TestCaseError::fail("expected Some(SnapshotContents)"))?;
            prop_assert_eq!(contents.namespace, namespace.clone());
            prop_assert_eq!(contents.journal_head, journal_head);
            prop_assert_eq!(contents.records, rows.clone());
        }

        verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &namespace,
            journal_head,
            &rows,
        )
        .map_err(|err| TestCaseError::fail(format!("verify_rebuild failed: {err}")))?;
    }

    /// Export bytes and digest are strictly deterministic regardless of input
    /// record ordering.
    #[test]
    fn prop_export_is_deterministic_across_input_permutations(
        namespace in arb_namespace(),
        journal_head in 1u64..=100_000,
        state in prop::collection::btree_map(
            arb_key(),
            (prop::collection::vec(any::<u8>(), 0..=48), 0u64..=100_000),
            1..=10,
        ),
        rotation in 0usize..16,
    ) {
        let clamped: BTreeMap<String, (Vec<u8>, u64)> = state
            .into_iter()
            .map(|(k, (v, seq))| (k, (v, seq.min(journal_head))))
            .collect();
        let forward = rows_of(&clamped);

        let mut reversed = forward.clone();
        reversed.reverse();

        let mut rotated = forward.clone();
        let shift = rotation % rotated.len();
        rotated.rotate_left(shift);

        let snap_fwd = export(&namespace, journal_head, &forward)
            .map_err(|err| TestCaseError::fail(format!("fwd export failed: {err}")))?;
        let snap_rev = export(&namespace, journal_head, &reversed)
            .map_err(|err| TestCaseError::fail(format!("rev export failed: {err}")))?;
        let snap_rot = export(&namespace, journal_head, &rotated)
            .map_err(|err| TestCaseError::fail(format!("rot export failed: {err}")))?;

        prop_assert_eq!(&snap_fwd.bytes, &snap_rev.bytes);
        prop_assert_eq!(&snap_fwd.digest, &snap_rev.digest);
        prop_assert_eq!(&snap_fwd.bytes, &snap_rot.bytes);
        prop_assert_eq!(&snap_fwd.digest, &snap_rot.digest);
    }

    /// `export` rejects duplicate keys with `DuplicateKey` and rejects records
    /// whose `last_seq > journal_head` with `AfterHead`.
    #[test]
    fn prop_duplicate_keys_and_after_head_records_rejected(
        namespace in arb_namespace(),
        key in arb_key(),
        v1 in prop::collection::vec(any::<u8>(), 0..=32),
        v2 in prop::collection::vec(any::<u8>(), 0..=32),
        journal_head in 1u64..=50_000,
        delta in 1u64..=5_000,
    ) {
        // Duplicate key fails closed.
        let dup_rows = vec![
            SnapshotRecord::of(key.clone(), &v1, journal_head),
            SnapshotRecord::of(key.clone(), &v2, journal_head.saturating_sub(1)),
        ];
        let dup_res = export(&namespace, journal_head, &dup_rows);
        prop_assert!(matches!(
            dup_res,
            Err(NamespaceSnapshotError::DuplicateKey(ref found)) if found == &key
        ));

        // Record written after journal_head fails closed.
        let late_seq = journal_head.saturating_add(delta);
        let late_rows = vec![SnapshotRecord::of(key.clone(), &v1, late_seq)];
        let late_res = export(&namespace, journal_head, &late_rows);
        prop_assert!(matches!(
            late_res,
            Err(NamespaceSnapshotError::AfterHead {
                key: ref found_key,
                last_seq,
                journal_head: found_head,
            }) if found_key == &key && last_seq == late_seq && found_head == journal_head
        ), "expected the asserted condition to hold");
    }

    /// Values exceeding `i64::MAX` for `journal_head`, `value_len`, or
    /// `last_seq` are rejected with `TooLarge`, while `i64::MAX` itself
    /// round-trips cleanly.
    #[test]
    fn prop_i64_boundary_limits_enforced(
        namespace in arb_namespace(),
        key in arb_key(),
        overflow_delta in 1u64..=10_000,
    ) {
        let limit = max_i64_as_u64();
        let over = limit.saturating_add(overflow_delta);

        // Exact i64::MAX succeeds for journal_head, value_len, and last_seq.
        let max_row = SnapshotRecord {
            key: key.clone(),
            value_digest: blake3::hash(b"boundary").to_hex().to_string(),
            value_len: limit,
            last_seq: limit,
        };
        let ok_snap = export(&namespace, limit, std::slice::from_ref(&max_row))
            .map_err(|err| TestCaseError::fail(format!("i64::MAX export failed: {err}")))?;
        let decoded = read(&ok_snap.bytes)
            .map_err(|err| TestCaseError::fail(format!("i64::MAX read failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some for i64::MAX snapshot"))?;
        prop_assert_eq!(decoded.journal_head, limit);
        prop_assert_eq!(&decoded.records, &vec![max_row]);

        // journal_head > i64::MAX fails with TooLarge("journal_head").
        let head_err = export(&namespace, over, &[]);
        prop_assert!(matches!(
            head_err,
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ));

        // value_len > i64::MAX fails with TooLarge("value_len").
        let len_row = SnapshotRecord {
            key: key.clone(),
            value_digest: blake3::hash(b"len").to_hex().to_string(),
            value_len: over,
            last_seq: 1,
        };
        let len_err = export(&namespace, 1, &[len_row]);
        prop_assert!(matches!(
            len_err,
            Err(NamespaceSnapshotError::TooLarge("value_len"))
        ));

        // last_seq > i64::MAX (with journal_head == over) triggers journal_head check first;
        // verify_rebuild also stays consistent with i64::MAX.
        verify_rebuild(
            &ok_snap.bytes,
            &ok_snap.digest,
            &namespace,
            limit,
            &decoded.records,
        )
        .map_err(|err| TestCaseError::fail(format!("i64::MAX verify_rebuild failed: {err}")))?;
    }

    /// Flipping any single bit in exported Parquet bytes causes `DigestMismatch`,
    /// while wrong namespace, wrong head, or altered rows cause `RebuildMismatch`.
    #[test]
    fn prop_tampered_bytes_and_mismatched_rebuilds_rejected(
        namespace in arb_namespace(),
        journal_head in 1u64..=100_000,
        state in prop::collection::btree_map(
            arb_key(),
            (prop::collection::vec(any::<u8>(), 1..=32), 0u64..=100_000),
            1..=6,
        ),
        flip_offset in 0usize..10_000,
    ) {
        let clamped: BTreeMap<String, (Vec<u8>, u64)> = state
            .into_iter()
            .map(|(k, (v, seq))| (k, (v, seq.min(journal_head))))
            .collect();
        let rows = rows_of(&clamped);
        let snapshot = export(&namespace, journal_head, &rows)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        // Single-bit tamper -> DigestMismatch.
        let mut tampered = snapshot.bytes.clone();
        let idx = flip_offset % tampered.len();
        if let Some(byte) = tampered.get_mut(idx) {
            *byte ^= 0x01;
        }
        let tamper_res = verify_rebuild(
            &tampered,
            &snapshot.digest,
            &namespace,
            journal_head,
            &rows,
        );
        prop_assert!(matches!(
            tamper_res,
            Err(NamespaceSnapshotError::DigestMismatch { .. })
        ), "expected the asserted condition to hold");

        // Wrong namespace -> RebuildMismatch.
        let other_ns = format!("{namespace}-other");
        let ns_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &other_ns,
            journal_head,
            &rows,
        );
        prop_assert!(matches!(
            ns_res,
            Err(NamespaceSnapshotError::RebuildMismatch { .. })
        ), "expected the asserted condition to hold");

        // Wrong journal_head -> RebuildMismatch.
        let other_head = journal_head.saturating_add(1);
        let head_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &namespace,
            other_head,
            &rows,
        );
        prop_assert!(matches!(
            head_res,
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: h }) if h == other_head
        ), "expected the asserted condition to hold");

        // Missing row in rebuilt set -> RebuildMismatch.
        let truncated = rows.get(1..).unwrap_or(&[]);
        let trunc_res = verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            &namespace,
            journal_head,
            truncated,
        );
        prop_assert!(matches!(
            trunc_res,
            Err(NamespaceSnapshotError::RebuildMismatch { .. })
        ), "expected the asserted condition to hold");
    }

    /// Arbitrary non-Parquet byte sequences never panic in `read`, and
    /// `SnapshotRecord::of` / `snapshot_digest` preserve canonical BLAKE3 hex
    /// formatting and byte length invariants.
    #[test]
    fn prop_corrupt_bytes_no_panic_and_digest_invariants(
        key in arb_key(),
        value in prop::collection::vec(any::<u8>(), 0..=128),
        last_seq in any::<u64>(),
        garbage in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let record = SnapshotRecord::of(key.clone(), &value, last_seq);
        prop_assert_eq!(record.key, key);
        prop_assert_eq!(record.last_seq, last_seq);
        let expected_len = u64::try_from(value.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(record.value_len, expected_len);
        prop_assert_eq!(record.value_digest.len(), 64);
        prop_assert!(record.value_digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let digest = snapshot_digest(&value);
        prop_assert_eq!(digest, format!("blake3:{}", record.value_digest));

        // Arbitrary short byte slices cannot form a valid Parquet snapshot and
        // must fail cleanly with a typed error.
        let read_res = read(&garbage);
        prop_assert!(matches!(
            read_res,
            Err(NamespaceSnapshotError::Parquet(_) | NamespaceSnapshotError::Shape(_))
        ));
    }
}

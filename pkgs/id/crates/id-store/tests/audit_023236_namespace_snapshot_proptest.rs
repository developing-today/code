//! Property-based audit tests for `id_store::namespace_snapshot`.
//!
//! Run tag: `023236` (model: `Gemini`, generic runtime name).
//! Validates Parquet snapshot export/read/verify_rebuild round-trips, input-order
//! byte determinism, duplicate-key / after-head / INT64-overflow rejection, and
//! single-byte tamper & rebuild-mismatch detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

const MAX_I64_AS_U64: u64 = i64::MAX.cast_unsigned();

fn arb_ns() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,23}"
}

fn arb_key() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9/_.-]{1,24}"
}

fn arb_state_and_head() -> impl Strategy<Value = (u64, BTreeMap<String, (Vec<u8>, u64)>)> {
    (
        0u64..=10_000u64,
        prop::collection::btree_map(
            arb_key(),
            (prop::collection::vec(any::<u8>(), 0..48), 0u64..=10_000u64),
            1..16,
        ),
    )
        .prop_map(|(extra, mut map)| {
            let max_seq = map.values().map(|(_, s)| *s).max().unwrap_or(0);
            let head = max_seq.saturating_add(extra).min(MAX_I64_AS_U64);
            // Guarantee every record's seq <= head.
            for (_, seq) in map.values_mut() {
                if *seq > head {
                    *seq = head;
                }
            }
            (head, map)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_export_read_verify_roundtrip(
        ns in arb_ns(),
        (head, state) in arb_state_and_head(),
    ) {
        let records = rows_of(&state);
        let snap = export(&ns, head, &records).unwrap();
        prop_assert_eq!(snap.namespace.as_str(), ns.as_str());
        prop_assert_eq!(snap.journal_head, head);
        prop_assert_eq!(snap.rows, records.len());
        prop_assert!(snap.digest.starts_with("blake3:"));
        prop_assert_eq!(snap.digest.len(), 7 + 64);
        let recomputed = snapshot_digest(&snap.bytes);
        prop_assert_eq!(snap.digest.as_str(), recomputed.as_str());

        let contents = read(&snap.bytes).unwrap().expect("non-empty snapshot");
        prop_assert_eq!(contents.namespace.as_str(), ns.as_str());
        prop_assert_eq!(contents.journal_head, head);
        prop_assert_eq!(contents.records, records.clone());

        prop_assert!(verify_rebuild(&snap.bytes, &snap.digest, &ns, head, &records).is_ok());
    }

    #[test]
    fn prop_export_is_deterministic_under_reverse_order(
        ns in arb_ns(),
        (head, state) in arb_state_and_head(),
    ) {
        let forward = rows_of(&state);
        let mut reversed = forward.clone();
        reversed.reverse();

        let snap_a = export(&ns, head, &forward).unwrap();
        let snap_b = export(&ns, head, &reversed).unwrap();
        prop_assert_eq!(snap_a.bytes, snap_b.bytes);
        prop_assert_eq!(snap_a.digest, snap_b.digest);
    }

    #[test]
    fn prop_empty_snapshot_roundtrips_as_none(
        ns in arb_ns(),
        head in 0u64..=MAX_I64_AS_U64,
    ) {
        let snap = export(&ns, head, &[]).unwrap();
        prop_assert_eq!(snap.rows, 0);
        prop_assert_eq!(read(&snap.bytes).unwrap(), None);
        prop_assert!(verify_rebuild(&snap.bytes, &snap.digest, &ns, head, &[]).is_ok());
    }

    #[test]
    fn prop_rejects_duplicate_keys_after_head_and_int64_overflow(
        ns in arb_ns(),
        key in arb_key(),
        v1 in prop::collection::vec(any::<u8>(), 0..16),
        v2 in prop::collection::vec(any::<u8>(), 0..16),
        head in 0u64..1000u64,
        delta in 1u64..100u64,
    ) {
        // Duplicate key
        let r1 = SnapshotRecord::of(key.clone(), &v1, head);
        let r2 = SnapshotRecord::of(key.clone(), &v2, head);
        let dup_err = export(&ns, head, &[r1, r2]);
        prop_assert!(matches!(dup_err, Err(NamespaceSnapshotError::DuplicateKey(k)) if k == key));

        // AfterHead
        let late_seq = head + delta;
        let late = SnapshotRecord::of(key.clone(), &v1, late_seq);
        let after_err = export(&ns, head, &[late]);
        let matched = matches!(
            after_err,
            Err(NamespaceSnapshotError::AfterHead { last_seq, journal_head, .. })
                if last_seq == late_seq && journal_head == head
        );
        prop_assert!(matched);

        // TooLarge (> i64::MAX)
        let too_big_head = MAX_I64_AS_U64 + 1;
        prop_assert!(matches!(
            export(&ns, too_big_head, &[]),
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ));

        let mut big_len = SnapshotRecord::of(key, &v1, 0);
        big_len.value_len = MAX_I64_AS_U64 + 1;
        prop_assert!(matches!(
            export(&ns, 0, &[big_len]),
            Err(NamespaceSnapshotError::TooLarge("value_len"))
        ));
    }

    #[test]
    fn prop_tamper_and_rebuild_mismatch_are_detected(
        ns in arb_ns(),
        (head, state) in arb_state_and_head(),
        flip_idx in any::<usize>(),
    ) {
        let records = rows_of(&state);
        let snap = export(&ns, head, &records).unwrap();

        // Single-byte tamper triggers DigestMismatch
        let mut tampered = snap.bytes.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        let matched = matches!(
            verify_rebuild(&tampered, &snap.digest, &ns, head, &records),
            Err(NamespaceSnapshotError::DigestMismatch { .. })
        );
        prop_assert!(matched);

        // Wrong namespace triggers RebuildMismatch
        let other_ns = format!("{ns}-other");
        let matched = matches!(
            verify_rebuild(&snap.bytes, &snap.digest, &other_ns, head, &records),
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head }) if journal_head == head
        );
        prop_assert!(matched);

        // Empty rebuilt slice for non-empty snapshot triggers RebuildMismatch
        let matched = matches!(
            verify_rebuild(&snap.bytes, &snap.digest, &ns, head, &[]),
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head }) if journal_head == head
        );
        prop_assert!(matched);
    }
}

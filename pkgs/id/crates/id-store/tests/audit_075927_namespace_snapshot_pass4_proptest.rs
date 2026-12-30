//! Pass-4 property-based audit tests for `id_store::namespace_snapshot` (IDEA-0495).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_store::namespace_snapshot::{
    NamespaceSnapshotError, SnapshotRecord, export, read, rows_of, snapshot_digest, verify_rebuild,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Deterministic Parquet export: permuting input rows produces byte-for-byte identical
    /// Parquet bytes and BLAKE3 digest, roundtrips via `read`, and passes `verify_rebuild`.
    #[test]
    fn export_is_order_independent_and_roundtrips(
        namespace in "[a-z][a-z0-9_-]{0,15}",
        entries in prop::collection::btree_map("[a-z0-9._-]{1,12}", (prop::collection::vec(any::<u8>(), 0..64), 0u64..1000u64), 1..12),
        head_extra in 0u64..100u64,
        flip_pos in 0usize..2048usize,
    ) {
        let max_seq = entries.values().map(|(_, seq)| *seq).max().unwrap_or(0);
        let head = max_seq.saturating_add(head_extra);
        let rows = rows_of(&entries);

        let snap1 = export(&namespace, head, &rows).unwrap();
        let mut reversed = rows.clone();
        reversed.reverse();
        let snap2 = export(&namespace, head, &reversed).unwrap();

        prop_assert_eq!(&snap1.bytes, &snap2.bytes);
        prop_assert_eq!(&snap1.digest, &snap2.digest);
        prop_assert_eq!(&snap1.digest, &snapshot_digest(&snap1.bytes));
        prop_assert_eq!(snap1.rows, entries.len());

        let contents = read(&snap1.bytes).unwrap().unwrap();
        prop_assert_eq!(&contents.namespace, &namespace);
        prop_assert_eq!(contents.journal_head, head);
        prop_assert_eq!(&contents.records, &rows);

        verify_rebuild(&snap1.bytes, &snap1.digest, &namespace, head, &reversed).unwrap();

        // Flipping any byte in the Parquet payload must trigger DigestMismatch.
        let mut tampered = snap1.bytes.clone();
        let idx = flip_pos % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(matches!(
            verify_rebuild(&tampered, &snap1.digest, &namespace, head, &rows),
            Err(NamespaceSnapshotError::DigestMismatch { .. })
        ), "expected the asserted variant");

        // Mismatched namespace triggers RebuildMismatch.
        let other_ns = format!("{namespace}-other");
        prop_assert!(matches!(
            verify_rebuild(&snap1.bytes, &snap1.digest, &other_ns, head, &rows),
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head }) if journal_head == head
        ), "expected the asserted variant");
    }

    /// `export` rejects duplicate keys (`DuplicateKey`), rows with `last_seq > journal_head`
    /// (`AfterHead`), and `u64` values exceeding `i64::MAX` (`TooLarge`).
    #[test]
    fn export_rejects_duplicate_late_and_overflow_inputs(
        key in "[a-z]{1,8}",
        head in 0u64..100u64,
        late_delta in 1u64..50u64,
    ) {
        // Duplicate key rejected.
        let r1 = SnapshotRecord::of(key.clone(), b"v1", head);
        let r2 = SnapshotRecord::of(key.clone(), b"v2", head);
        prop_assert!(matches!(
            export("ns", head, &[r1, r2]),
            Err(NamespaceSnapshotError::DuplicateKey(k)) if k == key
        ), "expected the asserted variant");

        // Row written after journal_head rejected.
        let late_seq = head + late_delta;
        let late = SnapshotRecord::of(key.clone(), b"late", late_seq);
        prop_assert!(matches!(
            export("ns", head, &[late]),
            Err(NamespaceSnapshotError::AfterHead { last_seq, journal_head, .. })
                if last_seq == late_seq && journal_head == head
        ), "expected the asserted variant");

        // journal_head > i64::MAX rejected with TooLarge.
        let too_big = (i64::MAX as u64) + 1;
        prop_assert!(matches!(
            export("ns", too_big, &[]),
            Err(NamespaceSnapshotError::TooLarge("journal_head"))
        ), "expected the asserted variant");

        // Empty snapshot reads back as None and verifies against empty rebuild.
        let empty = export("ns", head, &[]).unwrap();
        prop_assert_eq!(empty.rows, 0);
        prop_assert_eq!(read(&empty.bytes).unwrap(), None);
        verify_rebuild(&empty.bytes, &empty.digest, "ns", head, &[]).unwrap();

        let empty_map: BTreeMap<String, (Vec<u8>, u64)> = BTreeMap::new();
        prop_assert!(rows_of(&empty_map).is_empty());
    }
}

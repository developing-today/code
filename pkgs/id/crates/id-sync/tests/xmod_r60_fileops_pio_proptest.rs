//! Property-based tests for `id_sync::fileops` and `id_sync::pio`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/fileops.rs`
//! - `pkgs/id/crates/id-sync/src/pio.rs`
//!
//! Refs #4406.

use std::collections::BTreeSet;

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

proptest! {
    #[test]
    fn archive_tag_timestamp_round_trips_both_canonical_forms(
        stem in "[a-zA-Z0-9_-]{1,24}",
        tail in "[a-zA-Z0-9_-]{1,24}",
        ts in any::<u64>(),
    ) {
        let dotted = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&dotted), Some(ts));

        let dir_form = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));

        // Both archive shapes are reserved against direct user writes.
        prop_assert!(matches!(
            FileOps::validate_name(&dotted),
            Err(FileOpError::ReservedArchiveName(_))
        ), "expected Err(FileOpError::ReservedArchiveName)");
        prop_assert!(matches!(
            FileOps::validate_name(&dir_form),
            Err(FileOpError::ReservedArchiveName(_))
        ), "expected Err(FileOpError::ReservedArchiveName)");
    }

    #[test]
    fn validate_name_accepts_safe_relative_names_and_rejects_unsafe_ones(
        seg_a in "[a-zA-Z0-9_-]{1,16}",
        seg_b in "[a-zA-Z0-9_-]{1,16}",
        spaces in "[ \t\n]{0,8}",
    ) {
        let clean = format!("{seg_a}/{seg_b}.txt");
        prop_assert!(FileOps::validate_name(&clean).is_ok());

        prop_assert!(matches!(
            FileOps::validate_name(&spaces),
            Err(FileOpError::EmptyName)
        ), "expected Err(FileOpError::EmptyName)");

        let rooted = format!("/{clean}");
        prop_assert!(matches!(
            FileOps::validate_name(&rooted),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(FileOpError::InvalidName)");

        let traversal = format!("{seg_a}/../{seg_b}");
        prop_assert!(matches!(
            FileOps::validate_name(&traversal),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(FileOpError::InvalidName)");

        let padded = format!(" {clean}");
        prop_assert!(matches!(
            FileOps::validate_name(&padded),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(FileOpError::InvalidName)");
    }

    #[test]
    fn pio_bind_hash_prevents_concatenation_collisions(
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        cap in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let cap_h = read_cap_hash(&cap);
        prop_assert_eq!(cap_h, read_cap_hash(&cap));

        let i1 = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        prop_assert_ne!(&i1, &i2);
        prop_assert_ne!(bind_hash(&i1, &cap_h), bind_hash(&i2, &cap_h));
    }

    #[test]
    fn pio_overlap_is_epoch_scoped_sorted_and_symmetric(
        ns_topics in prop::collection::vec(("[a-z]{1,6}", "[a-z]{1,6}", any::<u8>()), 0..16),
        epoch in 0_u64..10_000_u64,
        other_epoch_delta in 1_u64..100_u64,
    ) {
        let other_epoch = epoch.saturating_add(other_epoch_delta);
        let pairs: Vec<(Interest, [u8; 32])> = ns_topics
            .into_iter()
            .map(|(ns, topic, cap_byte)| {
                (
                    Interest {
                        namespace: ns,
                        topic,
                    },
                    read_cap_hash(&[cap_byte]),
                )
            })
            .collect();

        let same_epoch_anns: Vec<PioAnnouncement> = pairs
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let other_epoch_anns: Vec<PioAnnouncement> = pairs
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, other_epoch))
            .collect();

        let shared = overlap(&pairs, &same_epoch_anns, epoch);
        // Sorted and deduplicated.
        for win in shared.windows(2) {
            prop_assert!(win[0] < win[1]);
        }
        let expected: BTreeSet<_> = pairs.iter().map(|(i, c)| bind_hash(i, c)).collect();
        prop_assert_eq!(shared.len(), expected.len());

        // Announcements from a different epoch never match.
        prop_assert!(overlap(&pairs, &other_epoch_anns, epoch).is_empty());
    }

    #[test]
    fn pio_reconcile_matches_exact_symmetric_difference(
        local_seeds in prop::collection::vec(any::<u8>(), 0..24),
        remote_seeds in prop::collection::vec(any::<u8>(), 0..24),
        leaf_size in 0_u64..=8_u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_seeds
            .into_iter()
            .map(|b| *blake3::hash(&[b]).as_bytes())
            .collect();
        let remote: BTreeSet<[u8; 32]> = remote_seeds
            .into_iter()
            .map(|b| *blake3::hash(&[b]).as_bytes())
            .collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);
        if local == remote {
            prop_assert_eq!(rec.rounds, 1);
        }
    }
}

#[test]
fn blob_missing_message_classifier_matches_canonical_substrings() {
    assert!(is_blob_missing_message(
        "blob abc is not present in the store"
    ));
    assert!(is_blob_missing_message("rpc error: blob not found"));
    assert!(!is_blob_missing_message("permission denied"));
}

// ---- fix-forward r11 content-compare union (published/id-sync-r60-fileops-pio-proptest-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn blob_missing_message_classifier_matches_canonical_substrings_cc11() {
    assert!(is_blob_missing_message(
        "blob abc is not present in the store"
    ));
    assert!(is_blob_missing_message("rpc error: blob not found"));
    assert!(!is_blob_missing_message("permission denied"));
}

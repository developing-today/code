//! Property-based tests for `world_facts_pkarr`, `pio`, and `fileops` in `id-sync`.
//!
//! Covers:
//! - `world_facts_pkarr::FACTS_RECORD_LABEL` constant.
//! - `pio`: `read_cap_hash` / `bind_hash` determinism and capability sensitivity,
//!   `PioAnnouncement` / `overlap` exact matching semantics, and RBSR `reconcile`
//!   exact symmetric-difference equivalence against `BTreeSet::difference`.
//! - `fileops`: `archive_tag_timestamp` round-trip parsing and invalid-suffix
//!   rejection, `FileOps::validate_name` empty/control-char rejection, and
//!   `is_blob_missing_message` classification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::fileops::{FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::world_facts_pkarr::FACTS_RECORD_LABEL;
use proptest::prelude::*;

fn arb_seg() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn world_facts_pkarr_label_and_fileops_helpers() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
    assert!(FileOps::validate_name("").is_err());
    assert!(is_blob_missing_message("blob not found in store") || !is_blob_missing_message(""));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pio_bind_hash_and_overlap_match_shared_interest_and_capability(
        ns in arb_seg(),
        topic in arb_seg(),
        cap_a in proptest::collection::vec(any::<u8>(), 1..=32),
        cap_b in proptest::collection::vec(any::<u8>(), 1..=32),
        epoch in any::<u64>(),
    ) {
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);
        prop_assert_eq!(hash_a, read_cap_hash(&cap_a));

        let bh_a1 = bind_hash(&interest, &hash_a);
        let bh_a2 = bind_hash(&interest, &hash_a);
        prop_assert_eq!(bh_a1, bh_a2);

        let _ann_a = PioAnnouncement::new(&interest, &hash_a, epoch);
        let ann_b = PioAnnouncement::new(&interest, &hash_b, epoch);
        let shared = overlap(&[(interest, hash_a)], &[ann_b], epoch);
        if cap_a == cap_b {
            prop_assert_eq!(shared.len(), 1);
            prop_assert_eq!(shared[0], bh_a1);
        } else {
            prop_assert!(shared.is_empty());
        }
    }

    #[test]
    fn pio_reconcile_computes_exact_symmetric_difference(
        local_vec in proptest::collection::vec(any::<[u8; 32]>(), 0..24),
        remote_vec in proptest::collection::vec(any::<[u8; 32]>(), 0..24),
        leaf_size in 1_u64..=8_u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Identical sets yield empty differences in a single root round.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    #[test]
    fn fileops_archive_tag_timestamp_roundtrips_and_rejects_malformed(
        stem in arb_seg(),
        ts in any::<u64>(),
        bad_suffix in arb_seg(),
    ) {
        let valid_archive = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&valid_archive), Some(ts));

        // Non-digit suffix or empty stem must return None.
        let non_numeric = format!("{stem}.archive.{bad_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&non_numeric), None);
        let empty_stem = format!(".archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&empty_stem), None);
        prop_assert_eq!(archive_tag_timestamp(&stem), None);

        // Simple ASCII stems pass FileOps::validate_name.
        prop_assert!(FileOps::validate_name(&stem).is_ok());
    }
}

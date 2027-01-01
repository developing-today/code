//! Property-based audit suite for `id_sync::transfer`.
//!
//! Run: `220538` (`2027-01-01T22:05:38Z` / `2027-01-01T16:05:38-06:00`, Refs #5345, #4975).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn build_receipt(
    hash_bytes: [u8; 32],
    dest_bytes: [u8; 32],
    source_name: String,
    dest_name: String,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash: Hash::from_bytes(hash_bytes),
        source_name,
        dest_name,
        dest: SecretKey::from_bytes(&dest_bytes).public(),
        already_present,
        replaced,
    }
}

proptest! {
    /// `TransferReceipt::outcome` and `pushed_bytes` obey exact precedence:
    /// `already_present` always yields `AlreadyPresent` with `pushed_bytes() == false`;
    /// otherwise `replaced` yields `Replaced` and `!replaced` yields `Copied`,
    /// both with `pushed_bytes() == true`.
    #[test]
    fn receipt_outcome_and_pushed_bytes_match_flag_precedence(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        if already_present {
            prop_assert_eq!(receipt.outcome(), TransferOutcome::AlreadyPresent);
            prop_assert_eq!(receipt.outcome().as_str(), "already_present");
            prop_assert!(!receipt.pushed_bytes());
        } else if replaced {
            prop_assert_eq!(receipt.outcome(), TransferOutcome::Replaced);
            prop_assert_eq!(receipt.outcome().as_str(), "replaced");
            prop_assert!(receipt.pushed_bytes());
        } else {
            prop_assert_eq!(receipt.outcome(), TransferOutcome::Copied);
            prop_assert_eq!(receipt.outcome().as_str(), "copied");
            prop_assert!(receipt.pushed_bytes());
        }
    }

    /// `TransferReceipt::is_renamed` is strictly equivalent to `source_name != dest_name`
    /// across arbitrary UTF-8 strings, and independent of transfer flags or hashes.
    #[test]
    fn receipt_is_renamed_iff_names_differ(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let expected_renamed = source_name != dest_name;
        let receipt = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            dest_name.clone(),
            already_present,
            replaced,
        );
        prop_assert_eq!(receipt.is_renamed(), expected_renamed);
        prop_assert_eq!(receipt.source_name, source_name);
        prop_assert_eq!(receipt.dest_name, dest_name);
    }

    /// `TransferReceipt` cloning and equality are reflexive and preserve all
    /// observable fields and `Debug` output identically.
    #[test]
    fn receipt_clone_and_debug_preserve_all_fields(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._-]{0,32}",
        dest_name in "[a-zA-Z0-9._-]{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let original = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let cloned = original.clone();
        prop_assert_eq!(&original, &cloned);
        prop_assert_eq!(original.outcome(), cloned.outcome());
        prop_assert_eq!(original.pushed_bytes(), cloned.pushed_bytes());
        prop_assert_eq!(original.is_renamed(), cloned.is_renamed());
        prop_assert_eq!(format!("{original:?}"), format!("{cloned:?}"));
    }
}

#[test]
fn transfer_outcome_labels_are_unique_snake_case_ascii() {
    let variants = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut seen = BTreeSet::new();
    for v in variants {
        let label = v.as_str();
        assert!(!label.is_empty());
        assert!(label.is_ascii());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        assert!(seen.insert(label));
    }
    assert_eq!(seen.len(), 3);
}

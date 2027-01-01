//! Integration property-based tests for [`id_sync::transfer`].
//!
//! Covers public `TransferOutcome` and `TransferReceipt` classification,
//! idempotency flag precedence, label stability, and rename detection
//! without modifying production code (`#5345` / `#4975`).

#![forbid(unsafe_code)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn make_receipt(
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

#[test]
fn transfer_outcome_labels_are_distinct_and_non_empty() {
    let outcomes = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut labels = HashSet::new();
    for outcome in outcomes {
        let label = outcome.as_str();
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(labels.insert(label));
    }
    assert_eq!(labels.len(), 3);
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

proptest! {
    #[test]
    fn outcome_and_pushed_bytes_follow_flag_precedence(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );

        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            !matches!(receipt.outcome(), TransferOutcome::AlreadyPresent)
        );
    }

    #[test]
    fn is_renamed_matches_source_and_dest_inequality(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let expected_renamed = source_name != dest_name;
        let receipt = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            dest_name.clone(),
            already_present,
            replaced,
        );

        prop_assert_eq!(receipt.is_renamed(), expected_renamed);

        let same_name = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            source_name,
            already_present,
            replaced,
        );
        prop_assert!(!same_name.is_renamed());
    }

    #[test]
    fn receipt_clone_and_equality_preserve_all_fields(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let cloned = receipt.clone();

        prop_assert_eq!(&cloned, &receipt);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.outcome().as_str(), receipt.outcome().as_str());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
    }
}

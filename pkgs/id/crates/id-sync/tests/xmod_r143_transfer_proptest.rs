//! Property-based tests for `transfer` (`TransferReceipt` and `TransferOutcome`).

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn transfer_receipt_outcome_precedence_and_pushed_bytes(
        dest_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::new(&payload),
            source_name: String::from("source.bin"),
            dest_name: String::from("dest.bin"),
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };

        let (expected_outcome, expected_label, expected_pushed) = if already_present {
            (TransferOutcome::AlreadyPresent, "already_present", false)
        } else if replaced {
            (TransferOutcome::Replaced, "replaced", true)
        } else {
            (TransferOutcome::Copied, "copied", true)
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);
        prop_assert_eq!(receipt.pushed_bytes(), expected_pushed);
    }

    #[test]
    fn transfer_receipt_is_renamed_iff_names_differ(
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._-]{1,24}",
        dest_name in "[a-zA-Z0-9._-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::new(source_name.as_bytes()),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };

        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let same_name = TransferReceipt {
            dest_name: source_name,
            ..receipt
        };
        prop_assert!(!same_name.is_renamed());
    }

    #[test]
    fn transfer_outcome_labels_are_distinct_and_snake_case(
        idx_a in 0usize..3usize,
        idx_b in 0usize..3usize,
    ) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let labels: BTreeSet<&str> = all.iter().map(|o| o.as_str()).collect();
        prop_assert_eq!(labels.len(), all.len());

        let a = all[idx_a];
        let b = all[idx_b];
        prop_assert_eq!(a == b, a.as_str() == b.as_str());
        prop_assert!(
            a.as_str()
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        );
    }
}

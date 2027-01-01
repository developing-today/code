//! Property-based tests for `id_sync::transfer` public types and invariants.

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

proptest! {
    #[test]
    fn transfer_outcome_as_str_is_bijective_and_non_empty(outcome in outcome_strategy()) {
        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        let expected = match outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(label, expected);

        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let mut labels = HashSet::new();
        for item in all {
            prop_assert!(labels.insert(item.as_str()));
        }
        prop_assert_eq!(labels.len(), 3);
    }

    #[test]
    fn transfer_receipt_outcome_precedence_and_push_flag(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in prop::bool::ANY,
        replaced in prop::bool::ANY,
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        let expected_outcome = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
        prop_assert_eq!(receipt.outcome().as_str(), expected_outcome.as_str());
    }

    #[test]
    fn transfer_receipt_identical_names_are_never_renamed(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9._/-]{0,64}",
        already_present in prop::bool::ANY,
        replaced in prop::bool::ANY,
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: name.clone(),
            dest_name: name,
            dest,
            already_present,
            replaced,
        };
        prop_assert!(!receipt.is_renamed());
        prop_assert_eq!(receipt.clone(), receipt);
    }
}

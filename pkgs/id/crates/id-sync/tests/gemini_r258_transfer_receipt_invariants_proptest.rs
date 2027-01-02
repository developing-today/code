//! Property-based tests for `id_sync::transfer` `TransferReceipt` outcome
//! precedence, `pushed_bytes`, `is_renamed` symmetry, and `TransferOutcome`
//! label/set invariants (Refs #5345).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_consistency(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,48}",
        dest_name in "[a-zA-Z0-9._/-]{1,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&key_bytes).public(),
            already_present,
            replaced,
        };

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
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
        prop_assert_eq!(receipt.clone(), receipt);
    }

    #[test]
    fn is_renamed_is_symmetric_and_reflexive_false(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        name_a in "[a-zA-Z0-9._/-]{0,48}",
        name_b in "[a-zA-Z0-9._/-]{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::from_bytes(hash_bytes);

        let forward = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present,
            replaced,
        };
        let swapped = TransferReceipt {
            hash,
            source_name: name_b,
            dest_name: name_a.clone(),
            dest,
            already_present,
            replaced,
        };
        let same = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_a,
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!same.is_renamed());
    }

    #[test]
    fn transfer_outcome_labels_are_distinct_lowercase_ascii(_unit in Just(())) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let mut labels = HashSet::new();
        let mut outcomes = HashSet::new();
        for outcome in all {
            let label = outcome.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(labels.insert(label));
            prop_assert!(outcomes.insert(outcome));
        }
        prop_assert_eq!(labels.len(), 3);
        prop_assert_eq!(outcomes.len(), 3);
    }
}

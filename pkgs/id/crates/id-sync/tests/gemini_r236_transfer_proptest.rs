//! Property-based tests for `id_sync::transfer` public outcome and receipt
//! invariants (Run 236, Refs #5345).

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn transfer_outcome_labels_are_unique_and_stable() {
    let labels: BTreeSet<&str> = [
        TransferOutcome::Copied.as_str(),
        TransferOutcome::AlreadyPresent.as_str(),
        TransferOutcome::Replaced.as_str(),
    ]
    .into_iter()
    .collect();

    assert_eq!(labels.len(), 3);
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

proptest! {
    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_invariant(
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        source_name in any::<String>(),
        dest_name in any::<String>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);
        let receipt = TransferReceipt {
            hash,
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

        // Symmetry check: same names never report renamed.
        let same_name = TransferReceipt {
            dest_name: source_name,
            ..receipt.clone()
        };
        prop_assert!(!same_name.is_renamed());
        prop_assert_eq!(same_name.outcome(), expected_outcome);
        prop_assert_eq!(same_name.pushed_bytes(), !already_present);
    }

    #[test]
    fn receipt_clone_and_debug_preserve_fields(
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        source_name in any::<String>(),
        dest_name in any::<String>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);
        let receipt = TransferReceipt {
            hash,
            source_name,
            dest_name,
            dest,
            already_present,
            replaced,
        };

        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        let dbg_text = format!("{receipt:?}");
        prop_assert!(dbg_text.contains("TransferReceipt"));
    }
}

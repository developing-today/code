//! Property-based tests for `id_sync::transfer` (#5345, #4975).
//!
//! Producer audit batch: Run 209 (`id-sync-audit-213240-transfer-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_receipt() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{1,32}",
        "[a-zA-Z0-9._/-]{1,32}",
        any::<[u8; 32]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hash_bytes, source_name, dest_name, key_bytes, already_present, replaced)| {
                TransferReceipt {
                    hash: Hash::from_bytes(hash_bytes),
                    source_name,
                    dest_name,
                    dest: SecretKey::from_bytes(&key_bytes).public(),
                    already_present,
                    replaced,
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_transfer_receipt_outcome_classification_invariants(receipt in arb_receipt()) {
        let outcome = receipt.outcome();
        let expected = if receipt.already_present {
            TransferOutcome::AlreadyPresent
        } else if receipt.replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(outcome, expected);

        // pushed_bytes is strictly the negation of already_present.
        prop_assert_eq!(receipt.pushed_bytes(), !receipt.already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            matches!(outcome, TransferOutcome::Copied | TransferOutcome::Replaced)
        );

        // Outcome label is stable and non-empty.
        let label = outcome.as_str();
        prop_assert!(matches!(label, "copied" | "already_present" | "replaced"));
    }

    #[test]
    fn prop_transfer_receipt_rename_detection(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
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
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let same_name = TransferReceipt {
            dest_name: source_name,
            ..receipt
        };
        prop_assert!(!same_name.is_renamed());
    }
}

#[test]
fn transfer_outcome_labels_are_mutually_distinct() {
    let labels = [
        TransferOutcome::Copied.as_str(),
        TransferOutcome::AlreadyPresent.as_str(),
        TransferOutcome::Replaced.as_str(),
    ];
    assert_eq!(labels, ["copied", "already_present", "replaced"]);
}

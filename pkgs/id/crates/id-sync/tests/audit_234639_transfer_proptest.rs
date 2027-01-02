//! Property-based integration tests for `id_sync::transfer`.
//!
//! Run 259 audit batch (`id-sync-audit-234639-transfer-v1`).
//! Refs #5345, Refs #4975.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashSet};

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

fn arb_receipt() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        ".*",
        ".*",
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
    /// Verifies `TransferOutcome::as_str` returns stable, non-empty,
    /// pairwise-distinct lowercase labels across all variants.
    #[test]
    fn outcome_labels_are_stable_and_bijective(outcome in arb_outcome()) {
        let label = outcome.as_str();
        let expected = match outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(label, expected);
        prop_assert!(!label.is_empty());

        let labels: BTreeSet<&str> = [
            TransferOutcome::Copied.as_str(),
            TransferOutcome::AlreadyPresent.as_str(),
            TransferOutcome::Replaced.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(labels.len(), 3);

        let mut set = HashSet::new();
        set.insert(outcome);
        prop_assert!(set.contains(&outcome));
    }

    /// Verifies `TransferReceipt::outcome()` precedence (`already_present`
    /// wins over `replaced`) and exact agreement with `pushed_bytes()`.
    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes(receipt in arb_receipt()) {
        let outcome = receipt.outcome();
        if receipt.already_present {
            prop_assert_eq!(outcome, TransferOutcome::AlreadyPresent);
            prop_assert!(!receipt.pushed_bytes());
        } else if receipt.replaced {
            prop_assert_eq!(outcome, TransferOutcome::Replaced);
            prop_assert!(receipt.pushed_bytes());
        } else {
            prop_assert_eq!(outcome, TransferOutcome::Copied);
            prop_assert!(receipt.pushed_bytes());
        }
        prop_assert_eq!(
            receipt.pushed_bytes(),
            outcome != TransferOutcome::AlreadyPresent
        );
    }

    /// Verifies `TransferReceipt::is_renamed()` matches strict string
    /// inequality between `source_name` and `dest_name` and is symmetric
    /// under swapping names.
    #[test]
    fn receipt_is_renamed_matches_name_inequality(receipt in arb_receipt()) {
        prop_assert_eq!(receipt.is_renamed(), receipt.source_name != receipt.dest_name);

        let swapped = TransferReceipt {
            source_name: receipt.dest_name.clone(),
            dest_name: receipt.source_name.clone(),
            ..receipt.clone()
        };
        prop_assert_eq!(swapped.is_renamed(), receipt.is_renamed());
        prop_assert_eq!(swapped.outcome(), receipt.outcome());
        prop_assert_eq!(swapped.pushed_bytes(), receipt.pushed_bytes());
    }

    /// Verifies `Clone`, `PartialEq`, `Eq`, and `Debug` consistency for
    /// arbitrary `TransferReceipt` values.
    #[test]
    fn receipt_clone_eq_and_debug_invariants(receipt in arb_receipt()) {
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(format!("{receipt:?}"), format!("{cloned:?}"));
        prop_assert_eq!(receipt.outcome(), cloned.outcome());
        prop_assert_eq!(receipt.pushed_bytes(), cloned.pushed_bytes());
        prop_assert_eq!(receipt.is_renamed(), cloned.is_renamed());
    }
}

//! Property-based integration tests for `id_sync::transfer` (Crate Audit 1A).
//!
//! Covers `TransferOutcome` label uniqueness and `Hash`/`Eq` consistency,
//! `TransferReceipt::outcome` precedence (`already_present` over `replaced`),
//! `pushed_bytes` boolean duality, and `is_renamed` reflexivity/symmetry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn receipt_strategy() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{1,32}",
        "[a-zA-Z0-9._/-]{1,32}",
        any::<[u8; 32]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hash_bytes, source_name, dest_name, dest_seed, already_present, replaced)| {
                TransferReceipt {
                    hash: Hash::from_bytes(hash_bytes),
                    source_name,
                    dest_name,
                    dest: SecretKey::from_bytes(&dest_seed).public(),
                    already_present,
                    replaced,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `TransferReceipt::outcome` partitions all `(already_present, replaced)`
    /// flag pairs with `already_present` taking precedence over `replaced`,
    /// while `pushed_bytes` is the exact negation of `already_present`.
    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_duality(receipt in receipt_strategy()) {
        let outcome = receipt.outcome();
        match (receipt.already_present, receipt.replaced) {
            (true, _) => {
                prop_assert_eq!(outcome, TransferOutcome::AlreadyPresent);
                prop_assert_eq!(outcome.as_str(), "already_present");
                prop_assert!(!receipt.pushed_bytes());
            }
            (false, true) => {
                prop_assert_eq!(outcome, TransferOutcome::Replaced);
                prop_assert_eq!(outcome.as_str(), "replaced");
                prop_assert!(receipt.pushed_bytes());
            }
            (false, false) => {
                prop_assert_eq!(outcome, TransferOutcome::Copied);
                prop_assert_eq!(outcome.as_str(), "copied");
                prop_assert!(receipt.pushed_bytes());
            }
        }
    }

    /// `is_renamed` is `false` iff `source_name == dest_name`, symmetric under
    /// swapping `source_name` and `dest_name`, and independent of hash or flags.
    #[test]
    fn receipt_is_renamed_reflexive_and_symmetric(receipt in receipt_strategy()) {
        prop_assert_eq!(receipt.is_renamed(), receipt.source_name != receipt.dest_name);

        let mut same = receipt.clone();
        same.dest_name = same.source_name.clone();
        prop_assert!(!same.is_renamed());

        let mut swapped = receipt.clone();
        std::mem::swap(&mut swapped.source_name, &mut swapped.dest_name);
        prop_assert_eq!(swapped.is_renamed(), receipt.is_renamed());
        prop_assert_eq!(swapped.outcome(), receipt.outcome());
        prop_assert_eq!(swapped.pushed_bytes(), receipt.pushed_bytes());
    }
}

#[test]
fn transfer_outcome_variants_and_labels_are_pairwise_distinct() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let variants: HashSet<TransferOutcome> = all.into_iter().collect();
    let labels: HashSet<&'static str> = all.into_iter().map(TransferOutcome::as_str).collect();
    assert_eq!(variants.len(), 3);
    assert_eq!(labels.len(), 3);
    for label in labels {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::transfer` outcome labels and receipt invariants.
//!
//! Covers `TransferOutcome::as_str` uniqueness and formatting, `TransferReceipt`
//! classification across all `(already_present, replaced)` combinations, and
//! `is_renamed()` symmetry and invariance properties.
//! Refs #5345.

use std::collections::HashSet;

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

proptest! {
    #[test]
    fn outcome_as_str_is_canonical_lowercase_and_injective(
        a in arb_outcome(),
        b in arb_outcome(),
    ) {
        let sa = a.as_str();
        let sb = b.as_str();
        prop_assert!(!sa.is_empty());
        prop_assert!(
            sa.bytes().all(|ch| ch.is_ascii_lowercase() || ch == b'_'),
            "unexpected label characters in {sa:?}"
        );
        prop_assert_eq!(a == b, sa == sb);
    }

    #[test]
    fn receipt_outcome_and_pushed_bytes_obey_full_boolean_matrix(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        source_name in ".*",
        dest_name in ".*",
        dest_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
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

        // Swapping source_name and dest_name preserves is_renamed(), outcome(), and pushed_bytes().
        let swapped = TransferReceipt {
            source_name: dest_name,
            dest_name: source_name,
            ..receipt.clone()
        };
        prop_assert_eq!(swapped.is_renamed(), receipt.is_renamed());
        prop_assert_eq!(swapped.outcome(), receipt.outcome());
        prop_assert_eq!(swapped.pushed_bytes(), receipt.pushed_bytes());
    }
}

#[test]
fn transfer_outcome_variants_form_three_element_distinct_set() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let set: HashSet<TransferOutcome> = all.into_iter().collect();
    assert_eq!(set.len(), 3);
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

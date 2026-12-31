//! Property-based tests for `id_sync::transfer` (Run 222 audit).
//!
//! Covers:
//! - `TransferOutcome::as_str` injectivity, non-emptiness, and exact lowercase
//!   snake_case labels across all three variants.
//! - `TransferReceipt::outcome`, `TransferReceipt::pushed_bytes`, and
//!   `TransferReceipt::is_renamed` invariants across arbitrary hashes,
//!   endpoints, filenames, and all four `(already_present, replaced)` states.
//! - Precedence contract when both `already_present` and `replaced` are true
//!   (`AlreadyPresent` wins and `pushed_bytes()` is `false`).
//! - Symmetry and reflexivity of `is_renamed()`, plus equality/clone semantics.
//!
//! Refs #5345, #4975, #4973, #5191, #4406.

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn transfer_outcome_labels_are_unique_and_pinned() {
    let variants = [
        (TransferOutcome::Copied, "copied"),
        (TransferOutcome::AlreadyPresent, "already_present"),
        (TransferOutcome::Replaced, "replaced"),
    ];
    let mut seen = BTreeSet::new();
    for (variant, expected) in variants {
        assert_eq!(variant.as_str(), expected);
        assert!(seen.insert(variant.as_str()));
    }
    assert_eq!(seen.len(), 3);
}

proptest! {
    #[test]
    fn receipt_outcome_and_pushed_bytes_follow_boolean_precedence(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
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

        let expected_outcome = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        // Clone and equality round-trip.
        let cloned = receipt.clone();
        prop_assert_eq!(cloned, receipt);
    }

    #[test]
    fn receipt_is_renamed_is_reflexive_and_symmetric(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        a in ".*",
        b in ".*",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&key_bytes).public();

        let same = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!same.is_renamed());

        let forward = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: b.clone(),
            dest,
            already_present: false,
            replaced: true,
        };
        let reverse = TransferReceipt {
            hash,
            source_name: b,
            dest_name: a,
            dest,
            already_present: false,
            replaced: true,
        };
        prop_assert_eq!(forward.is_renamed(), reverse.is_renamed());
    }

    #[test]
    fn receipt_outcome_label_matches_classification_for_boundary_hashes(
        all_ones in any::<bool>(),
        key_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let bytes = if all_ones { [0xFFu8; 32] } else { [0u8; 32] };
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(bytes),
            source_name: String::new(),
            dest_name: String::new(),
            dest: SecretKey::from_bytes(&key_bytes).public(),
            already_present,
            replaced,
        };
        let label = receipt.outcome().as_str();
        prop_assert!(matches!(label, "copied" | "already_present" | "replaced"));
        prop_assert!(!receipt.is_renamed());
    }
}

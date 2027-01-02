//! Complementary rename-symmetry, `Hash` sensitivity, and `TransferOutcome`
//! set-membership property-based tests for `id_sync::transfer`
//! (Run 248, `2027-01-02T01:29:12Z`; Refs #5345).
//!
//! Focuses on `TransferOutcome` `Hash` + `Eq` consistency in `HashSet`,
//! snake_case ASCII `as_str()` labels, `TransferReceipt::is_renamed()`
//! symmetry/reflexivity independent of outcome flags, and `Hash` / `dest`
//! mutation sensitivity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn transfer_outcome_hash_set_and_snake_case_labels() {
    let variants = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let set: HashSet<TransferOutcome> = variants.into_iter().collect();
    assert_eq!(set.len(), 3);
    for v in variants {
        let label = v.as_str();
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'),
            "expected lowercase snake_case label, got {label:?}"
        );
    }
}

proptest! {
    /// `TransferReceipt::is_renamed()` is reflexive (`false` when names match),
    /// symmetric under swapping `source_name` and `dest_name`, and independent
    /// of `already_present` and `replaced`.
    #[test]
    fn is_renamed_is_symmetric_and_orthogonal_to_outcome_flags(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        src in "[a-zA-Z0-9._/-]{0,28}",
        dst in "[a-zA-Z0-9._/-]{0,28}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);

        let forward = TransferReceipt {
            hash,
            source_name: src.clone(),
            dest_name: dst.clone(),
            dest,
            already_present,
            replaced,
        };
        let swapped = TransferReceipt {
            source_name: dst.clone(),
            dest_name: src.clone(),
            ..forward.clone()
        };
        let same_name = TransferReceipt {
            source_name: src.clone(),
            dest_name: src.clone(),
            ..forward.clone()
        };

        prop_assert_eq!(forward.is_renamed(), src != dst);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!same_name.is_renamed());
        prop_assert_eq!(forward.outcome(), swapped.outcome());
        prop_assert_eq!(forward.pushed_bytes(), swapped.pushed_bytes());
    }

    /// Flipping a single bit in the blob payload produces a distinct `Hash`
    /// and a distinct `TransferReceipt` while keeping outcome classification
    /// unchanged.
    #[test]
    fn payload_bit_flip_changes_receipt_hash_and_equality(
        key_bytes in any::<[u8; 32]>(),
        mut payload in prop::collection::vec(any::<u8>(), 1..=64),
        idx in any::<usize>(),
        bit in 0u8..8u8,
        name in "[a-zA-Z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let original = TransferReceipt {
            hash: Hash::new(&payload),
            source_name: name.clone(),
            dest_name: name,
            dest,
            already_present,
            replaced,
        };

        let pos = idx % payload.len();
        payload[pos] ^= 1u8 << bit;
        let mutated = TransferReceipt {
            hash: Hash::new(&payload),
            ..original.clone()
        };

        prop_assert_ne!(original.hash, mutated.hash);
        prop_assert_ne!(&original, &mutated);
        prop_assert_eq!(original.outcome(), mutated.outcome());
        prop_assert_eq!(original.pushed_bytes(), mutated.pushed_bytes());
    }
}

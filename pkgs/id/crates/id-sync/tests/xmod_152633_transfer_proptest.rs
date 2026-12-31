//! Property-based integration tests for `id_sync::transfer` (`TransferReceipt` and `TransferOutcome`).
//!
//! Verifies outcome classification precedence, `pushed_bytes` / `is_renamed` invariants,
//! field-level equality sensitivity, `TransferOutcome` label/hash uniqueness, rename
//! symmetry, and boundary hash distinctness.
//!
//! Refs #5345, #4975.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn transfer_receipt_outcome_classification_and_pushed_bytes_invariants(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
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
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);
    }

    #[test]
    fn transfer_receipt_clone_eq_and_debug_invariants(
        hash_bytes in any::<[u8; 32]>(),
        other_hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        other_dest_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{0,40}",
        dest_name in "[a-zA-Z0-9._/-]{0,40}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(receipt.clone(), receipt.clone());

        let dbg = format!("{receipt:?}");
        let source_dbg = format!("{source_name:?}");
        let dest_dbg = format!("{dest_name:?}");
        prop_assert!(dbg.contains("TransferReceipt"));
        prop_assert!(dbg.contains(&source_dbg));
        prop_assert!(dbg.contains(&dest_dbg));

        if hash_bytes != other_hash_bytes {
            let mut mutated = receipt.clone();
            mutated.hash = Hash::from_bytes(other_hash_bytes);
            prop_assert_ne!(mutated, receipt.clone());
        }

        if dest_bytes != other_dest_bytes {
            let other_dest = SecretKey::from_bytes(&other_dest_bytes).public();
            if other_dest != dest {
                let mut mutated = receipt.clone();
                mutated.dest = other_dest;
                prop_assert_ne!(mutated, receipt.clone());
            }
        }

        let mut flipped_present = receipt.clone();
        flipped_present.already_present = !already_present;
        prop_assert_ne!(flipped_present, receipt.clone());

        let mut flipped_replaced = receipt.clone();
        flipped_replaced.replaced = !replaced;
        prop_assert_ne!(flipped_replaced, receipt);
    }

    #[test]
    fn transfer_receipt_rename_symmetry_and_boundary_hashes(
        dest_bytes in any::<[u8; 32]>(),
        name_a in ".*",
        name_b in ".*",
        payload in proptest::collection::vec(any::<u8>(), 0..128),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let payload_hash = Hash::new(&payload);
        let zero_hash = Hash::from_bytes([0x00u8; 32]);
        let ff_hash = Hash::from_bytes([0xFFu8; 32]);

        let forward = TransferReceipt {
            hash: payload_hash,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present,
            replaced,
        };
        let swapped = TransferReceipt {
            hash: payload_hash,
            source_name: name_b,
            dest_name: name_a,
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert_eq!(forward.outcome(), swapped.outcome());
        prop_assert_eq!(forward.pushed_bytes(), swapped.pushed_bytes());

        let zero_receipt = TransferReceipt {
            hash: zero_hash,
            ..forward.clone()
        };
        let ff_receipt = TransferReceipt {
            hash: ff_hash,
            ..forward
        };
        prop_assert_ne!(zero_receipt, ff_receipt);
    }
}

#[test]
fn transfer_outcome_labels_are_unique_non_empty_lowercase_snake_case() {
    let variants = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut labels = HashSet::new();
    let mut seen_variants = HashSet::new();

    for variant in variants {
        let copy = variant;
        assert_eq!(copy, variant);
        assert!(seen_variants.insert(variant));

        let label = variant.as_str();
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'),
            "unexpected non-snake-case label: {label}"
        );
        assert!(labels.insert(label));
    }

    assert_eq!(seen_variants.len(), 3);
    assert_eq!(labels.len(), 3);
}

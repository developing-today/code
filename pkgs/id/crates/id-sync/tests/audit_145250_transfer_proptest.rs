//! Property-based tests for [`id_sync::transfer`] public receipt and outcome invariants.
//!
//! Refs #5345 #4975 #4973 #5191 #4406

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hash_from(bytes: [u8; 32]) -> Hash {
    Hash::from_bytes(bytes)
}

fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

proptest! {
    #[test]
    fn transfer_receipt_outcome_pushed_bytes_and_rename_oracle(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: hash_from(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_from(dest_bytes),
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
    fn transfer_receipt_valid_outcomes_bijection_and_clone_eq(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,24}",
        dest_name in ".{0,24}",
        state_kind in 0u8..3u8,
    ) {
        let (already_present, replaced, expected_outcome, expected_pushed) = match state_kind {
            0 => (false, false, TransferOutcome::Copied, true),
            1 => (true, false, TransferOutcome::AlreadyPresent, false),
            _ => (false, true, TransferOutcome::Replaced, true),
        };

        let receipt = TransferReceipt {
            hash: hash_from(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_from(dest_bytes),
            already_present,
            replaced,
        };

        prop_assert!(!(receipt.already_present && receipt.replaced));
        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), expected_pushed);
        prop_assert_eq!(receipt.clone(), receipt.clone());

        let mut flipped_hash_bytes = hash_bytes;
        flipped_hash_bytes[0] ^= 0xFF;
        let diff_hash = TransferReceipt {
            hash: hash_from(flipped_hash_bytes),
            ..receipt.clone()
        };
        prop_assert_ne!(diff_hash, receipt.clone());

        let diff_dest_name = TransferReceipt {
            dest_name: format!("{dest_name}-other"),
            ..receipt.clone()
        };
        prop_assert_ne!(diff_dest_name, receipt);
    }

    #[test]
    fn transfer_receipt_is_renamed_symmetry_and_identity(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        a in ".{0,32}",
        b in ".{0,32}",
    ) {
        let hash = hash_from(hash_bytes);
        let dest = endpoint_from(dest_bytes);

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
            replaced: false,
        };
        let reverse = TransferReceipt {
            hash,
            source_name: b.clone(),
            dest_name: a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert_eq!(forward.is_renamed(), reverse.is_renamed());
        prop_assert_eq!(forward.is_renamed(), a != b);
    }
}

#[test]
fn transfer_outcome_labels_are_distinct_non_empty_snake_case() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let variants: HashSet<TransferOutcome> = all.into_iter().collect();
    assert_eq!(variants.len(), 3);

    let mut labels = HashSet::new();
    for outcome in all {
        let label = outcome.as_str();
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'),
            "expected lowercase snake_case label, got {label:?}"
        );
        assert!(labels.insert(label), "duplicate label {label:?}");
    }
    assert_eq!(labels.len(), 3);
}

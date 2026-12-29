//! Property-based tests for `id_sync::transfer` (#4406, #5345).
//!
//! Covers `TransferReceipt::{outcome, pushed_bytes, is_renamed}` mutual
//! exclusivity, `already_present` precedence, `TransferOutcome::as_str`
//! injective metric labels, and `Eq`/`Hash`/`Clone` invariants.

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn endpoint_id_from(seed: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&seed).public()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn transfer_receipt_outcome_precedence_and_predicates_hold(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,32}",
        dest_name in "[a-zA-Z0-9._/-]{1,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_id_from(dest_seed),
            already_present,
            replaced,
        };

        // `already_present` takes strict precedence over `replaced`.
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

        // Label must match the canonical lowercase variant tag.
        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);

        // Clone preserves exact equality and derived predicates.
        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
    }

    #[test]
    fn transfer_receipt_rename_symmetry_and_same_name_identity(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        name_a in "[a-zA-Z0-9._-]{1,24}",
        name_b in "[a-zA-Z0-9._-]{1,24}",
    ) {
        let dest = endpoint_id_from(dest_seed);
        let hash = Hash::from_bytes(hash_bytes);

        let same = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!same.is_renamed());

        let forward = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present: false,
            replaced: true,
        };
        let reverse = TransferReceipt {
            hash,
            source_name: name_b,
            dest_name: name_a,
            dest,
            already_present: false,
            replaced: true,
        };
        prop_assert_eq!(forward.is_renamed(), reverse.is_renamed());
    }

    #[test]
    fn transfer_outcome_labels_are_unique_and_non_empty(
        idx_a in 0usize..3,
        idx_b in 0usize..3,
    ) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let mut labels = HashSet::new();
        for outcome in all {
            let label = outcome.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(labels.insert(label));
        }
        prop_assert_eq!(labels.len(), all.len());

        let a = all[idx_a];
        let b = all[idx_b];
        prop_assert_eq!(a == b, a.as_str() == b.as_str());
    }
}

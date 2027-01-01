//! Property-based tests for `id_sync::transfer` (Refs #5345).
//!
//! Covers `TransferOutcome` label stability, `TransferReceipt::outcome` precedence,
//! `pushed_bytes` / `is_renamed` invariants, and field-level equality independence.

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn name_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..24)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn transfer_receipt_outcome_precedence_and_pushed_bytes_consistency(
        hash_bytes in bytes32_strategy(),
        dest_seed in bytes32_strategy(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };

        let outcome = receipt.outcome();
        if already_present {
            prop_assert_eq!(outcome, TransferOutcome::AlreadyPresent);
            prop_assert_eq!(outcome.as_str(), "already_present");
            prop_assert!(!receipt.pushed_bytes());
        } else if replaced {
            prop_assert_eq!(outcome, TransferOutcome::Replaced);
            prop_assert_eq!(outcome.as_str(), "replaced");
            prop_assert!(receipt.pushed_bytes());
        } else {
            prop_assert_eq!(outcome, TransferOutcome::Copied);
            prop_assert_eq!(outcome.as_str(), "copied");
            prop_assert!(receipt.pushed_bytes());
        }
    }

    #[test]
    fn transfer_receipt_is_renamed_iff_names_differ(
        hash_bytes in bytes32_strategy(),
        dest_seed in bytes32_strategy(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let expected_renamed = source_name != dest_name;
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };

        prop_assert_eq!(receipt.is_renamed(), expected_renamed);
        let cloned = receipt.clone();
        prop_assert_eq!(cloned, receipt);
    }

    #[test]
    fn transfer_receipt_field_mutations_preserve_orthogonal_predicates(
        hash_a in bytes32_strategy(),
        hash_b in bytes32_strategy(),
        dest_a in bytes32_strategy(),
        dest_b in bytes32_strategy(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        prop_assume!(hash_a != hash_b);
        prop_assume!(dest_a != dest_b);

        let base = TransferReceipt {
            hash: Hash::from_bytes(hash_a),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&dest_a).public(),
            already_present,
            replaced,
        };

        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(hash_b),
            ..base.clone()
        };
        prop_assert_ne!(&diff_hash, &base);
        prop_assert_eq!(diff_hash.outcome(), base.outcome());
        prop_assert_eq!(diff_hash.pushed_bytes(), base.pushed_bytes());
        prop_assert_eq!(diff_hash.is_renamed(), base.is_renamed());

        let diff_dest = TransferReceipt {
            dest: SecretKey::from_bytes(&dest_b).public(),
            ..base.clone()
        };
        prop_assert_ne!(&diff_dest, &base);
        prop_assert_eq!(diff_dest.outcome(), base.outcome());
        prop_assert_eq!(diff_dest.pushed_bytes(), base.pushed_bytes());
        prop_assert_eq!(diff_dest.is_renamed(), base.is_renamed());

        let same_name = TransferReceipt {
            dest_name: source_name,
            ..base
        };
        prop_assert!(!same_name.is_renamed());
        prop_assert!(!same_name.outcome().as_str().is_empty());
    }
}

//! Property-based integration tests for `id_sync::transfer` public receipt
//! and outcome classification contracts (Refs #5345).

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

const fn outcome_from_index(idx: u8) -> TransferOutcome {
    match idx % 3 {
        0 => TransferOutcome::Copied,
        1 => TransferOutcome::AlreadyPresent,
        _ => TransferOutcome::Replaced,
    }
}

fn build_receipt(
    hash_bytes: [u8; 32],
    dest_bytes: [u8; 32],
    source_name: String,
    dest_name: String,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash: Hash::from_bytes(hash_bytes),
        source_name,
        dest_name,
        dest: SecretKey::from_bytes(&dest_bytes).public(),
        already_present,
        replaced,
    }
}

proptest! {
    #[test]
    fn transfer_outcome_as_str_is_bijective_and_lowercase_snake_case(idx in any::<u8>()) {
        let outcome = outcome_from_index(idx);
        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        match outcome {
            TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
            TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
            TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
        }
        let cloned = outcome;
        prop_assert_eq!(cloned, outcome);
        let debug_repr = format!("{outcome:?}");
        prop_assert!(!debug_repr.is_empty());
    }

    #[test]
    fn receipt_outcome_precedence_already_present_dominates_replaced(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(receipt.outcome(), expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
    }

    #[test]
    fn receipt_pushed_bytes_matches_non_already_present_outcome(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._/-]{0,48}",
        dest_name in "[a-z0-9._/-]{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let is_already_present = matches!(receipt.outcome(), TransferOutcome::AlreadyPresent);
        prop_assert_eq!(receipt.pushed_bytes(), !is_already_present);
        prop_assert_eq!(receipt.pushed_bytes(), !receipt.already_present);
    }

    #[test]
    fn receipt_is_renamed_matches_name_inequality_and_symmetry(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let forward = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            dest_name.clone(),
            already_present,
            replaced,
        );
        let swapped = build_receipt(
            hash_bytes,
            dest_bytes,
            dest_name.clone(),
            source_name.clone(),
            already_present,
            replaced,
        );
        let identical = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            source_name.clone(),
            already_present,
            replaced,
        );

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!identical.is_renamed());
    }

    #[test]
    fn receipt_clone_and_debug_preserve_fields_and_classification(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._-]{0,32}",
        dest_name in "[a-zA-Z0-9._-]{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = build_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let cloned = receipt.clone();
        prop_assert_eq!(cloned.hash, receipt.hash);
        prop_assert_eq!(cloned.source_name.as_str(), receipt.source_name.as_str());
        prop_assert_eq!(cloned.dest_name.as_str(), receipt.dest_name.as_str());
        prop_assert_eq!(cloned.dest, receipt.dest);
        prop_assert_eq!(cloned.already_present, receipt.already_present);
        prop_assert_eq!(cloned.replaced, receipt.replaced);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
        let debug_repr = format!("{receipt:?}");
        prop_assert!(debug_repr.contains("TransferReceipt"));
    }
}

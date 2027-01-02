#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::transfer`
//! (run `051931`, `TransferReceipt` and `TransferOutcome` invariants).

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

fn make_receipt(
    payload: &[u8],
    key_bytes: [u8; 32],
    source_name: String,
    dest_name: String,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash: Hash::new(payload),
        source_name,
        dest_name,
        dest: SecretKey::from_bytes(&key_bytes).public(),
        already_present,
        replaced,
    }
}

proptest! {
    #[test]
    fn outcome_classification_precedence_and_pushed_bytes_duality(
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,24}",
        dest_name in "[a-zA-Z0-9._/-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            &payload,
            key_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let outcome = receipt.outcome();
        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(outcome, expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            outcome != TransferOutcome::AlreadyPresent
        );
    }

    #[test]
    fn is_renamed_is_symmetric_and_irreflexive(
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{0,32}",
        dest_name in "[a-zA-Z0-9._/-]{0,32}",
    ) {
        let forward = make_receipt(
            b"forward",
            key_bytes,
            source_name.clone(),
            dest_name.clone(),
            false,
            false,
        );
        let swapped = make_receipt(
            b"swapped",
            key_bytes,
            dest_name.clone(),
            source_name.clone(),
            false,
            false,
        );
        let reflexive = make_receipt(
            b"same",
            key_bytes,
            source_name.clone(),
            source_name.clone(),
            false,
            false,
        );

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!reflexive.is_renamed());
    }

    #[test]
    fn outcome_as_str_is_bijective_lowercase_snake_case(
        a in arb_outcome(),
        b in arb_outcome(),
    ) {
        let label_a = a.as_str();
        prop_assert!(!label_a.is_empty());
        prop_assert!(label_a.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'));
        prop_assert_eq!(a == b, label_a == b.as_str());

        let mut labels = HashSet::new();
        labels.insert(TransferOutcome::Copied.as_str());
        labels.insert(TransferOutcome::AlreadyPresent.as_str());
        labels.insert(TransferOutcome::Replaced.as_str());
        prop_assert_eq!(labels.len(), 3);
    }

    #[test]
    fn receipt_clone_eq_and_debug_consistency(
        payload in proptest::collection::vec(any::<u8>(), 0..32),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,20}",
        dest_name in "[a-z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            &payload,
            key_bytes,
            source_name.clone(),
            dest_name.clone(),
            already_present,
            replaced,
        );
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);

        let mut flipped_present = receipt.clone();
        flipped_present.already_present = !already_present;
        prop_assert_ne!(&receipt, &flipped_present);

        let mut flipped_replaced = receipt.clone();
        flipped_replaced.replaced = !replaced;
        prop_assert_ne!(&receipt, &flipped_replaced);

        let dbg_text = format!("{receipt:?}");
        prop_assert!(dbg_text.contains("TransferReceipt"));
        prop_assert!(dbg_text.contains(source_name.as_str()));
        prop_assert!(dbg_text.contains(dest_name.as_str()));
    }

    #[test]
    fn outcome_hash_set_cardinality_matches_equality(
        a in arb_outcome(),
        b in arb_outcome(),
    ) {
        let mut set = HashSet::new();
        set.insert(a);
        set.insert(b);
        let expected_len = if a == b { 1 } else { 2 };
        prop_assert_eq!(set.len(), expected_len);
    }
}

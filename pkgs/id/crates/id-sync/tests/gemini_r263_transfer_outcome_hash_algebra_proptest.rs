//! Property-based tests for `id_sync::transfer` outcome hash/equality algebra,
//! flag-precedence classification, rename equivalence laws, and receipt equality
//! (`Refs #5345`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

fn make_receipt(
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
        dest: endpoint_from(dest_bytes),
        already_present,
        replaced,
    }
}

#[test]
fn transfer_outcome_labels_are_bijective_lowercase_snake_case() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut labels = HashSet::new();
    for outcome in all {
        let label = outcome.as_str();
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        assert!(labels.insert(label), "duplicate outcome label {label}");
    }
    assert_eq!(labels.len(), 3);
}

proptest! {
    #[test]
    fn transfer_outcome_hash_set_cardinality_and_label_consistency(
        outcomes in prop::collection::vec(arb_outcome(), 0..64),
    ) {
        let unique_outcomes: HashSet<TransferOutcome> = outcomes.iter().copied().collect();
        let unique_labels: HashSet<&'static str> =
            outcomes.iter().map(|o| o.as_str()).collect();
        prop_assert!(unique_outcomes.len() <= 3);
        prop_assert_eq!(unique_outcomes.len(), unique_labels.len());

        for outcome in unique_outcomes {
            let copied = outcome;
            prop_assert_eq!(outcome, copied);
            prop_assert_eq!(outcome.as_str(), copied.as_str());
        }
    }

    #[test]
    fn receipt_flag_precedence_and_pushed_bytes_consistency(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );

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
    }

    #[test]
    fn receipt_is_renamed_obeys_reflexivity_symmetry_and_field_invariance(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        name_a in ".*",
        name_b in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let same = make_receipt(
            hash_a,
            dest_a,
            name_a.clone(),
            name_a.clone(),
            already_present,
            replaced,
        );
        prop_assert!(!same.is_renamed());

        let fwd = make_receipt(
            hash_a,
            dest_a,
            name_a.clone(),
            name_b.clone(),
            already_present,
            replaced,
        );
        let rev = make_receipt(
            hash_b,
            dest_b,
            name_b.clone(),
            name_a.clone(),
            !already_present,
            !replaced,
        );
        prop_assert_eq!(fwd.is_renamed(), name_a != name_b);
        prop_assert_eq!(fwd.is_renamed(), rev.is_renamed());
    }

    #[test]
    fn receipt_clone_equals_original_and_single_field_mutation_breaks_equality(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let orig = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let cloned = orig.clone();
        prop_assert_eq!(&orig, &cloned);
        prop_assert_eq!(orig.outcome(), cloned.outcome());
        prop_assert_eq!(orig.pushed_bytes(), cloned.pushed_bytes());
        prop_assert_eq!(orig.is_renamed(), cloned.is_renamed());

        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0x01;
        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(flipped_hash),
            ..orig.clone()
        };
        prop_assert_ne!(&orig, &diff_hash);

        let diff_source = TransferReceipt {
            source_name: format!("{}x", orig.source_name),
            ..orig.clone()
        };
        prop_assert_ne!(&orig, &diff_source);

        let diff_dest_name = TransferReceipt {
            dest_name: format!("{}y", orig.dest_name),
            ..orig.clone()
        };
        prop_assert_ne!(&orig, &diff_dest_name);

        let diff_already = TransferReceipt {
            already_present: !orig.already_present,
            ..orig.clone()
        };
        prop_assert_ne!(&orig, &diff_already);

        let diff_replaced = TransferReceipt {
            replaced: !orig.replaced,
            ..orig
        };
        prop_assert_ne!(&cloned, &diff_replaced);
    }
}

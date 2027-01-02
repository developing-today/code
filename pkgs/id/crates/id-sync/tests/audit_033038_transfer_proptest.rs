//! Property-based audit tests for `id_sync::transfer` (#5345, #4975, #4406).
//!
//! Covers `TransferReceipt::outcome`, `TransferReceipt::pushed_bytes`,
//! `TransferReceipt::is_renamed`, `TransferOutcome::as_str`, hash/equality
//! invariants, boolean-flag precedence, and field-sensitivity across arbitrary
//! hashes, endpoint IDs, and UTF-8 file names.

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

fn make_receipt(
    hash_bytes: [u8; 32],
    dest_bytes: [u8; 32],
    source_name: String,
    dest_name: String,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash: hash_from(hash_bytes),
        source_name,
        dest_name,
        dest: endpoint_from(dest_bytes),
        already_present,
        replaced,
    }
}

proptest! {
    #[test]
    fn outcome_and_pushed_bytes_match_flag_matrix(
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

        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);
    }

    #[test]
    fn outcome_is_invariant_under_name_hash_and_dest_changes(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        source_a in ".*",
        source_b in ".*",
        dest_name_a in ".*",
        dest_name_b in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let a = make_receipt(hash_a, dest_a, source_a, dest_name_a, already_present, replaced);
        let b = make_receipt(hash_b, dest_b, source_b, dest_name_b, already_present, replaced);

        prop_assert_eq!(a.outcome(), b.outcome());
        prop_assert_eq!(a.outcome().as_str(), b.outcome().as_str());
        prop_assert_eq!(a.pushed_bytes(), b.pushed_bytes());
    }

    #[test]
    fn is_renamed_is_exact_symmetric_and_flag_independent(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let forward = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            dest_name.clone(),
            already_present,
            replaced,
        );
        let swapped = make_receipt(
            hash_bytes,
            dest_bytes,
            dest_name.clone(),
            source_name.clone(),
            !already_present,
            !replaced,
        );
        let same = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name.clone(),
            source_name.clone(),
            already_present,
            replaced,
        );

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!same.is_renamed());
    }

    #[test]
    fn receipt_clone_and_eq_are_reflexive_and_field_sensitive(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let base = make_receipt(
            hash_bytes,
            dest_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );
        let cloned = base.clone();
        prop_assert_eq!(&base, &cloned);
        let rendered = format!("{base:?}");
        prop_assert!(!rendered.is_empty(), "Debug rendering must be non-empty");

        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0xFF;
        let diff_hash = TransferReceipt {
            hash: hash_from(flipped_hash),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_hash);

        let diff_source = TransferReceipt {
            source_name: format!("{}_alt", base.source_name),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_source);

        let diff_dest_name = TransferReceipt {
            dest_name: format!("{}_alt", base.dest_name),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_dest_name);

        let diff_already = TransferReceipt {
            already_present: !already_present,
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_already);

        let diff_replaced = TransferReceipt {
            replaced: !replaced,
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_replaced);
    }

    #[test]
    fn both_flags_true_consistently_prioritizes_already_present(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
    ) {
        let receipt = make_receipt(hash_bytes, dest_bytes, source_name, dest_name, true, true);
        prop_assert_eq!(receipt.outcome(), TransferOutcome::AlreadyPresent);
        prop_assert_eq!(receipt.outcome().as_str(), "already_present");
        prop_assert!(!receipt.pushed_bytes());
    }
}

#[test]
fn transfer_outcome_variants_have_distinct_labels_hashes_and_debug() {
    let variants = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let set: HashSet<TransferOutcome> = variants.into_iter().collect();
    assert_eq!(set.len(), 3);

    let labels: HashSet<&'static str> = variants.into_iter().map(TransferOutcome::as_str).collect();
    assert_eq!(labels.len(), 3);
    assert!(labels.contains("copied"));
    assert!(labels.contains("already_present"));
    assert!(labels.contains("replaced"));

    for variant in variants {
        assert!(!format!("{variant:?}").is_empty());
    }
}

//! Property-based tests for `id_sync::transfer` public receipt and outcome
//! classification contracts (Run 173 audit, Refs #5345, #4975).
//!
//! Covers `TransferReceipt::outcome`, `TransferReceipt::pushed_bytes`,
//! `TransferReceipt::is_renamed`, `TransferOutcome::as_str`, and equality /
//! hashing invariants across arbitrary hashes, endpoint IDs, and filenames.

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_receipt_outcome_precedence_and_pushed_bytes_invariant(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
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
    }

    #[test]
    fn prop_receipt_is_renamed_matches_exact_name_inequality(
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes([1u8; 32]),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_from([2u8; 32]),
            already_present: false,
            replaced: false,
        };
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
    }

    #[test]
    fn prop_transfer_outcome_labels_are_stable_and_lowercase(
        outcome in outcome_strategy(),
    ) {
        let label = outcome.as_str();
        let expected = match outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(label, expected);
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    #[test]
    fn prop_receipt_clone_eq_and_field_sensitivity(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,16}",
        dest_name in "[a-z0-9._-]{1,16}",
    ) {
        let r = TransferReceipt {
            hash: Hash::from_bytes(hash_a),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: endpoint_from(dest_a),
            already_present: false,
            replaced: false,
        };
        let cloned = r.clone();
        prop_assert_eq!(&r, &cloned);
        prop_assert_eq!(r.outcome(), cloned.outcome());
        prop_assert_eq!(r.pushed_bytes(), cloned.pushed_bytes());
        prop_assert_eq!(r.is_renamed(), cloned.is_renamed());

        if hash_a != hash_b {
            let mut diff_hash = cloned.clone();
            diff_hash.hash = Hash::from_bytes(hash_b);
            prop_assert_ne!(&r, &diff_hash);
        }
        if endpoint_from(dest_a) != endpoint_from(dest_b) {
            let mut diff_dest = cloned;
            diff_dest.dest = endpoint_from(dest_b);
            prop_assert_ne!(&r, &diff_dest);
        }
    }
}

#[test]
fn transfer_outcome_variants_hash_distinctly() {
    let mut set = HashSet::new();
    set.insert(TransferOutcome::Copied);
    set.insert(TransferOutcome::AlreadyPresent);
    set.insert(TransferOutcome::Replaced);
    assert_eq!(set.len(), 3);

    let labels: HashSet<&str> = set.iter().map(|o| o.as_str()).collect();
    assert_eq!(labels.len(), 3);
}

#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::transfer`
//! (`TransferOutcome` and `TransferReceipt` invariants, Refs #5345).

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_consistency(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_bytes).public(),
            already_present,
            replaced,
        };

        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
    }

    #[test]
    fn receipt_is_renamed_matches_exact_name_inequality(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        suffix in ".+",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();

        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let same_name = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!same_name.is_renamed());

        let renamed = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: format!("{source_name}{suffix}"),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(renamed.is_renamed());
    }

    #[test]
    fn transfer_outcome_as_str_is_bijective_lowercase_snake_case(
        a in outcome_strategy(),
        b in outcome_strategy(),
    ) {
        prop_assert_eq!(a == b, a.as_str() == b.as_str());
        for outcome in [a, b] {
            let label = outcome.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'));
            match outcome {
                TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
                TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
                TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
            }
        }
    }

    #[test]
    fn receipt_clone_eq_and_debug_preserve_all_fields(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_bytes).public(),
            already_present,
            replaced,
        };

        prop_assert_eq!(&receipt.clone(), &receipt);
        let receipt_debug = format!("{receipt:?}");
        prop_assert!(receipt_debug.contains("TransferReceipt"));

        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0x01;
        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(flipped_hash),
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_hash, &receipt);

        let diff_flag = TransferReceipt {
            already_present: !already_present,
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_flag, &receipt);
    }

    #[test]
    fn boundary_hashes_preserve_identity_and_outcome(
        dest_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let zero = TransferReceipt {
            hash: Hash::from_bytes([0x00u8; 32]),
            source_name: "boundary.bin".to_owned(),
            dest_name: "boundary.bin".to_owned(),
            dest,
            already_present,
            replaced,
        };
        let max = TransferReceipt {
            hash: Hash::from_bytes([0xFFu8; 32]),
            ..zero.clone()
        };

        prop_assert_ne!(&zero, &max);
        prop_assert_eq!(zero.outcome(), max.outcome());
        prop_assert_eq!(zero.pushed_bytes(), max.pushed_bytes());
        prop_assert!(!zero.is_renamed());
        prop_assert!(!max.is_renamed());
    }
}

#[test]
fn transfer_outcome_hash_set_has_three_distinct_variants() {
    let set: HashSet<TransferOutcome> = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ]
    .into_iter()
    .collect();
    assert_eq!(set.len(), 3);
}

//! Property-based audit suite for `id-sync` `transfer`.
//!
//! Covers `TransferReceipt::outcome` precedence and `pushed_bytes` complement,
//! `TransferOutcome::as_str` stability and uniqueness, `is_renamed` exact
//! inequality and symmetry, clone/equality field preservation, and `Hash`/`Eq`
//! consistency across outcomes (Refs #4973, #5191, #5345).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as StdHash, Hasher};

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hash_of_outcome(outcome: TransferOutcome) -> u64 {
    let mut hasher = DefaultHasher::new();
    outcome.hash(&mut hasher);
    hasher.finish()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn outcome_precedence_and_pushed_bytes_complement(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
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
    fn outcome_as_str_labels_are_unique_snake_case_and_stable(
        choice in 0usize..3usize,
    ) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let labels: HashSet<&'static str> = all.iter().map(|o| o.as_str()).collect();
        prop_assert_eq!(labels.len(), 3);

        let selected = all[choice];
        let label = selected.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        );
        match selected {
            TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
            TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
            TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
        }
    }

    #[test]
    fn is_renamed_exact_string_inequality_and_symmetry(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in ".{0,48}",
        dest_name in ".{0,48}",
    ) {
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let hash = Hash::from_bytes(hash_bytes);

        let forward = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let swapped = TransferReceipt {
            hash,
            source_name: dest_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let same = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!same.is_renamed());
    }

    #[test]
    fn receipt_clone_equality_and_field_preservation(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        prop_assume!(hash_a != hash_b);
        let ep_a = SecretKey::from_bytes(&dest_a).public();
        let ep_b = SecretKey::from_bytes(&dest_b).public();
        prop_assume!(ep_a != ep_b);

        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_a),
            source_name,
            dest_name,
            dest: ep_a,
            already_present,
            replaced,
        };
        prop_assert_eq!(&receipt, &receipt.clone());
        prop_assert!(!format!("{receipt:?}").is_empty(), "expected the asserted condition to hold");

        let mut diff_hash = receipt.clone();
        diff_hash.hash = Hash::from_bytes(hash_b);
        prop_assert_ne!(&receipt, &diff_hash);

        let mut diff_dest = receipt.clone();
        diff_dest.dest = ep_b;
        prop_assert_ne!(&receipt, &diff_dest);

        let mut diff_flag = receipt.clone();
        diff_flag.already_present = !already_present;
        prop_assert_ne!(&receipt, &diff_flag);
    }

    #[test]
    fn outcome_hash_and_eq_consistency_across_receipts(
        a_present in any::<bool>(),
        a_replaced in any::<bool>(),
        b_present in any::<bool>(),
        b_replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&[1u8; 32]).public();
        let hash = Hash::from_bytes([2u8; 32]);

        let ra = TransferReceipt {
            hash,
            source_name: "a".to_owned(),
            dest_name: "a".to_owned(),
            dest,
            already_present: a_present,
            replaced: a_replaced,
        };
        let rb = TransferReceipt {
            hash,
            source_name: "b".to_owned(),
            dest_name: "c".to_owned(),
            dest,
            already_present: b_present,
            replaced: b_replaced,
        };

        let oa = ra.outcome();
        let ob = rb.outcome();
        if oa == ob {
            prop_assert_eq!(hash_of_outcome(oa), hash_of_outcome(ob));
            prop_assert_eq!(oa.as_str(), ob.as_str());
        } else {
            prop_assert_ne!(oa.as_str(), ob.as_str());
        }
    }
}

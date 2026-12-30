//! Property-based tests for [`id_sync::transfer`] public receipt and outcome API
//! (`Refs #8904`, `Refs #5345`).
//!
//! Covers [`TransferOutcome::as_str`] stability, [`TransferReceipt::outcome`]
//! precedence and mutual exclusion, [`TransferReceipt::pushed_bytes`], and
//! [`TransferReceipt::is_renamed`] invariants across arbitrary names, hashes, and nodes.

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/-]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_invariants(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in arb_name(),
        dest_name in arb_name(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&key_bytes).public(),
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
            matches!(receipt.outcome(), TransferOutcome::Copied | TransferOutcome::Replaced)
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
    }

    #[test]
    fn outcome_as_str_is_bijective_lowercase_snake_case(
        variant_idx in 0u8..3u8,
    ) {
        let outcome = match variant_idx {
            0 => TransferOutcome::Copied,
            1 => TransferOutcome::AlreadyPresent,
            _ => TransferOutcome::Replaced,
        };
        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));

        let expected = match outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(label, expected);
    }

    #[test]
    fn rename_detection_is_symmetric_and_irreflexive(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        a in arb_name(),
        b in arb_name(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&key_bytes).public();

        let same = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!same.is_renamed());

        let ab = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: b.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let ba = TransferReceipt {
            hash,
            source_name: b,
            dest_name: a,
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert_eq!(ab.is_renamed(), ba.is_renamed());
    }

    #[test]
    fn receipt_equality_and_clone_preserve_all_derived_queries(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        key_bytes in any::<[u8; 32]>(),
        source_name in arb_name(),
        dest_name in arb_name(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::new(&payload),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&key_bytes).public(),
            already_present,
            replaced,
        };
        let cloned = receipt.clone();

        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(receipt.outcome(), cloned.outcome());
        prop_assert_eq!(receipt.outcome().as_str(), cloned.outcome().as_str());
        prop_assert_eq!(receipt.pushed_bytes(), cloned.pushed_bytes());
        prop_assert_eq!(receipt.is_renamed(), cloned.is_renamed());
    }
}

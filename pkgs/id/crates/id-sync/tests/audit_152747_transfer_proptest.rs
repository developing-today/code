//! Property-based audit tests for [`id_sync::transfer`] (run 20261229-152747).
//!
//! Covers `TransferReceipt::outcome` precedence (`AlreadyPresent` > `Replaced`
//! > `Copied`), `TransferReceipt::pushed_bytes` equivalence with
//! `!already_present`, `TransferReceipt::is_renamed` exact inequality semantics,
//! `TransferOutcome::as_str` bijection, and `Clone`/`Eq`/`Debug` invariants.
//!
//! Refs #5345, #4406.

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn transfer_receipt_outcome_precedence_and_flags(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        source_name in "[a-zA-Z0-9._/-]{0,32}",
        dest_name in "[a-zA-Z0-9._/-]{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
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
        prop_assert_eq!(receipt.pushed_bytes(), receipt.outcome() != TransferOutcome::AlreadyPresent);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        let receipt_debug = format!("{receipt:?}");
        prop_assert!(!receipt_debug.is_empty());
    }

    #[test]
    fn transfer_receipt_identical_names_are_never_renamed(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        name in ".{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash: Hash::new(&payload),
            source_name: name.clone(),
            dest_name: name,
            dest,
            already_present,
            replaced,
        };

        prop_assert!(!receipt.is_renamed());
    }

    #[test]
    fn transfer_receipt_distinct_names_are_always_renamed(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        base in "[a-z0-9_-]{0,24}",
        suffix in "[a-z0-9_-]{1,8}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let dest_name = format!("{base}-{suffix}");
        let receipt = TransferReceipt {
            hash: Hash::new(&payload),
            source_name: base,
            dest_name,
            dest,
            already_present,
            replaced,
        };

        prop_assert!(receipt.is_renamed());
    }
}

#[test]
fn transfer_outcome_as_str_is_exhaustive_and_unique() {
    let variants = [
        (TransferOutcome::Copied, "copied"),
        (TransferOutcome::AlreadyPresent, "already_present"),
        (TransferOutcome::Replaced, "replaced"),
    ];
    let mut seen = BTreeSet::new();
    for (variant, expected) in variants {
        assert_eq!(variant.as_str(), expected);
        assert!(seen.insert(variant.as_str()));
        assert!(
            variant
                .as_str()
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        );
        assert!(!format!("{variant:?}").is_empty());
    }
    assert_eq!(seen.len(), variants.len());
}

#[test]
fn transfer_receipt_all_boolean_combinations() {
    let dest = SecretKey::from_bytes(&[9u8; 32]).public();
    let hash = Hash::new(b"audit-payload");
    let matrix = [
        (false, false, TransferOutcome::Copied, true),
        (false, true, TransferOutcome::Replaced, true),
        (true, false, TransferOutcome::AlreadyPresent, false),
        (true, true, TransferOutcome::AlreadyPresent, false),
    ];

    for (already_present, replaced, expected_outcome, expected_pushed) in matrix {
        let receipt = TransferReceipt {
            hash,
            source_name: "src.txt".to_owned(),
            dest_name: "dst.txt".to_owned(),
            dest,
            already_present,
            replaced,
        };
        assert_eq!(receipt.outcome(), expected_outcome);
        assert_eq!(receipt.pushed_bytes(), expected_pushed);
        assert!(receipt.is_renamed());
    }
}

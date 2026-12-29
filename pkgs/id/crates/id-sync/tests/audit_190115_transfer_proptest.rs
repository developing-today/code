//! Property-based tests for `id_sync::transfer`.
//!
//! Covers `TransferReceipt::{outcome, pushed_bytes, is_renamed}` precedence
//! invariants, `TransferOutcome::as_str` stability, and `Clone`/`Debug`
//! preservation across arbitrary blob hashes, names, and endpoint keys.
//!
//! Refs #4973, #4975, #5191, #5345.

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `TransferReceipt::outcome` prioritizes `already_present` over `replaced`,
    /// `pushed_bytes` is the exact negation of `already_present`, and
    /// `is_renamed` holds iff `source_name != dest_name`.
    #[test]
    fn prop_transfer_receipt_outcome_precedence_and_rename(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        source_name in "[a-zA-Z0-9._/-]{1,32}",
        dest_name in "[a-zA-Z0-9._/-]{1,32}",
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

        let expected_outcome = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        let expected_str = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.outcome().as_str(), expected_str);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let cloned = receipt.clone();
        prop_assert_eq!(cloned.hash, receipt.hash);
        prop_assert_eq!(&cloned.source_name, &receipt.source_name);
        prop_assert_eq!(&cloned.dest_name, &receipt.dest_name);
        prop_assert_eq!(cloned.dest, receipt.dest);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
        prop_assert!(!format!("{receipt:?}").is_empty(), "expected the asserted condition to hold");
    }
}

#[test]
fn transfer_outcome_variants_have_distinct_stable_strings() {
    let variants = [
        (TransferOutcome::Copied, "copied"),
        (TransferOutcome::AlreadyPresent, "already_present"),
        (TransferOutcome::Replaced, "replaced"),
    ];
    for (i, (v_i, s_i)) in variants.iter().enumerate() {
        assert_eq!(v_i.as_str(), *s_i);
        for (j, (v_j, s_j)) in variants.iter().enumerate() {
            if i != j {
                assert_ne!(v_i, v_j);
                assert_ne!(s_i, s_j);
            }
        }
    }
}

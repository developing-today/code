//! Property-based tests for `id_sync::transfer`.
//!
//! Covers `TransferReceipt` outcome classification precedence,
//! `pushed_bytes()` equivalence, `is_renamed()` symmetry, and
//! `TransferOutcome::as_str()` label invariants.

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_receipt() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        "[a-z0-9._/-]{1,24}",
        "[a-z0-9._/-]{1,24}",
        any::<[u8; 32]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hash_bytes, source_name, dest_name, key_bytes, already_present, replaced)| {
                TransferReceipt {
                    hash: Hash::from_bytes(hash_bytes),
                    source_name,
                    dest_name,
                    dest: SecretKey::from_bytes(&key_bytes).public(),
                    already_present,
                    replaced,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_invariants(receipt in arb_receipt()) {
        let outcome = receipt.outcome();
        let expected = if receipt.already_present {
            TransferOutcome::AlreadyPresent
        } else if receipt.replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(outcome, expected);

        prop_assert_eq!(receipt.pushed_bytes(), !receipt.already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            outcome != TransferOutcome::AlreadyPresent
        );

        let label = outcome.as_str();
        match outcome {
            TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
            TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
            TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
        }
    }

    #[test]
    fn receipt_is_renamed_matches_name_inequality_and_is_symmetric(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._/-]{1,24}",
        dest_name in "[a-z0-9._/-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::from_bytes(hash_bytes);

        let forward = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let swapped = TransferReceipt {
            hash,
            source_name: dest_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let identical = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!identical.is_renamed());
        prop_assert_eq!(forward.outcome(), swapped.outcome());
        prop_assert_eq!(forward.pushed_bytes(), swapped.pushed_bytes());
    }
}

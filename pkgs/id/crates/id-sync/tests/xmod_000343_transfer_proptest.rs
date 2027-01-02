#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::transfer`.
//!
//! Exercises `TransferOutcome` labels, `TransferReceipt::outcome` precedence,
//! `pushed_bytes` / `is_renamed` invariants, equality/clone laws, and
//! `Debug` representation across arbitrary hashes, endpoints, and filenames.

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_receipt() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        ".{0,48}",
        ".{0,48}",
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hash_bytes, dest_bytes, source_name, dest_name, already_present, replaced)| {
                TransferReceipt {
                    hash: Hash::from_bytes(hash_bytes),
                    source_name,
                    dest_name,
                    dest: SecretKey::from_bytes(&dest_bytes).public(),
                    already_present,
                    replaced,
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_transfer_receipt_outcome_pushed_bytes_and_rename_invariants(
        receipt in arb_receipt(),
    ) {
        let expected_outcome = if receipt.already_present {
            TransferOutcome::AlreadyPresent
        } else if receipt.replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !receipt.already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
        prop_assert_eq!(receipt.is_renamed(), receipt.source_name != receipt.dest_name);
    }

    #[test]
    fn prop_transfer_outcome_as_str_bijection_and_uniqueness(
        idx in 0usize..3usize,
    ) {
        let all = [
            (TransferOutcome::Copied, "copied"),
            (TransferOutcome::AlreadyPresent, "already_present"),
            (TransferOutcome::Replaced, "replaced"),
        ];
        if let Some((variant, expected)) = all.get(idx) {
            let label = variant.as_str();
            prop_assert_eq!(label, *expected);
            prop_assert!(!label.is_empty());
            prop_assert!(label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        let labels: BTreeSet<&str> = all.iter().map(|(v, _)| v.as_str()).collect();
        prop_assert_eq!(labels.len(), 3);
    }

    #[test]
    fn prop_transfer_receipt_clone_and_eq_sensitivity(
        receipt in arb_receipt(),
    ) {
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);

        let mut flipped_present = receipt.clone();
        flipped_present.already_present = !flipped_present.already_present;
        prop_assert_ne!(&receipt, &flipped_present);

        let mut flipped_replaced = receipt.clone();
        flipped_replaced.replaced = !flipped_replaced.replaced;
        prop_assert_ne!(&receipt, &flipped_replaced);
    }

    #[test]
    fn prop_transfer_receipt_rename_symmetry_on_swap(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        a in ".{0,48}",
        b in ".{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let r1 = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: b.clone(),
            dest,
            already_present,
            replaced,
        };
        let r2 = TransferReceipt {
            hash,
            source_name: b,
            dest_name: a.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(r1.is_renamed(), r2.is_renamed());

        let same = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: a,
            dest,
            already_present,
            replaced,
        };
        prop_assert!(!same.is_renamed());
    }

    #[test]
    fn prop_transfer_receipt_debug_format_includes_type_and_flags(
        receipt in arb_receipt(),
    ) {
        let rendered = format!("{receipt:?}");
        prop_assert!(rendered.contains("TransferReceipt"));
        prop_assert!(rendered.contains("already_present"));
        prop_assert!(rendered.contains("replaced"));
    }
}

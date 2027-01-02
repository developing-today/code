//! Complementary `EndpointId` equality sensitivity, `Clone`/`Debug`, and
//! `TransferOutcome` exhaustiveness property-based tests for `id_sync::transfer`
//! (Run 251, `2027-01-02T04:20:19Z`; Refs #5345).
//!
//! Focuses on `TransferReceipt` inequality when `dest` (`EndpointId`) differs
//! while all other fields match, `Clone` + `PartialEq` reflexivity and `Debug`
//! visibility of file names, and exact equivalence between
//! `outcome() == TransferOutcome::AlreadyPresent` and `!pushed_bytes()`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    /// Two receipts differing only in `dest` (`EndpointId`) are never equal,
    /// yet share identical `outcome()`, `pushed_bytes()`, and `is_renamed()`.
    #[test]
    fn distinct_dest_endpoint_changes_receipt_equality_only(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        src in "[a-zA-Z0-9._-]{1,20}",
        dst in "[a-zA-Z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest_a = SecretKey::from_bytes(&key_a).public();
        let dest_b = SecretKey::from_bytes(&key_b).public();
        prop_assume!(dest_a != dest_b);

        let hash = Hash::new(&payload);
        let rec_a = TransferReceipt {
            hash,
            source_name: src.clone(),
            dest_name: dst.clone(),
            dest: dest_a,
            already_present,
            replaced,
        };
        let rec_b = TransferReceipt {
            dest: dest_b,
            ..rec_a.clone()
        };

        prop_assert_ne!(&rec_a, &rec_b);
        prop_assert_eq!(rec_a.outcome(), rec_b.outcome());
        prop_assert_eq!(rec_a.pushed_bytes(), rec_b.pushed_bytes());
        prop_assert_eq!(rec_a.is_renamed(), rec_b.is_renamed());
    }

    /// `TransferReceipt` `Clone` equals the original, `Debug` includes both
    /// names, and `outcome() == AlreadyPresent` holds iff `!pushed_bytes()`.
    #[test]
    fn receipt_clone_debug_and_outcome_partition_invariants(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        src in "[a-zA-Z0-9._-]{1,20}",
        dst in "[a-zA-Z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash: Hash::new(&payload),
            source_name: src.clone(),
            dest_name: dst.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(&receipt, &receipt.clone());

        let dbg = format!("{receipt:?}");
        prop_assert!(dbg.contains("TransferReceipt"));
        prop_assert!(dbg.contains(&src));
        prop_assert!(dbg.contains(&dst));

        let outcome = receipt.outcome();
        prop_assert_eq!(
            outcome == TransferOutcome::AlreadyPresent,
            !receipt.pushed_bytes()
        );
        prop_assert!(matches!(
            outcome,
            TransferOutcome::Copied | TransferOutcome::AlreadyPresent | TransferOutcome::Replaced
        ));
    }
}

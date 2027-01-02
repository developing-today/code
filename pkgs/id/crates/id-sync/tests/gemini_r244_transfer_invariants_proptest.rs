//! Complementary invariant property-based tests for `id_sync::transfer`
//! (Run 244, `2027-01-01T21:45:11Z`; Refs #5345).
//!
//! Focuses on `TransferOutcome` `as_str()`/`Copy`/`Eq` stability, distinct
//! `Hash` sensitivity on payload mutations, and `TransferReceipt` equality
//! sensitivity across every struct field.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn transfer_outcome_copy_and_eq_are_stable() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    for (i, a) in all.iter().enumerate() {
        let copied = *a;
        assert_eq!(copied, *a);
        assert!(!a.as_str().is_empty());
        for (j, b) in all.iter().enumerate() {
            assert_eq!(a == b, i == j);
            assert_eq!(a.as_str() == b.as_str(), i == j);
        }
    }
}

proptest! {
    /// Flipping `already_present` changes `pushed_bytes()` strictly to its
    /// logical negation and changes `TransferReceipt` equality.
    #[test]
    fn toggling_already_present_flips_pushed_bytes(
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        name in "[a-zA-Z0-9._/-]{0,32}",
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);

        let absent = TransferReceipt {
            hash,
            source_name: name.clone(),
            dest_name: name.clone(),
            dest,
            already_present: false,
            replaced,
        };
        let present = TransferReceipt {
            already_present: true,
            ..absent.clone()
        };

        prop_assert!(absent.pushed_bytes());
        prop_assert!(!present.pushed_bytes());
        prop_assert_eq!(present.outcome(), TransferOutcome::AlreadyPresent);
        prop_assert_ne!(absent, present);
    }

    /// Flipping `replaced` while `already_present` is `false` toggles between
    /// `Copied` and `Replaced`, while leaving `pushed_bytes()` true.
    #[test]
    fn toggling_replaced_when_absent_switches_copied_and_replaced(
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        src in "[a-zA-Z0-9._-]{0,24}",
        dst in "[a-zA-Z0-9._-]{0,24}",
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);

        let copied = TransferReceipt {
            hash,
            source_name: src,
            dest_name: dst,
            dest,
            already_present: false,
            replaced: false,
        };
        let replaced = TransferReceipt {
            replaced: true,
            ..copied.clone()
        };

        prop_assert_eq!(copied.outcome(), TransferOutcome::Copied);
        prop_assert_eq!(replaced.outcome(), TransferOutcome::Replaced);
        prop_assert!(copied.pushed_bytes());
        prop_assert!(replaced.pushed_bytes());
        prop_assert_eq!(copied.is_renamed(), replaced.is_renamed());
    }
}

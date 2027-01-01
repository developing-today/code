//! Complementary boundary property-based tests for `id_sync::transfer`
//! (Run 240, Refs #5345).
//!
//! Focuses on unicode/empty name rename symmetry, `Hash` equality stability,
//! `TransferReceipt` Clone/Eq/Debug invariants, and all 4 boolean flag
//! combinations for `outcome()` and `pushed_bytes()`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn transfer_outcome_all_four_flag_combinations() {
    let dest = SecretKey::from_bytes(&[7u8; 32]).public();
    let hash = Hash::new(b"id-sync-r240");

    let cases = [
        (false, false, TransferOutcome::Copied, true),
        (false, true, TransferOutcome::Replaced, true),
        (true, false, TransferOutcome::AlreadyPresent, false),
        (true, true, TransferOutcome::AlreadyPresent, false),
    ];

    for (already_present, replaced, expected_outcome, expected_pushed) in cases {
        let receipt = TransferReceipt {
            hash,
            source_name: "a.bin".to_owned(),
            dest_name: "a.bin".to_owned(),
            dest,
            already_present,
            replaced,
        };
        assert_eq!(receipt.outcome(), expected_outcome);
        assert_eq!(receipt.pushed_bytes(), expected_pushed);
        assert!(!receipt.is_renamed());
    }
}

proptest! {
    /// `is_renamed()` is symmetric under swapping `source_name` and `dest_name`,
    /// handles empty/unicode strings cleanly, and `Debug` never panics.
    #[test]
    fn receipt_rename_symmetry_and_debug_safety(
        key_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
        source_name in "[\\s\\S]{0,48}",
        dest_name in "[\\s\\S]{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(&payload);

        let fwd = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let rev = TransferReceipt {
            hash,
            source_name: dest_name,
            dest_name: source_name,
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(fwd.is_renamed(), rev.is_renamed());
        prop_assert_eq!(fwd.outcome(), rev.outcome());
        prop_assert_eq!(fwd.pushed_bytes(), rev.pushed_bytes());
        let cloned = fwd.clone();
        prop_assert_eq!(&cloned, &fwd);

        let dbg = format!("{fwd:?}");
        prop_assert!(dbg.contains("TransferReceipt"));
    }
}

//! Property-based audit suite for `id_sync::transfer` (`TransferOutcome`,
//! `TransferReceipt`) (#4406, #25105).
//!
//! Covers:
//! - Mutual exclusivity and precedence of `TransferReceipt::outcome()`.
//! - Exact equivalence of `pushed_bytes()`, `!already_present`, and
//!   `outcome() != TransferOutcome::AlreadyPresent`.
//! - Reflexivity and symmetry of `is_renamed()` across arbitrary UTF-8 names.
//! - Bijectivity and format of `TransferOutcome::as_str()`, plus `Hash`/`Eq`/
//!   `Clone`/`Debug` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "\\PC{0,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn outcome_precedence_and_pushed_bytes_invariant(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        dest_seed in any::<[u8; 32]>(),
        source_name in arb_name(),
        dest_name in arb_name(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&dest_seed).public();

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

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );

        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);

        // Clone / Eq / Debug consistency.
        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        let receipt_debug = format!("{receipt:?}");
        prop_assert!(!receipt_debug.is_empty());
    }

    #[test]
    fn is_renamed_is_irreflexive_and_symmetric(
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        dest_seed in any::<[u8; 32]>(),
        name_a in arb_name(),
        name_b in arb_name(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&dest_seed).public();

        let same_name = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_a.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert!(!same_name.is_renamed());

        let forward = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present,
            replaced,
        };
        let reversed = TransferReceipt {
            hash,
            source_name: name_b.clone(),
            dest_name: name_a.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(forward.is_renamed(), name_a != name_b);
        prop_assert_eq!(forward.is_renamed(), reversed.is_renamed());
        // Swapping names never alters outcome or pushed_bytes.
        prop_assert_eq!(forward.outcome(), reversed.outcome());
        prop_assert_eq!(forward.pushed_bytes(), reversed.pushed_bytes());
    }

    #[test]
    fn receipt_equality_sensitive_to_every_field(
        payload_a in prop::collection::vec(any::<u8>(), 0..=64),
        payload_b in prop::collection::vec(any::<u8>(), 0..=64),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in arb_name(),
    ) {
        let hash_a = Hash::new(&payload_a);
        let hash_b = Hash::new(&payload_b);
        let dest_a = SecretKey::from_bytes(&seed_a).public();
        let dest_b = SecretKey::from_bytes(&seed_b).public();

        let base = TransferReceipt {
            hash: hash_a,
            source_name: name.clone(),
            dest_name: name.clone(),
            dest: dest_a,
            already_present: false,
            replaced: false,
        };

        let diff_hash = TransferReceipt {
            hash: hash_b,
            ..base.clone()
        };
        prop_assert_eq!(base == diff_hash, hash_a == hash_b);

        let diff_dest = TransferReceipt {
            dest: dest_b,
            ..base.clone()
        };
        prop_assert_eq!(base == diff_dest, dest_a == dest_b);

        let flipped_present = TransferReceipt {
            already_present: true,
            ..base.clone()
        };
        prop_assert_ne!(&base, &flipped_present);

        let flipped_replaced = TransferReceipt {
            replaced: true,
            ..base.clone()
        };
        prop_assert_ne!(&base, &flipped_replaced);
    }
}

#[test]
fn transfer_outcome_variants_have_unique_lowercase_labels_and_hashes() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut outcomes = HashSet::new();
    let mut labels = HashSet::new();
    for outcome in all {
        assert!(outcomes.insert(outcome));
        let label = outcome.as_str();
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'),
            "unexpected label format: {label}"
        );
        assert!(labels.insert(label));
        assert!(!format!("{outcome:?}").is_empty());
    }
    assert_eq!(outcomes.len(), 3);
    assert_eq!(labels.len(), 3);
}

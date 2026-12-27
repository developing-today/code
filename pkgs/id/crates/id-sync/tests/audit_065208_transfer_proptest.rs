#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::transfer`] (Run 122).
//!
//! Covers `TransferReceipt::outcome` precedence (`AlreadyPresent` > `Replaced`
//! > `Copied`), `TransferReceipt::pushed_bytes` equivalence with
//! `!already_present`, `TransferReceipt::is_renamed` exact inequality semantics,
//! and `TransferOutcome::as_str` / `Eq` / `Hash` invariants.
//!
//! Refs #5345, #4975.

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn transfer_receipt_outcome_precedence_and_pushed_bytes_invariants(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        source_name in ".{0,32}",
        dest_name in ".{0,32}",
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

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);
        prop_assert_eq!(receipt.clone(), receipt.clone());

        let label = receipt.outcome().as_str();
        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };
        prop_assert_eq!(label, expected_label);
    }

    #[test]
    fn transfer_receipt_rename_symmetry_and_hash_identity(
        key_bytes in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 0..=48),
        payload_b in prop::collection::vec(any::<u8>(), 0..=48),
        name_a in "[a-zA-Z0-9._/-]{0,24}",
        name_b in "[a-zA-Z0-9._/-]{0,24}",
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash_a = Hash::new(&payload_a);
        let hash_b = Hash::new(&payload_b);

        let forward = TransferReceipt {
            hash: hash_a,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let reverse = TransferReceipt {
            hash: hash_a,
            source_name: name_b.clone(),
            dest_name: name_a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };

        // Rename detection is symmetric and false iff names are equal.
        prop_assert_eq!(forward.is_renamed(), reverse.is_renamed());
        prop_assert_eq!(forward.is_renamed(), name_a != name_b);

        // Distinct payloads yield distinct receipt equality when hashes differ.
        if hash_a != hash_b {
            let other = TransferReceipt {
                hash: hash_b,
                ..forward.clone()
            };
            prop_assert_ne!(forward, other);
        }

        // All TransferOutcome variants have distinct labels and hash keys.
        let outcomes = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let outcome_set: HashSet<TransferOutcome> = outcomes.into_iter().collect();
        let label_set: HashSet<&str> = outcomes.into_iter().map(TransferOutcome::as_str).collect();
        prop_assert_eq!(outcome_set.len(), 3);
        prop_assert_eq!(label_set.len(), 3);
    }
}

//! Property-based integration tests for `id_sync::transfer` (Refs #5345).
//!
//! Covers public `TransferReceipt` and `TransferOutcome` invariants:
//! outcome/flag partitioning across all `(already_present, replaced)` states,
//! `pushed_bytes` equivalence, Unicode/boundary filename rename detection,
//! `Clone`/`Eq`/`Hash`/`Debug` contracts, and boundary `Hash` preservation.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

proptest! {
    #[test]
    fn prop_outcome_and_pushed_bytes_partition_all_flag_combinations(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };

        let outcome = receipt.outcome();
        if already_present {
            prop_assert_eq!(outcome, TransferOutcome::AlreadyPresent);
            prop_assert_eq!(outcome.as_str(), "already_present");
            prop_assert!(!receipt.pushed_bytes());
        } else if replaced {
            prop_assert_eq!(outcome, TransferOutcome::Replaced);
            prop_assert_eq!(outcome.as_str(), "replaced");
            prop_assert!(receipt.pushed_bytes());
        } else {
            prop_assert_eq!(outcome, TransferOutcome::Copied);
            prop_assert_eq!(outcome.as_str(), "copied");
            prop_assert!(receipt.pushed_bytes());
        }

        prop_assert_eq!(
            receipt.pushed_bytes(),
            outcome != TransferOutcome::AlreadyPresent
        );
    }

    #[test]
    fn prop_is_renamed_tracks_exact_name_inequality(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        extra_suffix in ".+",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_seed).public();

        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let same_name = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert!(!same_name.is_renamed());

        let mut archived_dest = source_name.clone();
        archived_dest.push_str(&extra_suffix);
        let renamed = TransferReceipt {
            hash,
            source_name,
            dest_name: archived_dest,
            dest,
            already_present,
            replaced,
        };
        prop_assert!(renamed.is_renamed());
    }

    #[test]
    fn prop_receipt_clone_eq_field_sensitivity_and_debug(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
        flip_idx in 0usize..32usize,
    ) {
        let base = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };
        let cloned = base.clone();
        prop_assert_eq!(&base, &cloned);

        let mut diff_hash_bytes = hash_bytes;
        diff_hash_bytes[flip_idx] ^= 0x01;
        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(diff_hash_bytes),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_hash);

        let mut diff_dest_seed = dest_seed;
        diff_dest_seed[flip_idx] ^= 0x01;
        let diff_dest = TransferReceipt {
            dest: SecretKey::from_bytes(&diff_dest_seed).public(),
            ..base.clone()
        };
        if diff_dest.dest != base.dest {
            prop_assert_ne!(&base, &diff_dest);
        }

        let toggled_present = TransferReceipt {
            already_present: !already_present,
            ..base.clone()
        };
        prop_assert_ne!(&base, &toggled_present);

        let toggled_replaced = TransferReceipt {
            replaced: !replaced,
            ..base.clone()
        };
        prop_assert_ne!(&base, &toggled_replaced);

        let dbg_text = format!("{base:?}");
        prop_assert!(dbg_text.contains("TransferReceipt"));
        prop_assert!(dbg_text.contains(&format!("{source_name:?}")));
        prop_assert!(dbg_text.contains(&format!("{dest_name:?}")));
    }

    #[test]
    fn prop_transfer_outcome_labels_and_hash_set_invariants(
        outcomes in prop::collection::vec(outcome_strategy(), 0..32),
    ) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let mut label_set = HashSet::new();
        let mut variant_set = HashSet::new();
        for variant in all {
            let label = variant.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(label_set.insert(label));
            prop_assert!(variant_set.insert(variant));
        }
        prop_assert_eq!(label_set.len(), 3);
        prop_assert_eq!(variant_set.len(), 3);

        let sampled: HashSet<TransferOutcome> = outcomes.iter().copied().collect();
        prop_assert!(sampled.len() <= 3);
        for item in &outcomes {
            prop_assert!(sampled.contains(item));
            prop_assert!(label_set.contains(item.as_str()));
        }
    }

    #[test]
    fn prop_payload_and_boundary_hashes_preserve_receipt_invariants(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        dest_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9._/-]{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let hashes = [
            Hash::new(&payload),
            Hash::from_bytes([0u8; 32]),
            Hash::from_bytes([0xFFu8; 32]),
        ];
        let expected_outcome = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        for hash in hashes {
            let receipt = TransferReceipt {
                hash,
                source_name: name.clone(),
                dest_name: name.clone(),
                dest,
                already_present,
                replaced,
            };
            prop_assert_eq!(receipt.hash, hash);
            prop_assert_eq!(receipt.outcome(), expected_outcome);
            prop_assert_eq!(receipt.pushed_bytes(), !already_present);
            prop_assert!(!receipt.is_renamed());
        }
    }
}

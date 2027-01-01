//! Property-based tests auditing `id_sync::transfer` (`TransferOutcome` and
//! `TransferReceipt` classification precedence, metric-label bijection,
//! hash/equality consistency, rename detection, and field-mutation sensitivity).
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-01T10:39:24Z`
//! - Timestamp (America/Chicago): `2027-01-01T04:39:24-06:00`
//! - Seed: `9886ae47f7a7fb30` (Rank `#1`, `pkgs/id/crates/id-sync/src/transfer.rs`)
//! - Refs: `#5345`, `#4975`, `#4406`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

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

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from(" ")),
        Just(String::from("doc.txt")),
        Just(String::from("DOC.TXT")),
        Just(String::from("doc.txt.archive.1700000000")),
        Just(String::from("nested/path/file.bin")),
        "\\PC{0,48}",
    ]
}

fn hash_outcome(outcome: TransferOutcome) -> u64 {
    let mut hasher = DefaultHasher::new();
    outcome.hash(&mut hasher);
    hasher.finish()
}

proptest! {
    #[test]
    fn transfer_outcome_as_str_is_bijective_and_hash_consistent(
        a in outcome_strategy(),
        b in outcome_strategy(),
    ) {
        let label_a = a.as_str();
        let label_b = b.as_str();

        prop_assert!(!label_a.is_empty());
        prop_assert!(label_a.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'));
        prop_assert_eq!(a == b, label_a == label_b);

        if a == b {
            prop_assert_eq!(hash_outcome(a), hash_outcome(b));
        }

        let dbg = format!("{a:?}");
        prop_assert!(!dbg.is_empty());
    }

    #[test]
    fn receipt_outcome_precedence_and_pushed_bytes_partition(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let receipt = TransferReceipt {
            hash,
            source_name,
            dest_name,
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

        let outcome = receipt.outcome();
        prop_assert_eq!(outcome, expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            !matches!(outcome, TransferOutcome::AlreadyPresent)
        );
        prop_assert_eq!(receipt.clone(), receipt);
    }

    #[test]
    fn receipt_is_renamed_is_exact_symmetric_and_flag_invariant(
        source_name in name_strategy(),
        dest_name in name_strategy(),
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();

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
            already_present: !already_present,
            replaced: !replaced,
        };
        let reflexive = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!reflexive.is_renamed());
    }

    #[test]
    fn receipt_equality_detects_every_field_mutation(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        prop_assume!(hash_a != hash_b);
        let ep_a = SecretKey::from_bytes(&dest_a).public();
        let ep_b = SecretKey::from_bytes(&dest_b).public();
        prop_assume!(ep_a != ep_b);

        let base = TransferReceipt {
            hash: Hash::from_bytes(hash_a),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: ep_a,
            already_present,
            replaced,
        };

        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(hash_b),
            ..base.clone()
        };
        let diff_dest = TransferReceipt {
            dest: ep_b,
            ..base.clone()
        };
        let diff_source = TransferReceipt {
            source_name: format!("{source_name}_alt"),
            ..base.clone()
        };
        let diff_dest_name = TransferReceipt {
            dest_name: format!("{dest_name}_alt"),
            ..base.clone()
        };
        let diff_present = TransferReceipt {
            already_present: !already_present,
            ..base.clone()
        };
        let diff_replaced = TransferReceipt {
            replaced: !replaced,
            ..base.clone()
        };

        prop_assert_ne!(&base, &diff_hash);
        prop_assert_ne!(&base, &diff_dest);
        prop_assert_ne!(&base, &diff_source);
        prop_assert_ne!(&base, &diff_dest_name);
        prop_assert_ne!(&base, &diff_present);
        prop_assert_ne!(&base, &diff_replaced);
    }
}

#[test]
fn transfer_outcome_exhaustive_set_and_const_labels() {
    const COPIED_LABEL: &str = TransferOutcome::Copied.as_str();
    const PRESENT_LABEL: &str = TransferOutcome::AlreadyPresent.as_str();
    const REPLACED_LABEL: &str = TransferOutcome::Replaced.as_str();

    assert_eq!(COPIED_LABEL, "copied");
    assert_eq!(PRESENT_LABEL, "already_present");
    assert_eq!(REPLACED_LABEL, "replaced");

    let mut set = HashSet::new();
    assert!(set.insert(TransferOutcome::Copied));
    assert!(set.insert(TransferOutcome::AlreadyPresent));
    assert!(set.insert(TransferOutcome::Replaced));
    assert_eq!(set.len(), 3);
    assert!(!set.insert(TransferOutcome::Copied));
}

#[test]
fn transfer_receipt_boundary_hashes_and_archive_like_names() {
    let dest = SecretKey::from_bytes(&[0x5Au8; 32]).public();
    let zero_hash = Hash::from_bytes([0x00u8; 32]);
    let max_hash = Hash::from_bytes([0xFFu8; 32]);

    let zero_receipt = TransferReceipt {
        hash: zero_hash,
        source_name: String::new(),
        dest_name: String::new(),
        dest,
        already_present: false,
        replaced: false,
    };
    assert_eq!(zero_receipt.outcome(), TransferOutcome::Copied);
    assert!(zero_receipt.pushed_bytes());
    assert!(!zero_receipt.is_renamed());

    // Even if both booleans are set via public fields, AlreadyPresent takes precedence.
    let both_flags = TransferReceipt {
        hash: max_hash,
        source_name: String::from("doc.txt"),
        dest_name: String::from("doc.txt.archive.1700000000"),
        dest,
        already_present: true,
        replaced: true,
    };
    assert_eq!(both_flags.outcome(), TransferOutcome::AlreadyPresent);
    assert!(!both_flags.pushed_bytes());
    assert!(both_flags.is_renamed());
    assert_ne!(zero_receipt, both_flags);
}

//! Property-based tests auditing `id_sync::transfer` (`TransferOutcome` and
//! `TransferReceipt` classification, boolean-pair precedence, metric labels,
//! rename detection, and identity/equality invariants).
//!
//! Producer telemetry:
//! - Executing model: `Gemini` (generic runtime name)
//! - Timestamp: `2026-12-31T21:27:58Z` UTC / `2026-12-31T15:27:58-06:00` (`America/Chicago`)
//! - Seed: `42548efba940dc94` (Rank `#2`)
//! - Refs: `#5345`, `#4975`, `#4406`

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

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("doc.txt".to_string()),
        Just("DOC.TXT".to_string()),
        Just(" doc.txt ".to_string()),
        Just("dir/sub/file.bin".to_string()),
        ".{0,48}",
    ]
}

proptest! {
    #[test]
    fn transfer_receipt_outcome_precedence_and_pushed_bytes_consistency(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        key_bytes in any::<[u8; 32]>(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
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

        let outcome = receipt.outcome();
        prop_assert_eq!(outcome, expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            outcome != TransferOutcome::AlreadyPresent
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'_'));
        let receipt_debug = format!("{receipt:?}");
        prop_assert!(!receipt_debug.is_empty());
        prop_assert_eq!(receipt.clone(), receipt);
    }

    #[test]
    fn transfer_receipt_rename_detection_is_exact_and_symmetric(
        a in name_strategy(),
        b in name_strategy(),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let hash = Hash::new(b"rename-check");

        let forward = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: b.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let reverse = TransferReceipt {
            hash,
            source_name: b.clone(),
            dest_name: a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let reflexive = TransferReceipt {
            hash,
            source_name: a.clone(),
            dest_name: a.clone(),
            dest,
            already_present: false,
            replaced: false,
        };

        prop_assert!(!reflexive.is_renamed());
        prop_assert_eq!(forward.is_renamed(), reverse.is_renamed());
        prop_assert_eq!(forward.is_renamed(), a != b);
    }

    #[test]
    fn transfer_outcome_as_str_is_bijective_and_hash_consistent(
        o1 in outcome_strategy(),
        o2 in outcome_strategy(),
    ) {
        prop_assert_eq!(o1 == o2, o1.as_str() == o2.as_str());

        let mut set = HashSet::new();
        set.insert(o1);
        set.insert(o2);
        let expected_len = if o1 == o2 { 1 } else { 2 };
        prop_assert_eq!(set.len(), expected_len);
    }

    #[test]
    fn transfer_receipt_preserves_hash_and_endpoint_identity(
        p1 in prop::collection::vec(any::<u8>(), 0..=64),
        p2 in prop::collection::vec(any::<u8>(), 0..=64),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        name in name_strategy(),
    ) {
        let h1 = Hash::new(&p1);
        let h2 = Hash::new(&p2);
        let d1 = SecretKey::from_bytes(&k1).public();
        let d2 = SecretKey::from_bytes(&k2).public();

        let r1 = TransferReceipt {
            hash: h1,
            source_name: name.clone(),
            dest_name: name.clone(),
            dest: d1,
            already_present: false,
            replaced: false,
        };
        let r2 = TransferReceipt {
            hash: h2,
            source_name: name.clone(),
            dest_name: name,
            dest: d2,
            already_present: false,
            replaced: false,
        };

        prop_assert_eq!(r1 == r2, h1 == h2 && d1 == d2);
        prop_assert_eq!(r1.hash, h1);
        prop_assert_eq!(r1.dest, d1);
    }
}

#[test]
fn transfer_outcome_exhaustive_four_state_truth_table() {
    let dest = SecretKey::from_bytes(&[9_u8; 32]).public();
    let hash = Hash::new(b"truth-table");

    let cases = [
        (false, false, TransferOutcome::Copied, "copied", true),
        (false, true, TransferOutcome::Replaced, "replaced", true),
        (
            true,
            false,
            TransferOutcome::AlreadyPresent,
            "already_present",
            false,
        ),
        (
            true,
            true,
            TransferOutcome::AlreadyPresent,
            "already_present",
            false,
        ),
    ];

    let mut labels = HashSet::new();
    for (already_present, replaced, expected_outcome, expected_label, expected_pushed) in cases {
        let receipt = TransferReceipt {
            hash,
            source_name: "src.bin".to_owned(),
            dest_name: "dst.bin".to_owned(),
            dest,
            already_present,
            replaced,
        };
        assert_eq!(receipt.outcome(), expected_outcome);
        assert_eq!(receipt.outcome().as_str(), expected_label);
        assert_eq!(receipt.pushed_bytes(), expected_pushed);
        assert!(receipt.is_renamed());
        labels.insert(expected_label);
    }
    assert_eq!(labels.len(), 3);
}

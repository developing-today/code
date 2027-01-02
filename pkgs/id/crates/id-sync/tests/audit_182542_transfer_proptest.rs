//! Property-based and boundary audit tests for `id_sync::transfer`
//! (`TransferOutcome` and `TransferReceipt` public contract).
//!
//! Refs #5345, Refs #4975.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash as StdHash, Hasher};

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hash_from(bytes: [u8; 32]) -> Hash {
    Hash::from_bytes(bytes)
}

fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

fn hash_of_outcome(outcome: TransferOutcome) -> u64 {
    let mut hasher = DefaultHasher::new();
    outcome.hash(&mut hasher);
    hasher.finish()
}

fn make_receipt(
    hash: Hash,
    source_name: String,
    dest_name: String,
    dest: EndpointId,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash,
        source_name,
        dest_name,
        dest,
        already_present,
        replaced,
    }
}

proptest! {
    /// Every `(already_present, replaced)` state maps deterministically to a
    /// `TransferOutcome`, label, and `pushed_bytes()` value, including the
    /// contradictory `(true, true)` combination where `already_present`
    /// currently takes precedence over `replaced`.
    #[test]
    fn outcome_and_pushed_bytes_cover_full_boolean_truth_table(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            hash_from(hash_bytes),
            source_name,
            dest_name,
            endpoint_from(dest_bytes),
            already_present,
            replaced,
        );

        let expected_outcome = match (already_present, replaced) {
            (true, _) => TransferOutcome::AlreadyPresent,
            (false, true) => TransferOutcome::Replaced,
            (false, false) => TransferOutcome::Copied,
        };
        let expected_label = match expected_outcome {
            TransferOutcome::Copied => "copied",
            TransferOutcome::AlreadyPresent => "already_present",
            TransferOutcome::Replaced => "replaced",
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.outcome().as_str(), expected_label);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
    }

    /// `is_renamed()` is exact string inequality between `source_name` and
    /// `dest_name`: reflexive (false when equal), symmetric under swap, and
    /// independent of `hash`, `dest`, `already_present`, and `replaced`.
    #[test]
    fn is_renamed_is_exact_symmetric_and_field_independent(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        name_a in ".*",
        name_b in ".*",
        already_present_a in any::<bool>(),
        replaced_a in any::<bool>(),
        already_present_b in any::<bool>(),
        replaced_b in any::<bool>(),
    ) {
        let forward = make_receipt(
            hash_from(hash_a),
            name_a.clone(),
            name_b.clone(),
            endpoint_from(dest_a),
            already_present_a,
            replaced_a,
        );
        let swapped = make_receipt(
            hash_from(hash_b),
            name_b.clone(),
            name_a.clone(),
            endpoint_from(dest_b),
            already_present_b,
            replaced_b,
        );
        let reflexive = make_receipt(
            hash_from(hash_a),
            name_a.clone(),
            name_a.clone(),
            endpoint_from(dest_a),
            already_present_a,
            replaced_a,
        );

        prop_assert_eq!(forward.is_renamed(), name_a != name_b);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!reflexive.is_renamed());
    }

    /// Cloning a `TransferReceipt` preserves equality, method outputs, and
    /// `Debug` output; mutating any single field breaks `PartialEq`.
    #[test]
    fn clone_eq_and_single_field_mutation_sensitivity(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{0,32}",
        dest_name in "[a-zA-Z0-9._/-]{0,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = make_receipt(
            hash_from(hash_bytes),
            source_name,
            dest_name,
            endpoint_from(dest_bytes),
            already_present,
            replaced,
        );
        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
        prop_assert_eq!(format!("{cloned:?}"), format!("{receipt:?}"));

        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0x01;
        let diff_hash = TransferReceipt {
            hash: hash_from(flipped_hash),
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_hash, &receipt);

        let diff_source = TransferReceipt {
            source_name: format!("{}_x", receipt.source_name),
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_source, &receipt);

        let diff_dest_name = TransferReceipt {
            dest_name: format!("{}_y", receipt.dest_name),
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_dest_name, &receipt);

        let diff_present = TransferReceipt {
            already_present: !receipt.already_present,
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_present, &receipt);

        let diff_replaced = TransferReceipt {
            replaced: !receipt.replaced,
            ..receipt.clone()
        };
        prop_assert_ne!(&diff_replaced, &receipt);
    }

    /// `TransferOutcome::as_str()` is an injective lowercase snake_case label
    /// and `Hash` agrees with `Eq` across all variant pairs.
    #[test]
    fn outcome_as_str_is_injective_and_hash_consistent(
        a in outcome_strategy(),
        b in outcome_strategy(),
    ) {
        let la = a.as_str();
        let lb = b.as_str();

        prop_assert!(!la.is_empty());
        prop_assert!(!la.starts_with('_'));
        prop_assert!(!la.ends_with('_'));
        prop_assert!(la.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'));

        prop_assert_eq!(a == b, la == lb);
        if a == b {
            prop_assert_eq!(hash_of_outcome(a), hash_of_outcome(b));
        }
    }

    /// Archive-suffixed destination names (`<name>.archive.<unix-ts>`) and
    /// whitespace-padded names always report `is_renamed() == true`.
    #[test]
    fn archive_suffix_and_whitespace_padding_are_detected_as_renamed(
        base in "[a-zA-Z0-9_-]{1,24}",
        unix_ts in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
    ) {
        let archive_name = format!("{base}.archive.{unix_ts}");
        let archive_receipt = make_receipt(
            hash_from(hash_bytes),
            base.clone(),
            archive_name,
            endpoint_from(dest_bytes),
            false,
            true,
        );
        prop_assert!(archive_receipt.is_renamed());
        prop_assert_eq!(archive_receipt.outcome(), TransferOutcome::Replaced);
        prop_assert!(archive_receipt.pushed_bytes());

        let padded_receipt = make_receipt(
            hash_from(hash_bytes),
            base.clone(),
            format!("{base} "),
            endpoint_from(dest_bytes),
            false,
            false,
        );
        prop_assert!(padded_receipt.is_renamed());
        prop_assert_eq!(padded_receipt.outcome(), TransferOutcome::Copied);
    }
}

#[test]
fn all_three_outcomes_have_distinct_stable_labels_and_hash_set_entries() {
    let variants = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let outcome_set: HashSet<TransferOutcome> = variants.into_iter().collect();
    assert_eq!(outcome_set.len(), 3);

    let label_set: HashSet<&'static str> = variants.into_iter().map(TransferOutcome::as_str).collect();
    assert_eq!(label_set.len(), 3);
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

#[test]
fn boundary_hashes_case_sensitivity_and_contradictory_flag_precedence() {
    let zero_hash = hash_from([0_u8; 32]);
    let ff_hash = hash_from([0xFF_u8; 32]);
    let empty_content_hash = Hash::new(b"");
    let dest = endpoint_from([1_u8; 32]);

    assert_ne!(zero_hash, ff_hash);
    assert_ne!(empty_content_hash, zero_hash);

    // Case sensitivity: "Doc.txt" vs "doc.txt" is a rename.
    let case_diff = make_receipt(
        empty_content_hash,
        String::from("Doc.txt"),
        String::from("doc.txt"),
        dest,
        false,
        false,
    );
    assert!(case_diff.is_renamed());
    assert_eq!(case_diff.outcome(), TransferOutcome::Copied);
    assert!(case_diff.pushed_bytes());

    // Empty names on both sides are not renamed.
    let empty_names = make_receipt(
        zero_hash,
        String::new(),
        String::new(),
        dest,
        true,
        false,
    );
    assert!(!empty_names.is_renamed());
    assert_eq!(empty_names.outcome(), TransferOutcome::AlreadyPresent);
    assert!(!empty_names.pushed_bytes());

    // Contradictory flags (already_present=true, replaced=true):
    // pin current precedence where already_present dominates replaced.
    let contradictory = make_receipt(
        ff_hash,
        String::from("src/file.bin"),
        String::from("dst/file.bin"),
        dest,
        true,
        true,
    );
    assert!(contradictory.is_renamed());
    assert_eq!(contradictory.outcome(), TransferOutcome::AlreadyPresent);
    assert_eq!(contradictory.outcome().as_str(), "already_present");
    assert!(!contradictory.pushed_bytes());
}

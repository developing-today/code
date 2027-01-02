#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::transfer`
//! (run `110536`, `TransferReceipt` and `TransferOutcome` field-independence,
//! exact Unicode/archive naming semantics, and `Copy`/`Hash`/`Debug` invariants).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as StdHash, Hasher};

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

fn outcome_hash(outcome: TransferOutcome) -> u64 {
    let mut hasher = DefaultHasher::new();
    outcome.hash(&mut hasher);
    hasher.finish()
}

fn build_receipt(
    hash_bytes: [u8; 32],
    dest_key: [u8; 32],
    source_name: String,
    dest_name: String,
    already_present: bool,
    replaced: bool,
) -> TransferReceipt {
    TransferReceipt {
        hash: Hash::from_bytes(hash_bytes),
        source_name,
        dest_name,
        dest: SecretKey::from_bytes(&dest_key).public(),
        already_present,
        replaced,
    }
}

proptest! {
    #[test]
    fn receipt_outcome_is_invariant_under_name_hash_and_dest_changes(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        src_a in "[a-zA-Z0-9._/-]{0,24}",
        dst_a in "[a-zA-Z0-9._/-]{0,24}",
        src_b in "[a-zA-Z0-9._/-]{0,24}",
        dst_b in "[a-zA-Z0-9._/-]{0,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let first = build_receipt(hash_a, key_a, src_a, dst_a, already_present, replaced);
        let second = build_receipt(hash_b, key_b, src_b, dst_b, already_present, replaced);

        prop_assert_eq!(first.outcome(), second.outcome());
        prop_assert_eq!(first.pushed_bytes(), second.pushed_bytes());
        prop_assert_eq!(first.outcome().as_str(), second.outcome().as_str());
    }

    #[test]
    fn is_renamed_is_invariant_under_flag_and_hash_changes(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,24}",
        suffix in "[a-z0-9._-]{1,12}",
        present_a in any::<bool>(),
        present_b in any::<bool>(),
        replaced_a in any::<bool>(),
        replaced_b in any::<bool>(),
    ) {
        let same_a = build_receipt(
            hash_a,
            key_a,
            source_name.clone(),
            source_name.clone(),
            present_a,
            replaced_a,
        );
        let same_b = build_receipt(
            hash_b,
            key_b,
            source_name.clone(),
            source_name.clone(),
            present_b,
            replaced_b,
        );
        prop_assert!(!same_a.is_renamed());
        prop_assert!(!same_b.is_renamed());

        let renamed_dest = format!("{source_name}{suffix}");
        let diff_a = build_receipt(
            hash_a,
            key_a,
            source_name.clone(),
            renamed_dest.clone(),
            present_a,
            replaced_a,
        );
        let diff_b = build_receipt(
            hash_b,
            key_b,
            source_name,
            renamed_dest,
            present_b,
            replaced_b,
        );
        prop_assert!(diff_a.is_renamed());
        prop_assert!(diff_b.is_renamed());
    }

    #[test]
    fn unicode_and_archive_names_preserve_exact_rename_semantics(
        stem in "[a-z]{1,12}",
        unix_ts in any::<u64>(),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let archive_name = format!("{stem}.archive.{unix_ts}");
        let archived = build_receipt(
            [1_u8; 32],
            key_bytes,
            stem.clone(),
            archive_name,
            false,
            true,
        );
        prop_assert!(archived.is_renamed());
        prop_assert_eq!(archived.outcome(), TransferOutcome::Replaced);

        let upper = stem.to_ascii_uppercase();
        let case_diff = build_receipt([2_u8; 32], key_bytes, stem.clone(), upper, false, false);
        prop_assert!(case_diff.is_renamed());

        let accented = format!("{stem}\u{00e9}");
        let decomposed = format!("{stem}e\u{0301}");
        let unicode_diff =
            build_receipt([3_u8; 32], key_bytes, accented.clone(), decomposed, false, false);
        prop_assert!(unicode_diff.is_renamed());

        let unicode_same =
            build_receipt([3_u8; 32], key_bytes, accented.clone(), accented, true, false);
        prop_assert!(!unicode_same.is_renamed());
    }

    #[test]
    fn receipt_equality_is_sensitive_to_every_field(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,16}",
        dest_name in "[a-z0-9._-]{1,16}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let base = build_receipt(
            hash_bytes,
            key_bytes,
            source_name,
            dest_name,
            already_present,
            replaced,
        );

        let mut diff_hash = base.clone();
        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0x01;
        diff_hash.hash = Hash::from_bytes(flipped_hash);
        prop_assert_ne!(&base, &diff_hash);

        let mut diff_dest = base.clone();
        let mut flipped_key = key_bytes;
        flipped_key[0] ^= 0x01;
        diff_dest.dest = SecretKey::from_bytes(&flipped_key).public();
        prop_assert_ne!(&base, &diff_dest);

        let mut diff_src = base.clone();
        diff_src.source_name.push('x');
        prop_assert_ne!(&base, &diff_src);

        let mut diff_dst = base.clone();
        diff_dst.dest_name.push('y');
        prop_assert_ne!(&base, &diff_dst);

        let mut diff_present = base.clone();
        diff_present.already_present = !already_present;
        prop_assert_ne!(&base, &diff_present);

        let mut diff_replaced = base.clone();
        diff_replaced.replaced = !replaced;
        prop_assert_ne!(&base, &diff_replaced);
    }

    #[test]
    fn outcome_copy_hash_and_debug_labels_are_stable_and_distinct(
        a in arb_outcome(),
        b in arb_outcome(),
    ) {
        let copied_a = a;
        prop_assert_eq!(a, copied_a);
        prop_assert_eq!(outcome_hash(a), outcome_hash(copied_a));

        let dbg_a = format!("{a:?}");
        let dbg_b = format!("{b:?}");
        prop_assert!(!dbg_a.is_empty());
        prop_assert_eq!(a == b, dbg_a == dbg_b);
        if a == b {
            prop_assert_eq!(outcome_hash(a), outcome_hash(b));
        }
    }
}

//! Property-based tests for [`id_sync::fileops`] archive-name parsing and
//! blob-missing message classification (`Refs #29141`).
//!
//! Covers [`archive_tag_timestamp`] across both `{stem}.archive.{ts}` and
//! `.archive/{ts}/{tail}` shapes, u64 overflow/non-numeric lookalike rejection,
//! and [`is_blob_missing_message`] agreement with [`FileOpError::BlobMissing`].

use id_sync::fileops::{FileOpError, archive_tag_timestamp, is_blob_missing_message};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_stem() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn suffix_archive_shape_roundtrips_arbitrary_u64_timestamps(
        stem in arb_stem(),
        ts in any::<u64>(),
    ) {
        let tag = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&tag), Some(ts));
    }

    #[test]
    fn directory_archive_shape_roundtrips_arbitrary_u64_timestamps(
        tail in "[a-zA-Z0-9._/-]{1,32}",
        ts in any::<u64>(),
    ) {
        let tag = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&tag), Some(ts));
    }

    #[test]
    fn non_numeric_empty_or_overflowing_archive_lookalikes_return_none(
        stem in arb_stem(),
        alpha_suffix in "[a-zA-Z_-]{1,16}",
        overflow_delta in 1u128..=1_000_000u128,
        ts in any::<u64>(),
    ) {
        let overflow_ts = u128::from(u64::MAX) + overflow_delta;

        // Non-numeric suffix/segment lookalikes are ordinary user files.
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.{alpha_suffix}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{alpha_suffix}/{stem}")), None);

        // Overflowing decimal timestamps return None.
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.{overflow_ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{overflow_ts}/{stem}")), None);

        // Empty stem, empty suffix, empty timestamp, or empty tail return None.
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive//{stem}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}")), None);

        // Signed or whitespace-padded digits are rejected.
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.+{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.-{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/+{ts}/{stem}")), None);
    }

    #[test]
    fn blob_missing_error_always_triggers_is_blob_missing_message(
        hash_bytes in any::<[u8; 32]>(),
        prefix in "[a-zA-Z0-9 :_-]{0,24}",
        suffix in "[a-zA-Z0-9 :_-]{0,24}",
    ) {
        let err = FileOpError::BlobMissing(Hash::from_bytes(hash_bytes));
        prop_assert!(is_blob_missing_message(&err.to_string()));

        let wrapped_store = format!("{prefix}is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&wrapped_store));

        let wrapped_not_found = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&wrapped_not_found));

        let unrelated = FileOpError::EmptyName.to_string();
        prop_assert!(!is_blob_missing_message(&unrelated));
    }
}

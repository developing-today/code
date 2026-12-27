//! Property-based tests for `id_sync::fileops` canonical name validation,
//! archive tag timestamp classification, and blob-missing message detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fileops::{
    FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_relative_paths_pass_validation_and_are_not_archives(
        segments in prop::collection::vec("[a-zA-Z0-9_-]{1,12}", 1..=4),
    ) {
        let name = segments.join("/");
        prop_assert_eq!(archive_tag_timestamp(&name), None);
        prop_assert!(FileOps::validate_name(&name).is_ok());
    }

    #[test]
    fn archive_tag_shapes_extract_exact_timestamp_and_are_reserved(
        stem in "[a-zA-Z0-9_-]{1,16}",
        tail in "[a-zA-Z0-9_-]{1,16}",
        ts in any::<u64>(),
    ) {
        let suffix_form = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_form), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let dir_form = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&dir_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn overflowing_or_non_numeric_archive_lookalikes_remain_valid_user_files(
        stem in "[a-zA-Z0-9_-]{1,12}",
        extra in 1_u128..1_000_000_u128,
        alpha_suffix in "[a-z]{1,8}",
    ) {
        let overflow_ts = u128::from(u64::MAX) + extra;
        let overflow_name = format!("{stem}.archive.{overflow_ts}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_name), None);
        prop_assert!(FileOps::validate_name(&overflow_name).is_ok());

        let lookalike = format!("{stem}.archive.{alpha_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&lookalike), None);
        prop_assert!(FileOps::validate_name(&lookalike).is_ok());
    }

    #[test]
    fn invalid_names_empty_padded_rooted_traversal_and_drive_prefix_are_refused(
        seg in "[a-zA-Z0-9_-]{1,12}",
        spaces in "[ \t]{1,4}",
        drive in "[a-zA-Z]",
    ) {
        prop_assert!(matches!(FileOps::validate_name(""), Err(FileOpError::EmptyName)));
        prop_assert!(matches!(FileOps::validate_name(&spaces), Err(FileOpError::EmptyName)));

        let padded_left = format!("{spaces}{seg}");
        prop_assert!(matches!(FileOps::validate_name(&padded_left), Err(FileOpError::InvalidName(_))));

        let padded_right = format!("{seg}{spaces}");
        prop_assert!(matches!(FileOps::validate_name(&padded_right), Err(FileOpError::InvalidName(_))));

        let rooted = format!("/{seg}");
        prop_assert!(matches!(FileOps::validate_name(&rooted), Err(FileOpError::InvalidName(_))));

        let backslash = format!("\\{seg}");
        prop_assert!(matches!(FileOps::validate_name(&backslash), Err(FileOpError::InvalidName(_))));

        let drive_prefixed = format!("{drive}:{seg}");
        prop_assert!(matches!(FileOps::validate_name(&drive_prefixed), Err(FileOpError::InvalidName(_))));

        let traversal = format!("{seg}/../other");
        prop_assert!(matches!(FileOps::validate_name(&traversal), Err(FileOpError::InvalidName(_))));

        let empty_comp = format!("{seg}//other");
        prop_assert!(matches!(FileOps::validate_name(&empty_comp), Err(FileOpError::InvalidName(_))));

        let ctrl = format!("{seg}\x00x");
        prop_assert!(matches!(FileOps::validate_name(&ctrl), Err(FileOpError::InvalidName(_))));
    }

    #[test]
    fn is_blob_missing_message_matches_expected_substrings(
        prefix in "[a-zA-Z0-9 _-]{0,24}",
        suffix in "[a-zA-Z0-9 _-]{0,24}",
    ) {
        let m1 = format!("{prefix} is not present in the store {suffix}");
        prop_assert!(is_blob_missing_message(&m1));

        let m2 = format!("{prefix} blob not found {suffix}");
        prop_assert!(is_blob_missing_message(&m2));

        let plain = format!("{prefix} ok {suffix}");
        prop_assert!(!is_blob_missing_message(&plain));
    }
}

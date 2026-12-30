//! Property-based audit suite for `id_sync::fileops` (run 20261229-220500).
//!
//! Covers `FileOps::validate_name` canonical relative path invariants,
//! `archive_tag_timestamp` extraction and reservation symmetry, overflow and
//! non-numeric lookalike non-collision, path-traversal/control-char/whitespace
//! rejection, and `is_blob_missing_message` classification.

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_relative_paths_validate_and_have_no_archive_timestamp(
        segments in prop::collection::vec("[a-zA-Z0-9_-]{1,16}", 1..=5),
    ) {
        let name = segments.join("/");
        prop_assert_eq!(archive_tag_timestamp(&name), None);
        prop_assert!(FileOps::validate_name(&name).is_ok());
    }

    #[test]
    fn archive_suffix_and_directory_forms_extract_exact_timestamp_and_are_reserved(
        stem in "[a-zA-Z0-9_-]{1,16}",
        leaf in "[a-zA-Z0-9_-]{1,16}",
        ts in any::<u64>(),
    ) {
        let suffix_name = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_name), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let dir_name = format!(".archive/{ts}/{leaf}");
        prop_assert_eq!(archive_tag_timestamp(&dir_name), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&dir_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn overflowing_or_alpha_archive_lookalikes_are_not_reserved(
        stem in "[a-zA-Z0-9_-]{1,12}",
        extra in 1_u128..=1_000_000_u128,
        alpha in "[a-z]{1,10}",
    ) {
        let overflow_ts = u128::from(u64::MAX).saturating_add(extra);
        let overflow_name = format!("{stem}.archive.{overflow_ts}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_name), None);
        prop_assert!(FileOps::validate_name(&overflow_name).is_ok());

        let alpha_name = format!("{stem}.archive.{alpha}");
        prop_assert_eq!(archive_tag_timestamp(&alpha_name), None);
        prop_assert!(FileOps::validate_name(&alpha_name).is_ok());
    }

    #[test]
    fn unsafe_paths_whitespace_rooted_traversal_drive_and_control_chars_rejected(
        seg in "[a-zA-Z0-9_-]{1,12}",
        ws in "[ \t\r\n]{1,4}",
        drive in "[a-zA-Z]",
    ) {
        prop_assert!(matches!(FileOps::validate_name(""), Err(FileOpError::EmptyName)));
        prop_assert!(matches!(FileOps::validate_name(&ws), Err(FileOpError::EmptyName)));

        let left_ws = format!("{ws}{seg}");
        prop_assert!(matches!(FileOps::validate_name(&left_ws), Err(FileOpError::InvalidName(_))));

        let right_ws = format!("{seg}{ws}");
        prop_assert!(matches!(FileOps::validate_name(&right_ws), Err(FileOpError::InvalidName(_))));

        let rooted = format!("/{seg}");
        prop_assert!(matches!(FileOps::validate_name(&rooted), Err(FileOpError::InvalidName(_))));

        let backslash = format!("\\{seg}");
        prop_assert!(matches!(FileOps::validate_name(&backslash), Err(FileOpError::InvalidName(_))));

        let drive_prefix = format!("{drive}:{seg}");
        prop_assert!(matches!(FileOps::validate_name(&drive_prefix), Err(FileOpError::InvalidName(_))));

        let parent_dir = format!("{seg}/../escape");
        prop_assert!(matches!(FileOps::validate_name(&parent_dir), Err(FileOpError::InvalidName(_))));

        let double_slash = format!("{seg}//leaf");
        prop_assert!(matches!(FileOps::validate_name(&double_slash), Err(FileOpError::InvalidName(_))));

        let nul_embedded = format!("{seg}\x00tail");
        prop_assert!(matches!(FileOps::validate_name(&nul_embedded), Err(FileOpError::InvalidName(_))));
    }

    #[test]
    fn blob_missing_message_classifier_matches_expected_phrases(
        prefix in "[a-zA-Z0-9 :_-]{0,24}",
        suffix in "[a-zA-Z0-9 :_-]{0,24}",
        unrelated in "[a-zA-Z0-9_-]{0,32}".prop_filter(
            "must not contain blob-missing sentinel substrings",
            |s| !s.contains("is not present in the store") && !s.contains("blob not found"),
        ),
    ) {
        let m1 = format!("{prefix}is not present in the store{suffix}");
        let m2 = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&m1));
        prop_assert!(is_blob_missing_message(&m2));
        prop_assert!(!is_blob_missing_message(&unrelated));
    }
}

//! Property-based tests for `id_sync::fileops` name validation, archive
//! timestamp parsing, and blob-missing error classification.

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn valid_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9_-]{0,12}"
}

fn valid_relative_name() -> impl Strategy<Value = String> {
    prop::collection::vec(valid_segment(), 1..=4).prop_map(|parts| parts.join("/"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn archive_tag_timestamp_round_trips_for_valid_stems_and_full_u64_range(
        stem in valid_relative_name(),
        ts in prop_oneof![
            Just(0_u64),
            Just(1_u64),
            Just(u64::MAX - 1),
            Just(u64::MAX),
            any::<u64>(),
        ],
    ) {
        let tag = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&tag), Some(ts));
        let err = FileOps::validate_name(&tag);
        prop_assert!(
            matches!(err, Err(FileOpError::ReservedArchiveName(_))),
            "archive tag {tag:?} must be refused as ReservedArchiveName, got {err:?}",
        );
    }

    #[test]
    fn archive_tag_timestamp_rejects_non_numeric_empty_stem_and_u64_overflow(
        stem in valid_relative_name(),
        alpha in "[a-zA-Z][a-zA-Z0-9_-]{0,8}",
        extra_digit in "[0-9]",
    ) {
        // Non-numeric suffix stays a valid user file name.
        let lookalike = format!("{stem}.archive.{alpha}");
        prop_assert_eq!(archive_tag_timestamp(&lookalike), None);
        prop_assert!(FileOps::validate_name(&lookalike).is_ok());

        // Empty stem is not an archive tag.
        prop_assert_eq!(archive_tag_timestamp(".archive.123"), None);

        // Overflowing u64 (20+ digits above u64::MAX) is not an archive tag.
        let overflowing = format!("{stem}.archive.18446744073709551616{extra_digit}");
        prop_assert_eq!(archive_tag_timestamp(&overflowing), None);
        prop_assert!(FileOps::validate_name(&overflowing).is_ok());
    }

    #[test]
    fn validate_name_accepts_canonical_relative_paths(name in valid_relative_name()) {
        prop_assert!(FileOps::validate_name(&name).is_ok());
    }

    #[test]
    fn validate_name_rejects_whitespace_only_as_empty_name(
        spaces in "[ \t\r\n]{0,8}",
    ) {
        let err = FileOps::validate_name(&spaces);
        prop_assert!(matches!(err, Err(FileOpError::EmptyName)));
    }

    #[test]
    fn validate_name_rejects_padding_rooted_drive_and_traversal_paths(
        stem in valid_relative_name(),
        drive in "[a-zA-Z]",
    ) {
        let padded_left = format!(" {stem}");
        let padded_right = format!("{stem} ");
        let rooted_unix = format!("/{stem}");
        let rooted_win = format!("\\{stem}");
        let win_drive = format!("{drive}:{stem}");
        let double_slash = format!("{stem}//leaf");
        let trailing_slash = format!("{stem}/");
        let dot_seg = format!("{stem}/./leaf");
        let dotdot_seg = format!("{stem}/../leaf");

        for bad in [
            padded_left,
            padded_right,
            rooted_unix,
            rooted_win,
            win_drive,
            double_slash,
            trailing_slash,
            dot_seg,
            dotdot_seg,
        ] {
            let err = FileOps::validate_name(&bad);
            prop_assert!(
                matches!(err, Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}, got {err:?}",
            );
        }
    }

    #[test]
    fn blob_missing_message_classifier_matches_error_display(bytes in any::<[u8; 32]>()) {
        let hash = Hash::from_bytes(bytes);
        let msg = format!("{}", FileOpError::BlobMissing(hash));
        prop_assert!(is_blob_missing_message(&msg));
        prop_assert!(!is_blob_missing_message("permission denied"));
    }
}

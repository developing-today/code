//! Property-based tests for `id_sync::fileops` (`FileOps::validate_name`,
//! `archive_tag_timestamp`, writer/reader archive classification agreement,
//! and `is_blob_missing_message`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}".prop_filter("avoid literal archive suffix", |s| !s.contains(".archive."))
}

fn arb_safe_path() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_safe_segment(), 1..=5).prop_map(|parts| parts.join("/"))
}

proptest! {
    #[test]
    fn validate_name_accepts_safe_relative_paths(path in arb_safe_path()) {
        prop_assert!(FileOps::validate_name(&path).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&path), None);
    }

    #[test]
    fn validate_name_rejects_whitespace_only_as_empty(ws in "[ \t\n\r]{0,16}") {
        prop_assert!(matches!(
            FileOps::validate_name(&ws),
            Err(FileOpError::EmptyName)
        ));
    }

    #[test]
    fn validate_name_rejects_padding_roots_drives_empty_components_and_traversal(
        path in arb_safe_path(),
        drive in "[a-zA-Z]",
    ) {
        // format! results are hoisted: format_args cannot capture variables
        // when the format string is expanded from the prop_assert! macro.
        let leading_space = format!(" {path}");
        let trailing_space = format!("{path} ");
        let rooted_slash = format!("/{path}");
        let rooted_backslash = format!("\\{path}");
        let drive_prefixed = format!("{drive}:{path}");
        let trailing_slash = format!("{path}/");
        let double_slash = format!("{path}//{path}");
        let dot_component = format!("{path}/./x");
        let parent_component = format!("{path}/../x");
        let control_char = format!("{path}\0x");
        // Leading/trailing whitespace
        prop_assert!(matches!(
            FileOps::validate_name(&leading_space),
            Err(FileOpError::InvalidName(_))
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&trailing_space),
            Err(FileOpError::InvalidName(_))
        ));
        // Rooted paths
        prop_assert!(matches!(
            FileOps::validate_name(&rooted_slash),
            Err(FileOpError::InvalidName(_))
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&rooted_backslash),
            Err(FileOpError::InvalidName(_))
        ));
        // Windows drive prefix
        prop_assert!(matches!(
            FileOps::validate_name(&drive_prefixed),
            Err(FileOpError::InvalidName(_))
        ));
        // Trailing slash / empty component
        prop_assert!(matches!(
            FileOps::validate_name(&trailing_slash),
            Err(FileOpError::InvalidName(_))
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&double_slash),
            Err(FileOpError::InvalidName(_))
        ));
        // Dot and parent traversal components
        prop_assert!(matches!(
            FileOps::validate_name(&dot_component),
            Err(FileOpError::InvalidName(_))
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&parent_component),
            Err(FileOpError::InvalidName(_))
        ));
        // Control characters
        prop_assert!(matches!(
            FileOps::validate_name(&control_char),
            Err(FileOpError::InvalidName(_))
        ));
    }

    #[test]
    fn archive_tag_timestamp_roundtrips_and_agrees_with_validate_name(
        stem in arb_safe_path(),
        ts in any::<u64>(),
    ) {
        let suffix_form = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_form), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let dir_form = format!(".archive/{ts}/{stem}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&dir_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn archive_tag_timestamp_rejects_non_numeric_and_missing_parts(
        stem in arb_safe_segment(),
        bad_ts in "[a-zA-Z_-]{1,12}",
    ) {
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.{bad_ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{bad_ts}/{stem}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.123")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/123/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive//{stem}")), None);
    }

    #[test]
    fn is_blob_missing_message_matches_blob_missing_error_and_phrases(
        hash_bytes in any::<[u8; 32]>(),
        prefix in "[a-zA-Z0-9 :_-]{0,32}",
        suffix in "[a-zA-Z0-9 :_-]{0,32}",
    ) {
        let err = FileOpError::BlobMissing(Hash::from_bytes(hash_bytes));
        prop_assert!(is_blob_missing_message(&err.to_string()));

        let missing_phrase = format!("{prefix}is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&missing_phrase));
        let not_found_phrase = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&not_found_phrase));

        let unrelated = format!("{prefix}permission denied{suffix}");
        prop_assert!(!is_blob_missing_message(&unrelated));
    }
}

#[test]
fn archive_tag_timestamp_handles_u64_boundaries_and_overflow() {
    assert_eq!(archive_tag_timestamp("doc.archive.0"), Some(0));
    assert_eq!(
        archive_tag_timestamp(&format!("doc.archive.{}", u64::MAX)),
        Some(u64::MAX)
    );
    assert_eq!(
        archive_tag_timestamp(&format!(".archive/{}/doc", u64::MAX)),
        Some(u64::MAX)
    );
    // u64::MAX + 1 = 18446744073709551616 must return None without panicking.
    assert_eq!(
        archive_tag_timestamp("doc.archive.18446744073709551616"),
        None
    );
    assert_eq!(
        archive_tag_timestamp(".archive/18446744073709551616/doc"),
        None
    );
}

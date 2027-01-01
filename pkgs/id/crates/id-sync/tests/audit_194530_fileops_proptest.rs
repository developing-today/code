//! Property-based tests for `id_sync::fileops` pure contract helpers
//! (Refs #11790, Refs #13291, Refs #4767).
//!
//! Covers `archive_tag_timestamp`, `FileOps::validate_name`, `FileOpError`
//! classification, and `is_blob_missing_message`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use proptest::prelude::*;

fn safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn safe_relative_name() -> impl Strategy<Value = String> {
    prop::collection::vec(safe_segment(), 1..4)
        .prop_filter("avoid windows drive prefix", |parts| {
            parts
                .first()
                .is_none_or(|first| !first.contains(':'))
        })
        .prop_map(|parts| parts.join("/"))
}

proptest! {
    #[test]
    fn prop_archive_tag_timestamp_suffix_roundtrip_and_padding(
        stem in safe_relative_name(),
        ts in any::<u64>(),
        zeros in 0usize..5,
    ) {
        let padding: String = std::iter::repeat_n('0', zeros).collect();
        let name = format!("{stem}.archive.{padding}{ts}");
        prop_assert_eq!(archive_tag_timestamp(&name), Some(ts));
    }

    #[test]
    fn prop_archive_tag_timestamp_dir_form_roundtrip(
        ts in any::<u64>(),
        zeros in 0usize..4,
        tail in safe_relative_name(),
    ) {
        let padding: String = std::iter::repeat_n('0', zeros).collect();
        let name = format!(".archive/{padding}{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&name), Some(ts));
    }

    #[test]
    fn prop_archive_tag_timestamp_rejects_overflow_and_non_digits(
        stem in safe_segment(),
        offset in 1u128..10_000u128,
        tail in safe_segment(),
    ) {
        let overflow = u128::from(u64::MAX).saturating_add(offset);
        let suffix_name = format!("{stem}.archive.{overflow}");
        let dir_name = format!(".archive/{overflow}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_name), None);
        prop_assert_eq!(archive_tag_timestamp(&dir_name), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{offset}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.+{offset}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.notes")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{offset}/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive//{tail}")), None);
    }

    #[test]
    fn prop_validate_name_accepts_safe_relative_paths(
        name in safe_relative_name(),
    ) {
        prop_assert!(FileOps::validate_name(&name).is_ok());
    }

    #[test]
    fn prop_validate_name_reserves_archive_names_and_allows_overflow(
        stem in safe_segment(),
        ts in any::<u64>(),
        offset in 1u128..10_000u128,
        tail in safe_segment(),
    ) {
        let suffix_reserved = format!("{stem}.archive.{ts}");
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_reserved),
            Err(FileOpError::ReservedArchiveName(found)) if found == suffix_reserved
        ));

        let dir_reserved = format!(".archive/{ts}/{tail}");
        prop_assert!(matches!(
            FileOps::validate_name(&dir_reserved),
            Err(FileOpError::ReservedArchiveName(found)) if found == dir_reserved
        ));

        let overflow = u128::from(u64::MAX).saturating_add(offset);
        let overflow_user_file = format!("{stem}.archive.{overflow}");
        prop_assert!(FileOps::validate_name(&overflow_user_file).is_ok());
    }

    #[test]
    fn prop_validate_name_rejects_padding_roots_traversal_and_drive_prefixes(
        seg in safe_segment(),
        drive in prop_oneof![Just('C'), Just('c'), Just('D'), Just('Z')],
    ) {
        let leading_space = format!(" {seg}");
        let trailing_space = format!("{seg} ");
        let rooted_slash = format!("/{seg}");
        let rooted_backslash = format!("\\{seg}");
        let dot_parent = format!("{seg}/..");
        let dot_self = format!("./{seg}");
        let empty_comp = format!("{seg}//{seg}");
        let drive_prefix = format!("{drive}:/{seg}");
        let control_char = format!("{seg}\0");

        for bad in [
            leading_space,
            trailing_space,
            rooted_slash,
            rooted_backslash,
            dot_parent,
            dot_self,
            empty_comp,
            drive_prefix,
            control_char,
        ] {
            prop_assert!(matches!(
                FileOps::validate_name(&bad),
                Err(FileOpError::InvalidName(_))
            ));
        }
    }

    #[test]
    fn prop_is_blob_missing_message_matches_expected_substrings(
        prefix in "[a-z0-9 ]{0,12}",
        suffix in "[a-z0-9 ]{0,12}",
        use_first in prop::bool::ANY,
    ) {
        let phrase = if use_first {
            "is not present in the store"
        } else {
            "blob not found"
        };
        let msg = format!("{prefix}{phrase}{suffix}");
        prop_assert!(is_blob_missing_message(&msg));

        let unrelated = format!("{prefix}ok{suffix}");
        if !unrelated.contains("is not present in the store")
            && !unrelated.contains("blob not found")
        {
            prop_assert!(!is_blob_missing_message(&unrelated));
        }
    }
}

#[test]
fn validate_name_rejects_empty_and_whitespace_only() {
    for empty in ["", "   ", "\t\n"] {
        assert!(matches!(
            FileOps::validate_name(empty),
            Err(FileOpError::EmptyName)
        ));
    }
}

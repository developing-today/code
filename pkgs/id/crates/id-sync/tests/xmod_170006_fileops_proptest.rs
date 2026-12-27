//! Property-based tests for `id_sync::fileops`.
//!
//! Exercises `archive_tag_timestamp` parsing for dot-suffix and directory-form
//! archive tags (including `u64::MAX` boundaries, overflow, and non-numeric
//! lookalikes), `FileOps::validate_name` canonical-name and path-traversal
//! invariants, writer/reader agreement on reserved archive names, and
//! `is_blob_missing_message` classification.

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use proptest::prelude::*;

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn arb_safe_rel_path() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_safe_segment(), 1..=4).prop_map(|parts| parts.join("/"))
}

proptest! {
    #[test]
    fn archive_tag_timestamp_parses_suffix_and_dir_forms_and_rejects_overflow(
        stem in arb_safe_rel_path(),
        ts in any::<u64>(),
        non_digit_suffix in "[a-z][a-z0-9_-]{0,10}",
        overflow_extra in 0_u64..=10_000_u64,
    ) {
        let dot_form = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&dot_form), Some(ts));

        let dir_form = format!(".archive/{ts}/{stem}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));

        // Non-numeric lookalikes are not archive tags.
        let non_numeric_dot = format!("{stem}.archive.{non_digit_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&non_numeric_dot), None);

        let non_numeric_dir = format!(".archive/{non_digit_suffix}/{stem}");
        prop_assert_eq!(archive_tag_timestamp(&non_numeric_dir), None);

        // Overflowing u64 (> u64::MAX) is not an archive tag.
        let overflow_ts = u128::from(u64::MAX)
            .saturating_add(1)
            .saturating_add(u128::from(overflow_extra));
        let overflow_dot = format!("{stem}.archive.{overflow_ts}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_dot), None);

        let overflow_dir = format!(".archive/{overflow_ts}/{stem}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_dir), None);

        // Empty stem / empty tail / signed prefix are rejected.
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.+{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{stem}.archive.-{ts}")), None);
    }

    #[test]
    fn validate_name_accepts_safe_paths_and_non_archive_lookalikes(
        path in arb_safe_rel_path(),
        non_digit_suffix in "[a-z][a-z0-9_-]{0,10}",
        overflow_extra in 0_u64..=10_000_u64,
    ) {
        prop_assert!(FileOps::validate_name(&path).is_ok());

        let lookalike = format!("{path}.archive.{non_digit_suffix}");
        prop_assert!(FileOps::validate_name(&lookalike).is_ok());

        let overflow_ts = u128::from(u64::MAX)
            .saturating_add(1)
            .saturating_add(u128::from(overflow_extra));
        let overflow_lookalike = format!("{path}.archive.{overflow_ts}");
        prop_assert!(FileOps::validate_name(&overflow_lookalike).is_ok());
    }

    #[test]
    fn validate_name_reserves_exact_archive_tag_namespace(
        stem in arb_safe_rel_path(),
        ts in any::<u64>(),
    ) {
        let dot_form = format!("{stem}.archive.{ts}");
        prop_assert!(archive_tag_timestamp(&dot_form).is_some());
        prop_assert!(matches!(
            FileOps::validate_name(&dot_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let dir_form = format!(".archive/{ts}/{stem}");
        prop_assert!(archive_tag_timestamp(&dir_form).is_some());
        prop_assert!(matches!(
            FileOps::validate_name(&dir_form),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn validate_name_rejects_empty_whitespace_traversal_rooted_drive_and_control(
        path in arb_safe_rel_path(),
        ws in "[ \t\n\r]{0,6}",
        pad in prop_oneof![Just(" "), Just("\t")],
        drive in prop_oneof![Just('C'), Just('d'), Just('Z')],
        ctrl in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\x1f'), Just('\x7f')],
        traversal in prop_oneof![Just("."), Just("..")],
    ) {
        prop_assert!(matches!(FileOps::validate_name(&ws), Err(FileOpError::EmptyName)));

        // Leading or trailing padding refused (never silently trimmed).
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}{}", pad, path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}{}", path, pad)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");

        // Rooted paths and Windows drive prefixes refused.
        prop_assert!(matches!(
            FileOps::validate_name(&format!("/{}", path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("\\{}", path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}:{}", drive, path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");

        // Empty components and dot traversal components refused.
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}/", path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}//{}", path, path)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}/{}/tail", path, traversal)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");

        // Control characters refused.
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{}{}x", path, ctrl)),
            Err(FileOpError::InvalidName(_))
        ), "expected InvalidName");
    }

    #[test]
    fn is_blob_missing_message_matches_exact_substrings(
        prefix in "[a-z0-9 :_-]{0,20}",
        suffix in "[a-z0-9 :_-]{0,20}",
        unrelated in "[a-z0-9_-]{0,24}",
    ) {
        let msg_a = format!("{prefix}is not present in the store{suffix}");
        let msg_b = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&msg_a));
        prop_assert!(is_blob_missing_message(&msg_b));

        // Unrelated messages without either marker return false.
        if !unrelated.contains("is not present in the store") && !unrelated.contains("blob not found") {
            prop_assert!(!is_blob_missing_message(&unrelated));
        }

        // Non-BlobMissing FileOpError display strings are never misclassified.
        prop_assert!(!is_blob_missing_message(&FileOpError::EmptyName.to_string()));
        prop_assert!(!is_blob_missing_message(&FileOpError::SameName.to_string()));
    }
}

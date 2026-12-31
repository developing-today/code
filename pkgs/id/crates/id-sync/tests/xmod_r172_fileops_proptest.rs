//! Property-based tests for `id_sync::fileops` pure validation and archive
//! classification contracts (Run 172 audit, Refs #4406, #4574, #13291).
//!
//! Covers `archive_tag_timestamp` suffix and `.archive/{ts}/{tail}` directory
//! parsing, `u64`-overflow lookalike preservation, `FileOps::validate_name`
//! canonical relative-path rules, reserved archive namespace rejection, and
//! `is_blob_missing_message` matching.

use id_sync::fileops::{
    CopyOutcome, DeleteOutcome, FileOpError, FileOps, RenameOutcome, archive_tag_timestamp,
    is_blob_missing_message,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_archive_tag_timestamp_roundtrips_suffix_and_directory_forms(
        stem in safe_segment(),
        tail in safe_segment(),
        ts in any::<u64>(),
    ) {
        let suffix_form = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_form), Some(ts));

        let dir_form = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));
    }

    #[test]
    fn prop_archive_tag_timestamp_rejects_overflow_non_digits_and_empty_parts(
        stem in safe_segment(),
        alpha_suffix in "[a-zA-Z]{1,10}",
        overflow_delta in 1u128..1_000_000u128,
        ts in any::<u64>(),
    ) {
        // Non-numeric suffix is a regular file lookalike, not an archive.
        let lookalike = format!("{stem}.archive.{alpha_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&lookalike), None);

        // Overflowing u64 digit string is also a regular file, never an archive (#13291).
        let huge = u128::from(u64::MAX) + overflow_delta;
        let overflow_suffix = format!("{stem}.archive.{huge}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_suffix), None);
        let overflow_dir = format!(".archive/{huge}/{stem}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_dir), None);

        // Empty stem or empty tail must be rejected.
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive//{stem}")), None);
    }

    #[test]
    fn prop_validate_name_accepts_canonical_relative_paths(
        segments in prop::collection::vec(safe_segment(), 1..=4),
    ) {
        let path = segments.join("/");
        prop_assert!(FileOps::validate_name(&path).is_ok());
    }

    #[test]
    fn prop_validate_name_rejects_empty_whitespace_padding_and_control_chars(
        spaces in "[ \t\n\r]{0,6}",
        seg in safe_segment(),
        ctrl in prop_oneof![Just('\0'), Just('\n'), Just('\r'), Just('\t'), Just('\x1f')],
    ) {
        prop_assert!(matches!(
            FileOps::validate_name(&spaces),
            Err(FileOpError::EmptyName)
        ));

        let padded_left = format!(" {seg}");
        prop_assert!(matches!(
            FileOps::validate_name(&padded_left),
            Err(FileOpError::InvalidName(_))
        ));

        let padded_right = format!("{seg} ");
        prop_assert!(matches!(
            FileOps::validate_name(&padded_right),
            Err(FileOpError::InvalidName(_))
        ));

        let with_ctrl = format!("{seg}{ctrl}x");
        prop_assert!(matches!(
            FileOps::validate_name(&with_ctrl),
            Err(FileOpError::InvalidName(_))
        ));
    }

    #[test]
    fn prop_validate_name_rejects_rooted_drive_prefix_and_traversal_components(
        seg_a in safe_segment(),
        seg_b in safe_segment(),
        drive in prop_oneof![Just('C'), Just('d'), Just('Z')],
    ) {
        let cases = [
            format!("/{seg_a}"),
            format!("\\{seg_a}"),
            format!("{drive}:{seg_a}"),
            format!("{drive}:/{seg_a}"),
            format!("{seg_a}//{seg_b}"),
            format!("{seg_a}/"),
            format!("{seg_a}\\"),
            format!("./{seg_a}"),
            format!("../{seg_a}"),
            format!("{seg_a}/../{seg_b}"),
            format!("{seg_a}/."),
        ];
        for bad in &cases {
            prop_assert!(
                matches!(FileOps::validate_name(bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    #[test]
    fn prop_validate_name_reserves_archive_namespace_but_allows_lookalikes(
        stem in safe_segment(),
        tail in safe_segment(),
        ts in any::<u64>(),
        overflow_delta in 1u128..10_000u128,
    ) {
        let reserved_suffix = format!("{stem}.archive.{ts}");
        prop_assert!(matches!(
            FileOps::validate_name(&reserved_suffix),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let reserved_dir = format!(".archive/{ts}/{tail}");
        prop_assert!(matches!(
            FileOps::validate_name(&reserved_dir),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Non-numeric and u64-overflowing lookalikes remain valid user files.
        let alpha_lookalike = format!("{stem}.archive.notes");
        prop_assert!(FileOps::validate_name(&alpha_lookalike).is_ok());

        let huge = u128::from(u64::MAX) + overflow_delta;
        let overflow_lookalike = format!("{stem}.archive.{huge}");
        prop_assert!(FileOps::validate_name(&overflow_lookalike).is_ok());
    }

    #[test]
    fn prop_is_blob_missing_message_matches_both_markers_and_rejects_others(
        prefix in "[a-z0-9 :_-]{0,16}",
        suffix in "[a-z0-9 :_-]{0,16}",
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let m1 = format!("{prefix}is not present in the store{suffix}");
        let m2 = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&m1));
        prop_assert!(is_blob_missing_message(&m2));

        let hash = Hash::new(&payload);
        let err_msg = FileOpError::BlobMissing(hash).to_string();
        prop_assert!(is_blob_missing_message(&err_msg));

        let benign = format!("ok:{prefix}:{suffix}");
        prop_assert!(!is_blob_missing_message(&benign));
    }
}

#[test]
fn fileop_outcomes_and_error_display_contracts() {
    let hash = Hash::new(b"run172-fileops");
    let r = RenameOutcome {
        hash,
        archived_original: Some("a.archive.1".to_owned()),
        archived_replaced: None,
    };
    assert_eq!(r.clone(), r);

    let c = CopyOutcome {
        hash,
        archived_replaced: Some("b.archive.2".to_owned()),
    };
    assert_eq!(c.clone(), c);

    let d = DeleteOutcome {
        existed: true,
        archives_removed: 2,
        metadata_removed: 4,
    };
    assert_eq!(d.clone(), d);

    assert_eq!(FileOpError::EmptyName.to_string(), "name cannot be empty");
    assert_eq!(
        FileOpError::SameName.to_string(),
        "new name must differ from the current name"
    );
    assert!(
        FileOpError::NotFound("x".to_owned())
            .to_string()
            .contains("file not found")
    );
}

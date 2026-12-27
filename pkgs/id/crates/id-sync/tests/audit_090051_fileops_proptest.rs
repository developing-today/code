//! Property-based tests for `id_sync::fileops` canonical name validation,
//! reserved archive namespace classification, timestamp parsing, and error predicates.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use proptest::prelude::*;

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

proptest! {
    /// Clean multi-segment relative paths without archive suffixes always pass
    /// `FileOps::validate_name` and return `None` from `archive_tag_timestamp`.
    #[test]
    fn clean_relative_paths_validate_and_are_not_archives(
        segments in prop::collection::vec(arb_safe_segment(), 1..=4),
    ) {
        let name = segments.join("/");
        prop_assert!(FileOps::validate_name(&name).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&name), None);
    }

    /// Both archive shapes (`{stem}.archive.{ts}` and `.archive/{ts}/{tail}`)
    /// parse back their exact `u64` timestamp and are refused as
    /// `FileOpError::ReservedArchiveName`.
    #[test]
    fn archive_shapes_round_trip_timestamp_and_are_reserved(
        stem in arb_safe_segment(),
        tail in arb_safe_segment(),
        ts in prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()],
    ) {
        let flat = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&flat), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&flat),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let dir = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&dir),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    /// Non-numeric or u64-overflowing `.archive.` suffixes are not classified
    /// as system archives and remain valid user filenames.
    #[test]
    fn non_numeric_or_overflowing_archive_lookalikes_remain_valid(
        stem in arb_safe_segment(),
        alpha_suffix in "[a-z]{1,12}",
        extra_digit in 0_u8..=9,
    ) {
        let non_numeric = format!("{stem}.archive.{alpha_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&non_numeric), None);
        prop_assert!(FileOps::validate_name(&non_numeric).is_ok());

        // 21 digits always overflows u64::MAX (20 digits: 18446744073709551615).
        let overflowing = format!("{stem}.archive.99999999999999999999{extra_digit}");
        prop_assert_eq!(archive_tag_timestamp(&overflowing), None);
        prop_assert!(FileOps::validate_name(&overflowing).is_ok());
    }

    /// Whitespace-only strings fail with `EmptyName`; padded, rooted,
    /// traversal, empty-segment, control-char, and Windows drive-prefixed
    /// paths fail with `InvalidName`.
    #[test]
    fn unsafe_and_padded_paths_are_rejected(
        seg in arb_safe_segment(),
        ws_len in 0_usize..=8,
        drive in prop::sample::select(vec!['a', 'c', 'z', 'A', 'C', 'Z']),
        ctrl in 0_u8..=0x1F_u8,
    ) {
        let blank = " ".repeat(ws_len);
        prop_assert!(matches!(
            FileOps::validate_name(&blank),
            Err(FileOpError::EmptyName)
        ));

        let padded_left = format!(" {seg}");
        let padded_right = format!("{seg} ");
        let rooted_slash = format!("/{seg}");
        let rooted_backslash = format!("\\{seg}");
        let drive_prefix = format!("{drive}:{seg}");
        let dotdot = format!("{seg}/../{seg}");
        let dot = format!("{seg}/./{seg}");
        let empty_seg = format!("{seg}//{seg}");
        let trailing_slash = format!("{seg}/");
        let with_ctrl = format!("{seg}{}", char::from(ctrl));

        for bad in [
            padded_left,
            padded_right,
            rooted_slash,
            rooted_backslash,
            drive_prefix,
            dotdot,
            dot,
            empty_seg,
            trailing_slash,
            with_ctrl,
        ] {
            prop_assert!(
                matches!(FileOps::validate_name(&bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    /// `is_blob_missing_message` detects both canonical missing-blob phrases
    /// regardless of surrounding context.
    #[test]
    fn blob_missing_predicate_matches_canonical_phrases(
        prefix in "[a-zA-Z0-9 :_-]{0,24}",
        suffix in "[a-zA-Z0-9 :_-]{0,24}",
    ) {
        let msg_a = format!("{prefix}is not present in the store{suffix}");
        let msg_b = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&msg_a));
        prop_assert!(is_blob_missing_message(&msg_b));
    }
}

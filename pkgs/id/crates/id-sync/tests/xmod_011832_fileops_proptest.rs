//! Property-based tests for `id_sync::fileops` (`archive_tag_timestamp`,
//! `FileOps::validate_name`, `is_blob_missing_message`, and `claim_archive_name`
//! same-second collision bumping).
//!
//! Producer batch `id-sync-xmod-011832-fileops-proptest-v1` (Refs #4406).

#![forbid(unsafe_code)]

use id_sync::fileops::{
    FileOpError, FileOps, archive_tag_timestamp, claim_archive_name, is_blob_missing_message,
};
use iroh_blobs::{Hash, api::Store, store::mem::MemStore};
use proptest::prelude::*;

fn safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn safe_relative_path() -> impl Strategy<Value = String> {
    prop::collection::vec(safe_segment(), 1..=4).prop_map(|parts| parts.join("/"))
}

proptest! {
    #[test]
    fn prop_archive_tag_timestamp_parses_both_canonical_forms_and_rejects_overflow(
        stem in safe_relative_path(),
        tail in safe_relative_path(),
        ts in any::<u64>(),
        non_digit in "[a-zA-Z_+-][a-zA-Z0-9_+-]{0,12}",
        extra_digits in "[0-9]{1,8}",
    ) {
        let suffix_form = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_form), Some(ts));

        let dir_form = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));

        // Non-digit suffixes and empty stem/tail must not match.
        let non_digit_form = format!("{stem}.archive.{non_digit}");
        prop_assert_eq!(archive_tag_timestamp(&non_digit_form), None);
        let empty_stem_form = format!(".archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&empty_stem_form), None);
        let empty_tail_form = format!(".archive/{ts}/");
        prop_assert_eq!(archive_tag_timestamp(&empty_tail_form), None);
        let empty_ts_form = format!(".archive//{tail}");
        prop_assert_eq!(archive_tag_timestamp(&empty_ts_form), None);

        // Overflowing u64 digit strings (> u64::MAX) must return None (#13291).
        let overflow = format!("18446744073709551616{extra_digits}");
        let overflow_suffix_form = format!("{stem}.archive.{overflow}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_suffix_form), None);
        let overflow_dir_form = format!(".archive/{overflow}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&overflow_dir_form), None);
    }

    #[test]
    fn prop_validate_name_accepts_canonical_paths_and_reserves_archive_namespace(
        path in safe_relative_path(),
        ts in any::<u64>(),
    ) {
        prop_assert!(FileOps::validate_name(&path).is_ok());

        let suffix_archive = format!("{path}.archive.{ts}");
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_archive),
            Err(FileOpError::ReservedArchiveName(ref s)) if s == &suffix_archive
        ));

        let dir_archive = format!(".archive/{ts}/{path}");
        prop_assert!(matches!(
            FileOps::validate_name(&dir_archive),
            Err(FileOpError::ReservedArchiveName(ref s)) if s == &dir_archive
        ));

        // Overflowing lookalikes remain valid user file names.
        let lookalike = format!("{path}.archive.18446744073709551616");
        prop_assert!(FileOps::validate_name(&lookalike).is_ok());
    }

    #[test]
    fn prop_validate_name_rejects_empty_padded_rooted_traversal_drive_and_control(
        path in safe_relative_path(),
        spaces in "[ \t\r\n]{0,6}",
        drive_letter in prop::sample::select(vec!['a', 'c', 'd', 'z', 'A', 'C', 'Z']),
    ) {
        prop_assert!(matches!(FileOps::validate_name(&spaces), Err(FileOpError::EmptyName)));

        let invalid_cases = [
            format!(" {path}"),
            format!("{path} "),
            format!("/{path}"),
            format!("\\{path}"),
            format!("../{path}"),
            format!("{path}/.."),
            format!("{path}/./leaf"),
            format!("{path}//leaf"),
            format!("{path}/"),
            format!("{drive_letter}:{path}"),
            format!("{drive_letter}:\\{path}"),
            format!("{path}\0"),
            format!("{path}\n"),
        ];
        for bad in invalid_cases {
            prop_assert!(
                matches!(FileOps::validate_name(&bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    #[test]
    fn prop_is_blob_missing_message_matches_error_display_and_substrings(
        hash_bytes in any::<[u8; 32]>(),
        prefix in "[a-zA-Z0-9 :_-]{0,20}",
        suffix in "[a-zA-Z0-9 :_-]{0,20}",
        unrelated in "[a-zA-Z0-9 _-]{0,32}".prop_filter(
            "must not contain blob-missing phrases",
            |s| !s.contains("is not present in the store") && !s.contains("blob not found"),
        ),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let err_msg = FileOpError::BlobMissing(hash).to_string();
        prop_assert!(is_blob_missing_message(&err_msg));
        let present_msg = format!("{prefix}is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&present_msg));
        let not_found_msg = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&not_found_msg));
        prop_assert!(!is_blob_missing_message(&unrelated));
    }

    #[test]
    fn prop_claim_archive_name_bumps_monotonically_on_same_second_collisions(
        name in safe_relative_path(),
        base_ts in 0_u64..(u64::MAX - 16),
        repeats in 1_usize..=5_usize,
        hash_bytes in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
        let hash = Hash::from_bytes(hash_bytes);

        let claimed = rt
            .block_on(async {
                // MemStore spawns tasks at construction: build it inside
                // the runtime context.
                let store: Store = MemStore::new().into();
                let mut names = Vec::with_capacity(repeats);
                for _ in 0..repeats {
                    let tag = claim_archive_name(&store, &name, base_ts, hash).await?;
                    names.push(tag);
                }
                Ok::<_, anyhow::Error>(names)
            })
            .map_err(|err| TestCaseError::fail(format!("claim_archive_name failed: {err}")))?;

        for (offset, tag) in claimed.iter().enumerate() {
            let expected_ts = base_ts + offset as u64;
            let expected_tag = format!("{name}.archive.{expected_ts}");
            prop_assert_eq!(tag, &expected_tag);
            prop_assert_eq!(archive_tag_timestamp(tag), Some(expected_ts));
            prop_assert!(matches!(
                FileOps::validate_name(tag),
                Err(FileOpError::ReservedArchiveName(_))
            ));
        }
    }
}

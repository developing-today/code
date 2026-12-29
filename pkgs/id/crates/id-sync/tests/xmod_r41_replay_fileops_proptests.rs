//! Cross-module property-based tests for `id_sync::replay` and `id_sync::fileops`
//! (Run 41, `20261223-232959`, Refs #4406).
//!
//! Covers:
//! - `replay::check_id` canonical 64-char lowercase hex acceptance and malformed rejection,
//!   plus `replay::{ALPN, MAX_BYTES, PAGE, Progress}` invariants.
//! - `fileops::FileOps::validate_name` safe relative path acceptance vs. empty/whitespace,
//!   traversal (`.`, `..`, empty components), rooted paths, Windows drive prefixes, and
//!   reserved archive tag names.
//! - `fileops::archive_tag_timestamp` round-trip parsing across full `u64` bounds and
//!   rejection of empty stems, non-digit suffixes, and `u64`-overflowing decimals.
//! - `fileops::is_blob_missing_message` discrimination against `FileOpError` variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::replay::{ALPN, MAX_BYTES, PAGE, Progress, check_id};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn replay_check_id_accepts_hex64_and_rejects_malformed(
        valid_id in arb_hex64(),
        bad_len in prop::string::string_regex("[0-9a-f]{0,63}|[0-9a-f]{65,80}").unwrap(),
        bad_idx in 0_usize..64_usize,
        bad_char in prop_oneof![
            Just('A'),
            Just('F'),
            Just('g'),
            Just('z'),
            Just('-'),
            Just(' '),
        ],
    ) {
        prop_assert_eq!(ALPN, b"/id/replay/1");
        prop_assert!(MAX_BYTES > 0);
        prop_assert!(PAGE > 0);

        prop_assert!(check_id(&valid_id).is_ok());
        prop_assert!(check_id(&bad_len).is_err());

        let mut mutated: Vec<char> = valid_id.chars().collect();
        mutated[bad_idx] = bad_char;
        let mutated_str: String = mutated.into_iter().collect();
        prop_assert!(check_id(&mutated_str).is_err());
    }

    #[test]
    fn fileops_validate_name_accepts_safe_relative_paths_and_rejects_invalid(
        segments in prop::collection::vec(arb_safe_segment(), 1..=4),
        drive in "[a-zA-Z]",
        ts in any::<u64>(),
    ) {
        let safe_path = segments.join("/");
        prop_assert!(FileOps::validate_name(&safe_path).is_ok());

        // Leading or trailing whitespace fails as InvalidName.
        let padded_lead = format!(" {safe_path}");
        let padded_trail = format!("{safe_path} ");
        prop_assert!(matches!(
            FileOps::validate_name(&padded_lead),
            Err(FileOpError::InvalidName(_))
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&padded_trail),
            Err(FileOpError::InvalidName(_))
        ));

        // Rooted paths, traversal components, and Windows drive prefixes fail.
        let rooted = format!("/{safe_path}");
        let backslash_rooted = format!("\\{safe_path}");
        let dotdot = format!("{safe_path}/../other");
        let empty_comp = format!("{safe_path}//other");
        let win_drive = format!("{drive}:{safe_path}");
        for bad in [&rooted, &backslash_rooted, &dotdot, &empty_comp, &win_drive] {
            prop_assert!(
                matches!(FileOps::validate_name(bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }

        // Archive tag shape fails as ReservedArchiveName.
        let archived = format!("{safe_path}.archive.{ts}");
        prop_assert!(matches!(
            FileOps::validate_name(&archived),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn fileops_validate_name_rejects_empty_and_whitespace_only(
        ws in "[ \t\n\r]{0,12}",
    ) {
        prop_assert!(matches!(
            FileOps::validate_name(&ws),
            Err(FileOpError::EmptyName)
        ));
    }

    #[test]
    fn archive_tag_timestamp_roundtrips_u64_and_rejects_malformed(
        stem in "[a-zA-Z0-9_/-]{1,24}",
        ts in any::<u64>(),
        bad_suffix in prop_oneof![
            Just(String::new()),
            Just("abc".to_owned()),
            Just("-1".to_owned()),
            Just("12a".to_owned()),
            Just("99999999999999999999999999999".to_owned()),
        ],
    ) {
        let tag = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&tag), Some(ts));

        let empty_stem = format!(".archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&empty_stem), None);

        let malformed = format!("{stem}.archive.{bad_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&malformed), None);
    }

    #[test]
    fn blob_missing_message_and_progress_serialization_invariants(
        raw_hash in any::<[u8; 32]>(),
        other_name in arb_safe_segment(),
        next in prop::option::of(arb_hex64()),
        copied in 0_usize..10_000_usize,
        quarantined in 0_usize..10_000_usize,
    ) {
        let hash = Hash::from(raw_hash);
        let blob_err = FileOpError::BlobMissing(hash).to_string();
        prop_assert!(is_blob_missing_message(&blob_err));

        for non_blob in [
            FileOpError::EmptyName,
            FileOpError::InvalidName(other_name.clone()),
            FileOpError::ReservedArchiveName(other_name.clone()),
            FileOpError::SameName,
            FileOpError::NotFound(other_name),
        ] {
            prop_assert!(!is_blob_missing_message(&non_blob.to_string()));
        }

        let progress = Progress {
            next: next.clone(),
            copied,
            quarantined,
        };
        let encoded = serde_json::to_value(&progress).unwrap();
        prop_assert_eq!(encoded.get("copied").and_then(serde_json::Value::as_u64), Some(copied as u64));
        prop_assert_eq!(
            encoded.get("quarantined").and_then(serde_json::Value::as_u64),
            Some(quarantined as u64)
        );
        prop_assert_eq!(
            encoded.get("next").and_then(serde_json::Value::as_str),
            next.as_deref()
        );
    }
}

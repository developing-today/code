//! Property-based tests for `id_sync::fileops` canonical name validation,
//! reserved archive namespace classification, nested `.archive.` suffix
//! parsing, error message predicates, and monotonic archive-name claiming.
//!
//! Producer telemetry:
//! - Model: Gemini (runtime exposes generic `Gemini` only)
//! - Timestamp (UTC): 2026-12-31T06:49:26Z
//! - Timestamp (America/Chicago): 2026-12-31T00:49:26-06:00
//! - Selection seed: `63e967d3b5e90ff5` (Rank #2 `pkgs/id/crates/id-sync/src/fileops.rs`)

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fileops::{
    FileOpError, FileOps, archive_tag_timestamp, claim_archive_name, is_blob_missing_message,
};
use iroh_blobs::{Hash, api::Store, store::mem::MemStore};
use proptest::prelude::*;

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Both canonical archive shapes (`{stem}.archive.{ts}` and
    /// `.archive/{ts}/{tail}`) parse back their exact `u64` timestamp across
    /// boundary values (`0`, `1`, `u64::MAX`, arbitrary `u64`) and are refused
    /// by `FileOps::validate_name` with `FileOpError::ReservedArchiveName`.
    #[test]
    fn archive_tag_timestamp_parses_both_canonical_forms_and_boundaries(
        stem in arb_segment(),
        tail in arb_segment(),
        ts in prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()],
    ) {
        let flat = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&flat), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&flat),
            Err(FileOpError::ReservedArchiveName(ref s)) if s == &flat
        ));

        let dir = format!(".archive/{ts}/{tail}");
        prop_assert_eq!(archive_tag_timestamp(&dir), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&dir),
            Err(FileOpError::ReservedArchiveName(ref s)) if s == &dir
        ));
    }

    /// Malformed, empty-stem, empty-tail, signed, non-numeric, and
    /// `u64`-overflowing archive lookalikes return `None` from
    /// `archive_tag_timestamp`; non-numeric and overflowing lookalikes remain
    /// valid user filenames (#13291).
    #[test]
    fn archive_tag_timestamp_rejects_malformed_and_overflow_lookalikes(
        stem in arb_segment(),
        alpha in "[a-zA-Z]{1,10}",
        ts in 0_u64..1_000_000_u64,
        extra_digit in 0_u8..=9_u8,
    ) {
        // Empty stem / empty suffix / empty tail / signed timestamps -> None.
        let empty_stem = format!(".archive.{ts}");
        let empty_suffix = format!("{stem}.archive.");
        let empty_tail = format!(".archive/{ts}/");
        let empty_dir_ts = format!(".archive//{stem}");
        let signed_plus = format!("{stem}.archive.+{ts}");
        let signed_minus = format!("{stem}.archive.-{ts}");
        for bad in [
            empty_stem,
            empty_suffix,
            empty_tail,
            empty_dir_ts,
            signed_plus,
            signed_minus,
        ] {
            prop_assert_eq!(archive_tag_timestamp(&bad), None);
        }

        // Non-numeric and u64-overflowing lookalikes stay ordinary valid names.
        let non_numeric = format!("{stem}.archive.{alpha}");
        prop_assert_eq!(archive_tag_timestamp(&non_numeric), None);
        prop_assert!(FileOps::validate_name(&non_numeric).is_ok());

        let exact_overflow = format!("{stem}.archive.18446744073709551616");
        prop_assert_eq!(archive_tag_timestamp(&exact_overflow), None);
        prop_assert!(FileOps::validate_name(&exact_overflow).is_ok());

        let wide_overflow = format!("{stem}.archive.99999999999999999999{extra_digit}");
        prop_assert_eq!(archive_tag_timestamp(&wide_overflow), None);
        prop_assert!(FileOps::validate_name(&wide_overflow).is_ok());
    }

    /// `archive_tag_timestamp` uses `rsplit_once(".archive.")`, so nested
    /// `.archive.` markers classify strictly by the final suffix.
    #[test]
    fn archive_tag_timestamp_classifies_nested_markers_by_last_suffix(
        stem in arb_segment(),
        first_ts in any::<u64>(),
        second_ts in any::<u64>(),
        alpha in "[a-z]{1,8}",
    ) {
        let nested_valid = format!("{stem}.archive.{first_ts}.archive.{second_ts}");
        prop_assert_eq!(archive_tag_timestamp(&nested_valid), Some(second_ts));
        prop_assert!(matches!(
            FileOps::validate_name(&nested_valid),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let nested_alpha = format!("{stem}.archive.{first_ts}.archive.{alpha}");
        prop_assert_eq!(archive_tag_timestamp(&nested_alpha), None);
        prop_assert!(FileOps::validate_name(&nested_alpha).is_ok());
    }

    /// `FileOps::validate_name` accepts clean multi-segment relative paths and
    /// refuses whitespace-only (`EmptyName`) as well as padded, control-char,
    /// rooted, Windows drive-prefixed, traversal, and empty-segment names
    /// (`InvalidName`).
    #[test]
    fn validate_name_enforces_canonical_relative_path_contract(
        segments in prop::collection::vec(arb_segment(), 1..=4),
        ws_len in 0_usize..=6_usize,
        drive in prop::sample::select(vec!['a', 'c', 'd', 'z', 'A', 'C', 'Z']),
        ctrl in prop_oneof![0_u8..=0x1F_u8, Just(0x7F_u8)],
    ) {
        let valid = segments.join("/");
        prop_assert!(FileOps::validate_name(&valid).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&valid), None);

        let blank = " ".repeat(ws_len);
        prop_assert!(matches!(
            FileOps::validate_name(&blank),
            Err(FileOpError::EmptyName)
        ));

        let seg = &segments[0];
        let invalid_cases = [
            format!(" {seg}"),
            format!("{seg} "),
            format!("/{seg}"),
            format!("\\{seg}"),
            format!("{drive}:{seg}"),
            format!("{seg}/../{seg}"),
            format!("{seg}/./{seg}"),
            format!("{seg}//{seg}"),
            format!("{seg}/"),
            format!("{seg}{}", char::from(ctrl)),
        ];
        for bad in invalid_cases {
            prop_assert!(
                matches!(FileOps::validate_name(&bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    /// `is_blob_missing_message` matches both canonical phrases and always
    /// recognizes `FileOpError::BlobMissing(hash).to_string()`, while returning
    /// `false` on unrelated alphanumeric messages.
    #[test]
    fn blob_missing_predicate_matches_canonical_and_error_display(
        prefix in "[a-zA-Z0-9 :_-]{0,20}",
        suffix in "[a-zA-Z0-9 :_-]{0,20}",
        hash_bytes in any::<[u8; 32]>(),
        unrelated in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let phrase_a = format!("{prefix}is not present in the store{suffix}");
        let phrase_b = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&phrase_a));
        prop_assert!(is_blob_missing_message(&phrase_b));

        let err_display = FileOpError::BlobMissing(Hash::from_bytes(hash_bytes)).to_string();
        prop_assert!(is_blob_missing_message(&err_display));

        prop_assert!(!is_blob_missing_message(&unrelated));
    }

    /// `claim_archive_name` allocates strictly monotonic `{name}.archive.{ts + k}`
    /// tags for same-second collisions without clobbering earlier hashes, and
    /// fails closed at `u64::MAX` timestamp exhaustion.
    #[test]
    fn claim_archive_name_bumps_monotonically_and_guards_u64_max(
        name in arb_segment(),
        base_ts in 0_u64..=(u64::MAX - 8),
        count in 1_usize..=4_usize,
        seed_byte in any::<u8>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let outcome = rt.block_on(async move {
            let store: Store = MemStore::new().into();
            let mut claimed = Vec::with_capacity(count);
            for i in 0..count {
                let mut raw = [seed_byte; 32];
                raw[0] = raw[0].wrapping_add(u8::try_from(i).unwrap_or(0));
                let hash = Hash::from_bytes(raw);
                let tag = claim_archive_name(&store, &name, base_ts, hash).await?;
                claimed.push((tag, hash));
            }
            for (i, (tag, expected_hash)) in claimed.iter().enumerate() {
                let expected_ts = base_ts.checked_add(u64::try_from(i).unwrap_or(0)).unwrap();
                let expected_tag = format!("{name}.archive.{expected_ts}");
                if tag != &expected_tag {
                    return Err(anyhow::anyhow!("expected {expected_tag}, got {tag}"));
                }
                let stored = store.tags().get(tag).await?;
                if stored.map(|entry| entry.hash) != Some(*expected_hash) {
                    return Err(anyhow::anyhow!("stored hash mismatch for {tag}"));
                }
            }

            // Boundary: claiming at u64::MAX succeeds once, then exhausts space.
            let max_hash = Hash::from_bytes([0xAB; 32]);
            let first_max = claim_archive_name(&store, &name, u64::MAX, max_hash).await?;
            let expected_max = format!("{name}.archive.{}", u64::MAX);
            if first_max != expected_max {
                return Err(anyhow::anyhow!("expected {expected_max}, got {first_max}"));
            }
            let second_max = claim_archive_name(&store, &name, u64::MAX, max_hash).await;
            if second_max.is_ok() {
                return Err(anyhow::anyhow!("expected u64::MAX exhaustion error"));
            }
            Ok::<(), anyhow::Error>(())
        });
        prop_assert!(outcome.is_ok(), "claim_archive_name invariant failed: {outcome:?}");
    }
}

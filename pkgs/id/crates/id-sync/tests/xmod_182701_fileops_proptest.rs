//! Property-based tests for `id_sync::fileops` (#1612, #2462, #4767, #13291).
//!
//! Covers:
//! 1. `FileOps::validate_name` acceptance of canonical relative paths and rejection of
//!    empty/whitespace, padded, rooted, Windows-drive-prefixed, control-char, and
//!    traversal/empty-component names.
//! 2. Shared writer/reader archive-namespace agreement between `archive_tag_timestamp`
//!    and `FileOps::validate_name`, including zero-padded `u64` suffixes and `u64` overflow
//!    lookalikes.
//! 3. `is_blob_missing_message` alignment with `FileOpError::BlobMissing` formatting and
//!    non-matching message rejection.
//! 4. `claim_archive_name` same-second collision bumping without overwriting earlier
//!    versions, plus clean `u64::MAX` timestamp exhaustion without wraparound.
//! 5. Directory-form `.archive/{ts}/{tail}` boundary invariants and consistency between
//!    `validate_name` and `archive_tag_timestamp`.

#![forbid(unsafe_code)]

use id_sync::fileops::{
    FileOpError, FileOps, archive_tag_timestamp, claim_archive_name, is_blob_missing_message,
};
use iroh_blobs::{Hash, api::Store, store::mem::MemStore};
use proptest::prelude::*;

fn require_ok<T, E: std::fmt::Debug>(res: Result<T, E>, ctx: &str) -> Result<T, TestCaseError> {
    res.map_err(|err| TestCaseError::fail(format!("{ctx}: unexpected error {err:?}")))
}

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn arb_canonical_name() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_safe_segment(), 1..=3).prop_map(|parts| parts.join("/"))
}

proptest! {
    #[test]
    fn prop_validate_name_accepts_canonical_and_rejects_invalid_shapes(
        name in arb_canonical_name(),
        drive in "[a-zA-Z]",
        ctrl in prop_oneof![(0u8..0x20u8), Just(0x7fu8)],
        pad in "[ \\t\\n\\r]{1,3}",
        empty_ws in "[ \\t\\n\\r]{0,6}",
    ) {
        prop_assert!(FileOps::validate_name(&name).is_ok());

        prop_assert!(matches!(
            FileOps::validate_name(&empty_ws),
            Err(FileOpError::EmptyName)
        ));

        let lead_pad = format!("{pad}{name}");
        let trail_pad = format!("{name}{pad}");
        let rooted_slash = format!("/{name}");
        let rooted_bslash = format!("\\{name}");
        let win_drive = format!("{drive}:{name}");
        let empty_comp = format!("{name}//tail");
        let trail_slash = format!("{name}/");
        let dot_comp = format!("{name}/./tail");
        let dotdot_comp = format!("{name}/../tail");
        let with_ctrl = format!("{name}{}x", char::from(ctrl));

        for bad in [
            lead_pad,
            trail_pad,
            rooted_slash,
            rooted_bslash,
            win_drive,
            empty_comp,
            trail_slash,
            dot_comp,
            dotdot_comp,
            with_ctrl,
        ] {
            prop_assert!(
                matches!(FileOps::validate_name(&bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    #[test]
    fn prop_archive_tag_timestamp_and_validate_name_writer_reader_agreement(
        stem in arb_canonical_name(),
        tail in arb_canonical_name(),
        ts in any::<u64>(),
        pad_zeros in 0usize..=4usize,
        overflow_add in 1u128..1_000_000u128,
        alpha_suffix in "[a-zA-Z]{1,12}",
    ) {
        let zeros = "0".repeat(pad_zeros);
        let dot_form = format!("{stem}.archive.{zeros}{ts}");
        let dir_form = format!(".archive/{zeros}{ts}/{tail}");

        prop_assert_eq!(archive_tag_timestamp(&dot_form), Some(ts));
        prop_assert_eq!(archive_tag_timestamp(&dir_form), Some(ts));

        prop_assert!(matches!(
            FileOps::validate_name(&dot_form),
            Err(FileOpError::ReservedArchiveName(ref found)) if found == &dot_form
        ));
        prop_assert!(matches!(
            FileOps::validate_name(&dir_form),
            Err(FileOpError::ReservedArchiveName(ref found)) if found == &dir_form
        ));

        // Overflowing u64 suffix and non-digit suffix are ordinary user files (#13291, #4767).
        let overflow_val = u128::from(u64::MAX) + overflow_add;
        let overflow_name = format!("{stem}.archive.{overflow_val}");
        let alpha_name = format!("{stem}.archive.{alpha_suffix}");
        let plus_name = format!("{stem}.archive.+{ts}");

        prop_assert_eq!(archive_tag_timestamp(&overflow_name), None);
        prop_assert_eq!(archive_tag_timestamp(&alpha_name), None);
        prop_assert_eq!(archive_tag_timestamp(&plus_name), None);

        prop_assert!(FileOps::validate_name(&overflow_name).is_ok());
        prop_assert!(FileOps::validate_name(&alpha_name).is_ok());
        prop_assert!(FileOps::validate_name(&plus_name).is_ok());

        // Empty stem before `.archive.` is not an archive tag.
        let empty_stem = format!(".archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&empty_stem), None);
    }

    #[test]
    fn prop_is_blob_missing_message_and_file_op_error_display_consistency(
        hash_bytes in any::<[u8; 32]>(),
        prefix in "[a-zA-Z0-9 :_-]{0,32}",
        suffix in "[a-zA-Z0-9 :_-]{0,32}",
        unrelated in "[a-zA-Z0-9 _-]{0,48}",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let rendered = FileOpError::BlobMissing(hash).to_string();
        prop_assert!(is_blob_missing_message(&rendered));

        let msg_a = format!("{prefix}is not present in the store{suffix}");
        let msg_b = format!("{prefix}blob not found{suffix}");
        prop_assert!(is_blob_missing_message(&msg_a));
        prop_assert!(is_blob_missing_message(&msg_b));

        if !unrelated.contains("is not present in the store")
            && !unrelated.contains("blob not found")
        {
            prop_assert!(!is_blob_missing_message(&unrelated));
        }
    }

    #[test]
    fn prop_claim_archive_name_bumps_monotonically_and_exhausts_at_u64_max(
        base in arb_safe_segment(),
        ts in 0u64..(u64::MAX - 16),
        count in 1usize..=5usize,
        seed_byte in any::<u8>(),
    ) {
        let rt = require_ok(
            tokio::runtime::Builder::new_current_thread().build(),
            "build current_thread runtime",
        )?;

        rt.block_on(async {
            let store: Store = MemStore::new().into();
            let mut claimed = Vec::with_capacity(count);

            for idx in 0..count {
                let hash = Hash::from_bytes([seed_byte.wrapping_add(idx as u8); 32]);
                let name = require_ok(
                    claim_archive_name(&store, &base, ts, hash).await,
                    "claim_archive_name",
                )?;
                let expected_ts = ts.saturating_add(idx as u64);
                prop_assert_eq!(&name, &format!("{base}.archive.{expected_ts}"));
                prop_assert_eq!(archive_tag_timestamp(&name), Some(expected_ts));
                claimed.push((name, hash));
            }

            // Every claimed archive must survive with its exact hash intact.
            for (name, expected_hash) in &claimed {
                let tag_opt = require_ok(store.tags().get(name).await, "get claimed tag")?;
                let Some(tag) = tag_opt else {
                    return Err(TestCaseError::fail(format!(
                        "claimed archive {name} disappeared"
                    )));
                };
                prop_assert_eq!(tag.hash, *expected_hash);
            }

            // Claiming at u64::MAX succeeds once, then exhausts without wrapping.
            let max_hash_1 = Hash::from_bytes([seed_byte; 32]);
            let max_hash_2 = Hash::from_bytes([seed_byte.wrapping_add(99); 32]);
            let first_max = require_ok(
                claim_archive_name(&store, &base, u64::MAX, max_hash_1).await,
                "first u64::MAX claim",
            )?;
            prop_assert_eq!(archive_tag_timestamp(&first_max), Some(u64::MAX));

            let exhausted = claim_archive_name(&store, &base, u64::MAX, max_hash_2).await;
            prop_assert!(
                exhausted.is_err(),
                "second claim at u64::MAX must fail instead of wrapping"
            );
            Ok(())
        })?;
    }

    #[test]
    fn prop_directory_archive_boundaries_and_validate_name_invariant(
        ts in any::<u64>(),
        tail in arb_canonical_name(),
        non_digits in "[a-zA-Z_-]{1,12}",
        candidate in "[a-zA-Z0-9._/-]{1,40}",
    ) {
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive/{ts}/")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive//{tail}")), None);
        prop_assert_eq!(
            archive_tag_timestamp(&format!(".archive/{non_digits}/{tail}")),
            None
        );

        // Fundamental invariant: any name accepted by FileOps::validate_name
        // must never be classified as an archive tag by archive_tag_timestamp.
        if FileOps::validate_name(&candidate).is_ok() {
            prop_assert_eq!(archive_tag_timestamp(&candidate), None);
        }
    }
}

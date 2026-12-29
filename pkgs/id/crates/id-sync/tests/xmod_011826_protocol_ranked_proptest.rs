//! Cross-module property-based tests for `id_sync::protocol`,
//! `id_sync::protocol::ranked`, and `id_sync::transfer`.
//!
//! Run `20261223-011826` (`protocol_ranked_transfer`, Rank 1).

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{FindMatch, MatchKind, match_kind};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

proptest! {
    #[test]
    fn match_kind_classification_and_total_order(
        prefix in "[a-z0-9]{1,6}",
        needle in "[a-z0-9]{1,6}",
        suffix in "[a-z0-9]{1,6}",
    ) {
        prop_assert!(MatchKind::Exact < MatchKind::Prefix);
        prop_assert!(MatchKind::Prefix < MatchKind::Contains);

        prop_assert_eq!(match_kind(&needle, &needle), Some(MatchKind::Exact));

        let prefixed = format!("{needle}{suffix}");
        prop_assert_eq!(match_kind(&prefixed, &needle), Some(MatchKind::Prefix));

        let contained = format!("{prefix}{needle}{suffix}");
        let expected = if contained.starts_with(&needle) {
            MatchKind::Prefix
        } else {
            MatchKind::Contains
        };
        prop_assert_eq!(match_kind(&contained, &needle), Some(expected));
    }

    #[test]
    fn find_window_rows_and_cap_enforcement(
        n in 0u32..=MAX_FIND_ROWS,
        excess in 1u32..=1024u32,
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", false, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn ranked_find_matches_full_sort_oracle_across_windows(
        entries in prop::collection::vec((0u8..8, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0u32..24,
        with_exclude in any::<bool>(),
    ) {
        let palette = [
            "alpha",
            "ALPHA-1",
            "beta-alpha",
            "gamma",
            "drop-alpha",
            "alpha-drop",
            "zz",
            "00",
        ];
        let exclude = if with_exclude {
            vec![String::from("DROP")]
        } else {
            Vec::new()
        };

        let mut oracle = Vec::new();
        for &(idx, hb) in &entries {
            let raw_name = palette[idx as usize];
            let lower_name = raw_name.to_lowercase();
            let hash_hex = Hash::from_bytes([hb; 32]).to_string();
            if with_exclude && (lower_name.contains("drop") || hash_hex.contains("drop")) {
                continue;
            }
            if let Some(kind) = match_kind(&lower_name, "alpha") {
                oracle.push((kind, false, raw_name, hb));
            } else if let Some(kind) = match_kind(&hash_hex, "alpha") {
                oracle.push((kind, true, raw_name, hb));
            }
        }
        oracle.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];
        for window in windows {
            let Ok(mut rf) = RankedFind::new("AlPhA", prefer_name, window, &exclude) else {
                return Err(TestCaseError::fail("RankedFind::new failed for valid window"));
            };
            for &(idx, hb) in &entries {
                if rf.push(make_tag(palette[idx as usize], hb)).is_err() {
                    return Err(TestCaseError::fail("RankedFind::push returned error"));
                }
            }
            let (total, rows) = rf.finish();
            prop_assert_eq!(total, oracle.len() as u64);

            let expected_slice = match window {
                None => &oracle[..],
                Some(FindWindow::Count) => &oracle[..0],
                Some(FindWindow::First(k)) => &oracle[..oracle.len().min(k as usize)],
                Some(FindWindow::Last(k)) => {
                    &oracle[oracle.len().saturating_sub(k as usize)..]
                }
            };
            let actual: Vec<_> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), expected_slice);
        }
    }

    #[test]
    fn find_match_json_roundtrip(
        hash_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9._/-]{1,32}",
        kind_idx in 0u8..3,
        is_hash_match in any::<bool>(),
    ) {
        let kind = match kind_idx {
            0 => MatchKind::Exact,
            1 => MatchKind::Prefix,
            _ => MatchKind::Contains,
        };
        let original = FindMatch {
            hash: Hash::from_bytes(hash_bytes),
            name,
            kind,
            is_hash_match,
        };
        let Ok(encoded) = serde_json::to_string(&original) else {
            return Err(TestCaseError::fail("FindMatch JSON serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<FindMatch>(&encoded) else {
            return Err(TestCaseError::fail("FindMatch JSON deserialization failed"));
        };
        prop_assert_eq!(decoded.hash, original.hash);
        prop_assert_eq!(decoded.name, original.name);
        prop_assert_eq!(decoded.kind, original.kind);
        prop_assert_eq!(decoded.is_hash_match, original.is_hash_match);
    }

    #[test]
    fn transfer_receipt_clone_and_equality(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
        already_present in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let replaced = !already_present;
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest,
            already_present,
            replaced,
        };
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_ne!(receipt.already_present, receipt.replaced);
    }
}

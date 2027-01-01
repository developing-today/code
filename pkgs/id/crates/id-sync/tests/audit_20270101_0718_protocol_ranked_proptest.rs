//! Property-based audit suite for `id_sync::protocol::ranked` (#4406, #25105).
//!
//! Covers:
//! - `FindWindow::rows` and `MAX_FIND_ROWS` boundary validation
//! - Streaming `RankedFind` equivalence against a stable full-sort reference oracle across all window modes
//! - Name-match precedence over stronger hash matches
//! - Case-insensitive exclusions on both tag names and hashes
//! - Zero-limit windows (`Count`, `First(0)`, `Last(0)`) counting totals without retaining rows
//! - `FindWindow` JSON serialization round-trip

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{MatchKind, match_kind};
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

fn arb_window() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        any::<u32>().prop_map(FindWindow::First),
        any::<u32>().prop_map(FindWindow::Last),
    ]
}

proptest! {
    #[test]
    fn find_window_rows_and_max_limit_validation(
        n in any::<u32>(),
        prefer_name in any::<bool>(),
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());

        let first_res = RankedFind::new("q", prefer_name, Some(FindWindow::First(n)), &[]);
        let last_res = RankedFind::new("q", prefer_name, Some(FindWindow::Last(n)), &[]);
        prop_assert_eq!(first_res.is_ok(), n <= MAX_FIND_ROWS);
        prop_assert_eq!(last_res.is_ok(), n <= MAX_FIND_ROWS);
    }

    #[test]
    fn streaming_ranked_find_matches_stable_full_sort_oracle(
        entries in prop::collection::vec((0usize..8, any::<u8>()), 0..96),
        query_idx in 0usize..4,
        prefer_name in any::<bool>(),
        limit in 0u32..24,
        use_exclude in any::<bool>(),
    ) {
        const NAMES: [&str; 8] = ["a", "AB", "xab", "ba", "00", "alpha", "BETA", "zzz"];
        const QUERIES: [&str; 4] = ["A", "ab", "00", ""];

        let query = QUERIES[query_idx];
        let needle = query.to_lowercase();
        let exclude: Vec<String> = if use_exclude {
            vec![String::from("BA")]
        } else {
            Vec::new()
        };

        let mut oracle: Vec<(MatchKind, bool, &'static str, u8)> = Vec::new();
        for &(idx, byte) in &entries {
            let raw_name = NAMES[idx];
            let lower = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([byte; 32]).to_string();
            let name_m = match_kind(&lower, &needle);
            let (kind, is_hash) = if let Some(k) = name_m {
                (k, false)
            } else if let Some(k) = match_kind(&hash_str, &needle) {
                (k, true)
            } else {
                continue;
            };
            if use_exclude && (lower.contains("ba") || hash_str.contains("ba")) {
                continue;
            }
            oracle.push((kind, is_hash, raw_name, byte));
        }
        oracle.sort_by_key(|&(kind, is_hash, _, _)| (kind, is_hash == prefer_name));

        let expected_total = u64::try_from(oracle.len()).unwrap_or(u64::MAX);
        let limit_usize = usize::try_from(limit).unwrap_or(usize::MAX);

        for window in [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ] {
            let mut rf = RankedFind::new(query, prefer_name, window, &exclude)
                .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
            for &(idx, byte) in &entries {
                rf.push(make_tag(NAMES[idx], byte))
                    .map_err(|e| TestCaseError::fail(format!("RankedFind::push failed: {e}")))?;
            }
            let (total, rows) = rf.finish();
            prop_assert_eq!(total, expected_total);

            let wanted: &[(MatchKind, bool, &str, u8)] = match window {
                None => &oracle[..],
                Some(FindWindow::Count) => &oracle[..0],
                Some(FindWindow::First(_)) => &oracle[..oracle.len().min(limit_usize)],
                Some(FindWindow::Last(_)) => &oracle[oracle.len().saturating_sub(limit_usize)..],
            };
            let actual: Vec<(MatchKind, bool, &str, u8)> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), wanted);
        }
    }

    #[test]
    fn name_match_takes_precedence_over_stronger_hash_prefix(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        let needle = &hash_str[..4];
        let tag_name = format!("mid-{needle}-end");

        let mut rf = RankedFind::new(needle, prefer_name, None, &[])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        rf.push(make_tag(&tag_name, hash_byte))
            .map_err(|e| TestCaseError::fail(format!("RankedFind::push failed: {e}")))?;

        let (total, rows) = rf.finish();
        prop_assert_eq!(total, 1);
        prop_assert_eq!(rows.len(), 1);
        prop_assert!(!rows[0].is_hash_match);
        prop_assert_eq!(rows[0].kind, MatchKind::Contains);
    }

    #[test]
    fn exclusions_apply_case_insensitively_to_name_and_hash(
        hash_byte in any::<u8>(),
        token in "[a-z]{2,6}",
        prefer_name in any::<bool>(),
    ) {
        let tag_name = format!("prefix-{token}-suffix");
        let excl_upper = token.to_uppercase();

        // Excluded via tag name (case-insensitive).
        let mut rf_name = RankedFind::new("prefix", prefer_name, None, &[excl_upper])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        rf_name
            .push(make_tag(&tag_name, hash_byte))
            .map_err(|e| TestCaseError::fail(format!("RankedFind::push failed: {e}")))?;
        let (total_name, rows_name) = rf_name.finish();
        prop_assert_eq!(total_name, 0);
        prop_assert!(rows_name.is_empty());

        // Excluded via hash substring (case-insensitive).
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        let hash_excl = hash_str[..4].to_uppercase();
        let mut rf_hash = RankedFind::new("prefix", prefer_name, None, &[hash_excl])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        rf_hash
            .push(make_tag(&tag_name, hash_byte))
            .map_err(|e| TestCaseError::fail(format!("RankedFind::push failed: {e}")))?;
        let (total_hash, rows_hash) = rf_hash.finish();
        prop_assert_eq!(total_hash, 0);
        prop_assert!(rows_hash.is_empty());
    }

    #[test]
    fn zero_limit_windows_count_without_retaining(
        count in 0usize..40,
        prefer_name in any::<bool>(),
    ) {
        let mut unbounded = RankedFind::new("item", prefer_name, None, &[])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        let mut count_only = RankedFind::new("item", prefer_name, Some(FindWindow::Count), &[])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        let mut first_zero = RankedFind::new("item", prefer_name, Some(FindWindow::First(0)), &[])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;
        let mut last_zero = RankedFind::new("item", prefer_name, Some(FindWindow::Last(0)), &[])
            .map_err(|e| TestCaseError::fail(format!("RankedFind::new failed: {e}")))?;

        for idx in 0..count {
            let name = format!("item-{idx}");
            for rf in [&mut unbounded, &mut count_only, &mut first_zero, &mut last_zero] {
                rf.push(make_tag(&name, 1))
                    .map_err(|e| TestCaseError::fail(format!("RankedFind::push failed: {e}")))?;
            }
        }

        let (t_unb, r_unb) = unbounded.finish();
        let (t_cnt, r_cnt) = count_only.finish();
        let (t_f0, r_f0) = first_zero.finish();
        let (t_l0, r_l0) = last_zero.finish();

        prop_assert_eq!(r_unb.len(), count);
        prop_assert_eq!(t_cnt, t_unb);
        prop_assert_eq!(t_f0, t_unb);
        prop_assert_eq!(t_l0, t_unb);
        prop_assert!(r_cnt.is_empty());
        prop_assert!(r_f0.is_empty());
        prop_assert!(r_l0.is_empty());
    }

    #[test]
    fn find_window_serde_json_roundtrip(window in arb_window()) {
        let json = serde_json::to_string(&window)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: FindWindow = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, window);
    }
}

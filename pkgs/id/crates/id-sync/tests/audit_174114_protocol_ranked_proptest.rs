//! Property-based audit tests for `id_sync::protocol::ranked` (Run 205).
//!
//! Covers `FindWindow` bounds and serialization, `RankedFind` full-sort oracle
//! equivalence across arbitrary queries/exclusions/windows, `prefer_name`
//! tie-breaking, zero/count retention invariants, and case-insensitivity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn arb_window_unbounded() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        any::<u32>().prop_map(FindWindow::First),
        any::<u32>().prop_map(FindWindow::Last),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn find_window_rows_and_serde_roundtrip(window in arb_window_unbounded()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_vec(&window).expect("json serialize");
        let from_json: FindWindow = serde_json::from_slice(&json).expect("json deserialize");
        prop_assert_eq!(from_json, window);

        let wire = postcard::to_allocvec(&window).expect("postcard serialize");
        let from_wire: FindWindow = postcard::from_bytes(&wire).expect("postcard deserialize");
        prop_assert_eq!(from_wire, window);
    }

    #[test]
    fn ranked_find_new_enforces_max_find_rows_bound(
        ok_rows in 0_u32..=MAX_FIND_ROWS,
        excess in 1_u32..=10_000_u32,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(ok_rows)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(ok_rows)), &[]).is_ok());

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn streaming_matches_reference_sort_across_windows_and_exclusions(
        items in prop::collection::vec((0_u8..9_u8, any::<u8>()), 0..=80),
        query_idx in 0_u8..5_u8,
        prefer_name in any::<bool>(),
        limit in 0_u32..=32_u32,
        excl_mask in 0_u8..4_u8,
    ) {
        const NAMES: [&str; 9] = [
            "alpha",
            "ALPHA",
            "alpha-01",
            "pre-alpha",
            "beta",
            "BETA-2",
            "gamma",
            "a0",
            "zzz",
        ];
        const QUERIES: [&str; 5] = ["alpha", "AL", "be", "0", ""];

        let query = QUERIES[usize::from(query_idx)];
        let needle = query.to_lowercase();

        let mut exclude = Vec::new();
        if (excl_mask & 1) != 0 {
            exclude.push(String::from("BETA"));
        }
        if (excl_mask & 2) != 0 {
            exclude.push(String::from("pre-"));
        }
        let exclude_lower: Vec<String> = exclude.iter().map(|s| s.to_lowercase()).collect();

        let mut expected = Vec::new();
        for &(name_idx, hash_byte) in &items {
            let raw_name = NAMES[usize::from(name_idx)];
            let lower_name = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();

            let (kind, is_hash_match) = if let Some(k) = match_kind(&lower_name, &needle) {
                (k, false)
            } else if let Some(k) = match_kind(&hash_str, &needle) {
                (k, true)
            } else {
                continue;
            };

            if exclude_lower
                .iter()
                .any(|ex| lower_name.contains(ex) || hash_str.contains(ex))
            {
                continue;
            }
            expected.push((kind, is_hash_match, raw_name, hash_byte));
        }
        expected.sort_by_key(|&(kind, is_hash, _, _)| (kind, is_hash == prefer_name));

        let limit_usize = usize::try_from(limit).unwrap();
        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];

        for window in windows {
            let mut rf = RankedFind::new(query, prefer_name, window, &exclude).expect("new");
            for &(name_idx, hash_byte) in &items {
                rf.push(make_tag(NAMES[usize::from(name_idx)], hash_byte))
                    .expect("push");
            }
            let (total, rows) = rf.finish();
            prop_assert_eq!(total, u64::try_from(expected.len()).unwrap());

            let expected_slice = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(_)) => &expected[..expected.len().min(limit_usize)],
                Some(FindWindow::Last(_)) => {
                    &expected[expected.len().saturating_sub(limit_usize)..]
                }
            };
            let actual: Vec<(MatchKind, bool, &str, u8)> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), expected_slice);
        }
    }

    #[test]
    fn prefer_name_controls_same_kind_tie_breaking(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        let needle = &hash_str[2..6];
        let name_hit = format!("zz-{needle}-zz");
        // Tag 1 matches only via hash (name has no overlap); Tag 2 matches via name.
        let hash_only_tag = make_tag("!!!", hash_byte);
        let name_only_tag = make_tag(&name_hit, hash_byte.wrapping_add(1));

        let mut rf = RankedFind::new(needle, prefer_name, None, &[]).expect("new");
        rf.push(hash_only_tag).expect("push hash");
        rf.push(name_only_tag).expect("push name");
        let (total, rows) = rf.finish();

        // Both match as Contains when the second hash doesn't accidentally equal needle.
        if total == 2 && rows[0].kind == MatchKind::Contains && rows[1].kind == MatchKind::Contains
        {
            if prefer_name {
                prop_assert!(!rows[0].is_hash_match);
                prop_assert!(rows[1].is_hash_match);
            } else {
                prop_assert!(rows[0].is_hash_match);
                prop_assert!(!rows[1].is_hash_match);
            }
        }
    }

    #[test]
    fn zero_and_count_windows_never_retain_rows(
        items in prop::collection::vec(("[a-z0-9]{1,12}", any::<u8>()), 0..=40),
        query in "[a-z0-9]{0,4}",
        prefer_name in any::<bool>(),
    ) {
        let mut unbounded = RankedFind::new(&query, prefer_name, None, &[]).expect("unbounded");
        let mut count_only =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[]).expect("count");
        let mut first_zero =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(0)), &[]).expect("first0");
        let mut last_zero =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Last(0)), &[]).expect("last0");

        for (name, hash_byte) in &items {
            unbounded.push(make_tag(name, *hash_byte)).expect("u");
            count_only.push(make_tag(name, *hash_byte)).expect("c");
            first_zero.push(make_tag(name, *hash_byte)).expect("f0");
            last_zero.push(make_tag(name, *hash_byte)).expect("l0");
        }

        let (u_total, _) = unbounded.finish();
        for (total, rows) in [count_only.finish(), first_zero.finish(), last_zero.finish()] {
            prop_assert_eq!(total, u_total);
            prop_assert!(rows.is_empty());
        }
    }

    #[test]
    fn query_and_exclude_matching_are_case_insensitive(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{1,12}", any::<u8>()), 0..=32),
        query in "[a-z]{1,4}",
        excl in "[a-z]{1,3}",
        prefer_name in any::<bool>(),
        limit in 1_u32..=16_u32,
    ) {
        let upper_q = query.to_ascii_uppercase();
        let lower_ex = vec![excl.clone()];
        let upper_ex = vec![excl.to_ascii_uppercase()];

        let mut rf_lower =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(limit)), &lower_ex)
                .expect("lower");
        let mut rf_upper =
            RankedFind::new(&upper_q, prefer_name, Some(FindWindow::First(limit)), &upper_ex)
                .expect("upper");

        for (name, hash_byte) in &items {
            rf_lower.push(make_tag(name, *hash_byte)).expect("l");
            rf_upper.push(make_tag(name, *hash_byte)).expect("u");
        }

        let (tl, rl) = rf_lower.finish();
        let (tu, ru) = rf_upper.finish();
        prop_assert_eq!(tl, tu);
        let project = |rows: Vec<id_sync::protocol::FindMatch>| -> Vec<(MatchKind, bool, String, [u8; 32])> {
            rows.into_iter()
                .map(|m| (m.kind, m.is_hash_match, m.name, *m.hash.as_bytes()))
                .collect()
        };
        prop_assert_eq!(project(rl), project(ru));
    }
}

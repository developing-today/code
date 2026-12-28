#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::protocol::ranked`].
//!
//! Covers [`FindWindow`] serde round-trips and row counts, [`MAX_FIND_ROWS`]
//! boundary enforcement, streaming equivalence against a full stable-sort
//! oracle, case-insensitivity and exclusion dominance, and zero-retention
//! window invariants.

use id_sync::protocol::match_kind;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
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
    fn find_window_rows_and_json_roundtrip_preserve_variants(
        tag in 0u8..3,
        n in any::<u32>(),
    ) {
        let window = match tag {
            0 => FindWindow::Count,
            1 => FindWindow::First(n),
            _ => FindWindow::Last(n),
        };
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(v) | FindWindow::Last(v) => v,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_string(&window).expect("FindWindow must serialize");
        let decoded: FindWindow =
            serde_json::from_str(&json).expect("FindWindow must deserialize");
        prop_assert_eq!(decoded, window);
        prop_assert_eq!(decoded.rows(), expected_rows);
    }

    #[test]
    fn ranked_find_new_enforces_max_find_rows_boundary(
        delta in 1u32..=10_000,
        within in 0u32..=MAX_FIND_ROWS,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(within)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(within)), &[]).is_ok());

        let over = MAX_FIND_ROWS.saturating_add(delta);
        let first_err = RankedFind::new("q", prefer_name, Some(FindWindow::First(over)), &[])
            .expect_err("First(>MAX_FIND_ROWS) must fail");
        prop_assert!(first_err.to_string().contains("4096"));

        let last_err = RankedFind::new("q", prefer_name, Some(FindWindow::Last(over)), &[])
            .expect_err("Last(>MAX_FIND_ROWS) must fail");
        prop_assert!(last_err.to_string().contains("4096"));
    }

    #[test]
    fn ranked_find_window_matches_stable_reference_oracle(
        items in prop::collection::vec((0u8..8, any::<u8>()), 0..96),
        query_idx in 0u8..4,
        prefer_name in any::<bool>(),
        limit in 0u32..=24,
        use_exclude in any::<bool>(),
    ) {
        let names = [
            "alpha",
            "ALPHA",
            "alpha-1",
            "pre-alpha",
            "beta",
            "gam-ba",
            "00",
            "zzz",
        ];
        let queries = ["alpha", "ALPHA", "ba", "00"];
        let query = queries[usize::from(query_idx)];
        let needle = query.to_lowercase();
        let exclude = if use_exclude {
            vec!["BA".to_owned()]
        } else {
            Vec::new()
        };

        let mut expected = Vec::new();
        for &(name_idx, hash_byte) in &items {
            let raw_name = names[usize::from(name_idx)];
            let lower = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
            let name_match = match_kind(&lower, &needle);
            let Some(kind) = name_match.or_else(|| match_kind(&hash_str, &needle)) else {
                continue;
            };
            if use_exclude && (lower.contains("ba") || hash_str.contains("ba")) {
                continue;
            }
            let is_hash_match = name_match.is_none();
            expected.push((kind, is_hash_match, raw_name, hash_byte));
        }
        expected.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];
        for window in windows {
            let mut finder =
                RankedFind::new(query, prefer_name, window, &exclude).expect("valid finder");
            for &(name_idx, hash_byte) in &items {
                finder
                    .push(make_tag(names[usize::from(name_idx)], hash_byte))
                    .expect("small rows fit in 8 MiB budget");
            }
            let (total, rows) = finder.finish();
            let expected_total = u64::try_from(expected.len()).unwrap_or(0);
            prop_assert_eq!(total, expected_total);

            let limit_usize = usize::try_from(limit).unwrap_or(usize::MAX);
            let slice = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(_)) => &expected[..expected.len().min(limit_usize)],
                Some(FindWindow::Last(_)) => &expected[expected.len().saturating_sub(limit_usize)..],
            };
            let actual: Vec<_> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), slice);
        }
    }

    #[test]
    fn ranked_find_case_insensitivity_and_exclusion_dominance(
        items in prop::collection::vec((0u8..6, any::<u8>()), 0..64),
        prefer_name in any::<bool>(),
        limit in 1u32..=16,
    ) {
        let names = ["Doc", "DOC-1", "my-doc", "skip-doc", "SKIP-DOC", "other"];

        let mut lower_finder = RankedFind::new(
            "doc",
            prefer_name,
            Some(FindWindow::First(limit)),
            &["skip".to_owned()],
        )
        .expect("lower finder");
        let mut upper_finder = RankedFind::new(
            "DOC",
            prefer_name,
            Some(FindWindow::First(limit)),
            &["SKIP".to_owned()],
        )
        .expect("upper finder");

        for &(idx, hash_byte) in &items {
            let tag = make_tag(names[usize::from(idx)], hash_byte);
            lower_finder
                .push(make_tag(names[usize::from(idx)], hash_byte))
                .expect("push lower");
            upper_finder.push(tag).expect("push upper");
        }

        let (total_l, rows_l) = lower_finder.finish();
        let (total_u, rows_u) = upper_finder.finish();
        prop_assert_eq!(total_l, total_u);
        prop_assert_eq!(rows_l.len(), rows_u.len());
        for (a, b) in rows_l.iter().zip(rows_u.iter()) {
            prop_assert_eq!(a.name.as_str(), b.name.as_str());
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
            prop_assert!(!a.name.to_lowercase().contains("skip"));
            prop_assert!(!a.hash.to_string().contains("skip"));
        }
    }

    #[test]
    fn ranked_find_count_and_zero_limit_never_retain_rows(
        items in prop::collection::vec((0u8..5, any::<u8>()), 0..64),
        prefer_name in any::<bool>(),
    ) {
        let names = ["x", "xy", "yx", "none", "X"];
        let mut unbounded = RankedFind::new("x", prefer_name, None, &[]).expect("unbounded");
        let mut count_only =
            RankedFind::new("x", prefer_name, Some(FindWindow::Count), &[]).expect("count");
        let mut first_zero =
            RankedFind::new("x", prefer_name, Some(FindWindow::First(0)), &[]).expect("first0");
        let mut last_zero =
            RankedFind::new("x", prefer_name, Some(FindWindow::Last(0)), &[]).expect("last0");

        for &(idx, hash_byte) in &items {
            let tag = make_tag(names[usize::from(idx)], hash_byte);
            unbounded
                .push(make_tag(names[usize::from(idx)], hash_byte))
                .expect("push unbounded");
            count_only
                .push(make_tag(names[usize::from(idx)], hash_byte))
                .expect("push count");
            first_zero
                .push(make_tag(names[usize::from(idx)], hash_byte))
                .expect("push first0");
            last_zero.push(tag).expect("push last0");
        }

        let (expected_total, _) = unbounded.finish();
        for (total, rows) in [count_only.finish(), first_zero.finish(), last_zero.finish()] {
            prop_assert_eq!(total, expected_total);
            prop_assert!(rows.is_empty());
        }
    }
}

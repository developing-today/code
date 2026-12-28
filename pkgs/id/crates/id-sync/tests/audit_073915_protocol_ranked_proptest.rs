//! Property-based tests for `id_sync::protocol::ranked`
//! (Run 147 audit, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

fn arb_tag_specs() -> impl Strategy<Value = Vec<(String, u8)>> {
    prop::collection::vec(("[a-zA-Z0-9_-]{1,12}", any::<u8>()), 0..=64)
}

proptest! {
    #[test]
    fn find_window_rows_and_json_round_trip(n in any::<u32>()) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        for win in [FindWindow::Count, FindWindow::First(n), FindWindow::Last(n)] {
            let json = serde_json::to_string(&win).unwrap();
            let parsed: FindWindow = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(parsed, win);
        }
    }

    #[test]
    fn window_row_limit_enforced_at_construction(
        valid in 0_u32..=MAX_FIND_ROWS,
        excess in 1_u32..=10_000,
    ) {
        prop_assert!(RankedFind::new("q", true, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(valid)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(valid)), &[]).is_ok());

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn count_and_zero_windows_report_exact_total_with_zero_rows(
        specs in arb_tag_specs(),
        query in "[a-zA-Z0-9]{0,3}",
        prefer_name in any::<bool>(),
    ) {
        let mut unbounded = RankedFind::new(&query, prefer_name, None, &[]).unwrap();
        let mut count_only =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[]).unwrap();
        let mut first_zero =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(0)), &[]).unwrap();
        let mut last_zero =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Last(0)), &[]).unwrap();

        for (name, b) in &specs {
            unbounded.push(make_tag(name, *b)).unwrap();
            count_only.push(make_tag(name, *b)).unwrap();
            first_zero.push(make_tag(name, *b)).unwrap();
            last_zero.push(make_tag(name, *b)).unwrap();
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_c, rows_c) = count_only.finish();
        let (total_f0, rows_f0) = first_zero.finish();
        let (total_l0, rows_l0) = last_zero.finish();

        prop_assert_eq!(total_all, u64::try_from(rows_all.len()).unwrap());
        prop_assert_eq!(total_c, total_all);
        prop_assert_eq!(total_f0, total_all);
        prop_assert_eq!(total_l0, total_all);
        prop_assert!(rows_c.is_empty());
        prop_assert!(rows_f0.is_empty());
        prop_assert!(rows_l0.is_empty());
    }

    #[test]
    fn first_and_last_windows_match_unbounded_prefix_and_suffix(
        specs in arb_tag_specs(),
        query in "[a-z0-9]{1,3}",
        prefer_name in any::<bool>(),
        limit in 0_u32..=20,
    ) {
        let mut unbounded = RankedFind::new(&query, prefer_name, None, &[]).unwrap();
        let mut first_w =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut last_w =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();

        for (name, b) in &specs {
            unbounded.push(make_tag(name, *b)).unwrap();
            first_w.push(make_tag(name, *b)).unwrap();
            last_w.push(make_tag(name, *b)).unwrap();
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_first, rows_first) = first_w.finish();
        let (total_last, rows_last) = last_w.finish();

        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);

        let k = usize::try_from(limit).unwrap().min(rows_all.len());
        let expected_first: Vec<_> = rows_all
            .iter()
            .take(k)
            .map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match))
            .collect();
        let actual_first: Vec<_> = rows_first
            .iter()
            .map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match))
            .collect();
        prop_assert_eq!(actual_first, expected_first);

        let expected_last: Vec<_> = rows_all
            .iter()
            .skip(rows_all.len().saturating_sub(k))
            .map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match))
            .collect();
        let actual_last: Vec<_> = rows_last
            .iter()
            .map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match))
            .collect();
        prop_assert_eq!(actual_last, expected_last);
    }

    #[test]
    fn case_insensitive_query_and_exclusions_filter_monotonically(
        specs in arb_tag_specs(),
        query in "[a-z]{1,3}",
        excl in "[a-z]{1,3}",
        prefer_name in any::<bool>(),
    ) {
        let lower_excl = vec![excl.clone()];
        let upper_excl = vec![excl.to_uppercase()];

        let mut no_excl = RankedFind::new(&query, prefer_name, None, &[]).unwrap();
        let mut with_lower = RankedFind::new(&query, prefer_name, None, &lower_excl).unwrap();
        let mut with_upper =
            RankedFind::new(&query.to_uppercase(), prefer_name, None, &upper_excl).unwrap();

        for (name, b) in &specs {
            no_excl.push(make_tag(name, *b)).unwrap();
            with_lower.push(make_tag(name, *b)).unwrap();
            with_upper.push(make_tag(name, *b)).unwrap();
        }

        let (total_unfiltered, _) = no_excl.finish();
        let (total_lower, rows_lower) = with_lower.finish();
        let (total_upper, rows_upper) = with_upper.finish();

        prop_assert!(total_lower <= total_unfiltered);
        prop_assert_eq!(total_lower, total_upper);
        prop_assert_eq!(rows_lower.len(), rows_upper.len());

        for (a, b) in rows_lower.iter().zip(rows_upper.iter()) {
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
            prop_assert!(!a.name.to_lowercase().contains(&excl));
            prop_assert!(!a.hash.to_string().contains(&excl));
        }
    }
}

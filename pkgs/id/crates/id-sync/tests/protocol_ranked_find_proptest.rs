#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::protocol::ranked`: window bounds,
//! `FindWindow::rows`, exclusion monotonicity, case-insensitivity, and
//! deterministic `First`/`Last`/`Count` invariants (Crate Audit 1A `id-sync`).

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, seed: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([seed; 32]),
    }
}

proptest! {
    /// `FindWindow::rows` maps `Count -> 0`, `First(n) -> n`, `Last(n) -> n`,
    /// and `RankedFind::new` rejects any window exceeding `MAX_FIND_ROWS`.
    #[test]
    fn find_window_rows_and_max_limit_enforcement(
        n in 0_u32..=MAX_FIND_ROWS,
        excess in 1_u32..10_000,
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(n)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", false, Some(FindWindow::Last(n)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Count), &[]).is_ok());

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", false, Some(FindWindow::Last(over)), &[]).is_err());
    }

    /// `RankedFind` is case-insensitive on the query needle, never returns more
    /// rows than `window.rows()`, and `FindWindow::Count` always returns the
    /// exact same total as unbounded search with zero retained rows.
    #[test]
    fn ranked_find_case_insensitivity_and_count_parity(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{1,16}", any::<u8>()), 0..64),
        query_lower in "[a-z]{1,4}",
        prefer_name in any::<bool>(),
        limit in 0_u32..24,
    ) {
        let query_upper = query_lower.to_ascii_uppercase();

        let mut unbounded_lower = RankedFind::new(&query_lower, prefer_name, None, &[]).unwrap();
        let mut unbounded_upper = RankedFind::new(&query_upper, prefer_name, None, &[]).unwrap();
        let mut count_only = RankedFind::new(&query_lower, prefer_name, Some(FindWindow::Count), &[]).unwrap();
        let mut first_win = RankedFind::new(&query_lower, prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut last_win = RankedFind::new(&query_lower, prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();

        for (name, seed) in &items {
            let t = make_tag(name, *seed);
            unbounded_lower.push(make_tag(name, *seed)).unwrap();
            unbounded_upper.push(make_tag(name, *seed)).unwrap();
            count_only.push(make_tag(name, *seed)).unwrap();
            first_win.push(make_tag(name, *seed)).unwrap();
            last_win.push(t).unwrap();
        }

        let (tot_l, rows_l) = unbounded_lower.finish();
        let (tot_u, rows_u) = unbounded_upper.finish();
        let (tot_c, rows_c) = count_only.finish();
        let (tot_f, rows_f) = first_win.finish();
        let (tot_b, rows_b) = last_win.finish();

        prop_assert_eq!(tot_l, tot_u);
        prop_assert_eq!(rows_l.len(), rows_u.len());
        prop_assert_eq!(tot_l, tot_c);
        prop_assert!(rows_c.is_empty());
        prop_assert_eq!(tot_l, tot_f);
        prop_assert_eq!(tot_l, tot_b);

        let expected_len = (tot_l as usize).min(limit as usize);
        prop_assert_eq!(rows_f.len(), expected_len);
        prop_assert_eq!(rows_b.len(), expected_len);

        // First(limit) matches prefix of unbounded; Last(limit) matches suffix.
        for (a, b) in rows_f.iter().zip(rows_l.iter().take(expected_len)) {
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
        }
        let skip = rows_l.len().saturating_sub(expected_len);
        for (a, b) in rows_b.iter().zip(rows_l.iter().skip(skip)) {
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
        }
    }

    /// Adding an exclusion filter can only decrease or preserve the total match
    /// count and guarantees no returned item name contains the excluded token
    /// (case-insensitively).
    #[test]
    fn ranked_find_exclusions_are_monotone_and_enforced(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{1,16}", any::<u8>()), 0..64),
        needle in "[a-z]{1,3}",
        excl in "[a-z]{1,3}",
        prefer_name in any::<bool>(),
    ) {
        let mut base = RankedFind::new(&needle, prefer_name, None, &[]).unwrap();
        let mut filtered = RankedFind::new(&needle, prefer_name, None, &[excl.to_ascii_uppercase()]).unwrap();

        for (name, seed) in &items {
            let t = make_tag(name, *seed);
            base.push(make_tag(name, *seed)).unwrap();
            filtered.push(t).unwrap();
        }

        let (base_total, _) = base.finish();
        let (filt_total, filt_rows) = filtered.finish();

        prop_assert!(filt_total <= base_total);
        for row in &filt_rows {
            prop_assert!(!row.name.to_lowercase().contains(&excl));
            prop_assert!(!row.hash.to_string().contains(&excl));
        }
    }
}

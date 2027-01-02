//! Property-based tests for `id_sync::protocol::ranked`.
//!
//! Covers `FindWindow::{Count, First, Last}` row-count bounds and
//! prefix/suffix consistency against unwindowed ranking, `MAX_FIND_ROWS`
//! enforcement, `excludes` filtering, and exact hash matching.
//!
//! Refs #10192, #10400, #20214, #4973, #5345.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, seed: u8) -> TagInfo {
    TagInfo {
        name: name.to_owned().into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([seed; 32]),
    }
}

fn is_excluded(name: &str, hash: &Hash, excludes: &[String]) -> bool {
    let name = name.to_lowercase();
    let hash = hash.to_string().to_lowercase();
    excludes.iter().any(|excluded| {
        let excluded = excluded.to_lowercase();
        name.contains(&excluded) || hash.contains(&excluded)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `FindWindow::Count` preserves the exact total match count while
    /// returning zero rows, and `First(k)` / `Last(k)` preserve total count
    /// and slice the unwindowed result consistently.
    #[test]
    fn prop_ranked_find_window_modes_and_slices(
        names in prop::collection::vec("[a-z]{1,6}(-[a-z0-9]{1,5})?", 0..=24),
        query in "[a-z]{1,3}",
        prefer_name in any::<bool>(),
        k in 0_u32..=32_u32,
    ) {

        let mut f_all = RankedFind::new(&query, prefer_name, None, &[])
            .map_err(|err| TestCaseError::fail(format!("RankedFind(None) failed: {err}")))?;
        let mut f_count =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[])
                .map_err(|err| TestCaseError::fail(format!("RankedFind(Count) failed: {err}")))?;
        let mut f_first =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(k)), &[])
                .map_err(|err| TestCaseError::fail(format!("RankedFind(First) failed: {err}")))?;
        let mut f_last =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Last(k)), &[])
                .map_err(|err| TestCaseError::fail(format!("RankedFind(Last) failed: {err}")))?;

        // TagInfo is not Clone; rebuild each tag deterministically per push.
        for (i, n) in names.iter().enumerate() {
            let seed = (i as u8).wrapping_add(1);
            f_all
                .push(make_tag(n, seed))
                .map_err(|err| TestCaseError::fail(format!("push(all) failed: {err}")))?;
            f_count
                .push(make_tag(n, seed))
                .map_err(|err| TestCaseError::fail(format!("push(count) failed: {err}")))?;
            f_first
                .push(make_tag(n, seed))
                .map_err(|err| TestCaseError::fail(format!("push(first) failed: {err}")))?;
            f_last
                .push(make_tag(n, seed))
                .map_err(|err| TestCaseError::fail(format!("push(last) failed: {err}")))?;
        }

        let (total_all, rows_all) = f_all.finish();
        let (total_count, rows_count) = f_count.finish();
        let (total_first, rows_first) = f_first.finish();
        let (total_last, rows_last) = f_last.finish();

        prop_assert_eq!(total_count, total_all);
        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);

        prop_assert!(rows_count.is_empty());
        prop_assert!(rows_all.len() <= MAX_FIND_ROWS as usize);
        let cap = (k as usize).min(MAX_FIND_ROWS as usize);
        prop_assert!(rows_first.len() <= cap);
        prop_assert!(rows_last.len() <= cap);

        let expected_first_len = rows_all.len().min(cap);
        let expected_first: Vec<String> = rows_all
            .iter()
            .take(expected_first_len)
            .map(|r| r.name.clone())
            .collect();
        let actual_first: Vec<String> = rows_first.iter().map(|r| r.name.clone()).collect();
        prop_assert_eq!(actual_first, expected_first);

        let expected_last_len = rows_all.len().min(cap);
        let expected_last: Vec<String> = rows_all
            .iter()
            .skip(rows_all.len().saturating_sub(expected_last_len))
            .map(|r| r.name.clone())
            .collect();
        let actual_last: Vec<String> = rows_last.iter().map(|r| r.name.clone()).collect();
        prop_assert_eq!(actual_last, expected_last);
    }

    /// Exclusion substrings matched in a tag name or hash are never returned,
    /// and exact hash queries surface the target tag with `is_hash_match == true`.
    #[test]
    fn prop_ranked_find_excludes_and_exact_hash_match(
        names in prop::collection::btree_set("[a-z]{2,8}", 1..=12),
        exclude_mask in any::<u16>(),
        target_seed in 1_u8..=250_u8,
    ) {
        let name_list: Vec<String> = names.into_iter().collect();
        let mut excludes = Vec::new();
        for (idx, name) in name_list.iter().enumerate() {
            if (exclude_mask & (1_u16 << (idx % 16))) != 0 {
                excludes.push(name.clone());
            }
        }

        let expected_remaining = name_list
            .iter()
            .enumerate()
            .filter(|(idx, name)| {
                let hash = Hash::from_bytes([(*idx as u8).wrapping_add(1); 32]);
                !is_excluded(name, &hash, &excludes)
            })
            .count() as u64;

        let mut finder = RankedFind::new("", true, None, &excludes)
            .map_err(|err| TestCaseError::fail(format!("RankedFind(excludes) failed: {err}")))?;
        for (idx, name) in name_list.iter().enumerate() {
            finder
                .push(make_tag(name, (idx as u8).wrapping_add(1)))
                .map_err(|err| TestCaseError::fail(format!("push failed: {err}")))?;
        }
        let (total, rows) = finder.finish();
        prop_assert_eq!(total, expected_remaining);
        for row in &rows {
            prop_assert!(!is_excluded(&row.name, &row.hash, &excludes));
        }

        // Exact hash lookup matches the tag with `is_hash_match == true`.
        let target_tag = make_tag("alpha-target", target_seed);
        let target_hash_str = target_tag.hash.to_string();
        let mut hash_finder = RankedFind::new(&target_hash_str, false, None, &[])
            .map_err(|err| TestCaseError::fail(format!("RankedFind(hash) failed: {err}")))?;
        hash_finder
            .push(target_tag)
            .map_err(|err| TestCaseError::fail(format!("push(target) failed: {err}")))?;
        let (h_total, h_rows) = hash_finder.finish();
        prop_assert_eq!(h_total, 1);
        prop_assert_eq!(h_rows.len(), 1);
        prop_assert!(h_rows[0].is_hash_match);
    }

    /// Over-cap windows are refused at construction, and the largest
    /// admissible window (`MAX_FIND_ROWS`) never overflows or exceeds
    /// `MAX_FIND_ROWS`.
    ///
    /// Production contract (protocol/ranked.rs `RankedFind::new`):
    /// windows larger than `MAX_FIND_ROWS` are rejected with
    /// "Find window exceeds 4096 rows" — the 4096-row cap is the
    /// designed bound, so `u32::MAX` is an error case, not a clamp case.
    #[test]
    fn prop_ranked_find_large_window_does_not_overflow(
        count in 0_usize..=16_usize,
    ) {
        let first_err = RankedFind::new("", true, Some(FindWindow::First(u32::MAX)), &[])
            .err()
            .map(|err| err.to_string());
        prop_assert_eq!(
            first_err.as_deref(),
            Some("Find window exceeds 4096 rows")
        );
        let last_err = RankedFind::new("", true, Some(FindWindow::Last(u32::MAX)), &[])
            .err()
            .map(|err| err.to_string());
        prop_assert_eq!(last_err.as_deref(), Some("Find window exceeds 4096 rows"));

        let mut f_first =
            RankedFind::new("", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[])
                .map_err(|err| TestCaseError::fail(format!("First(MAX_FIND_ROWS) failed: {err}")))?;
        let mut f_last =
            RankedFind::new("", true, Some(FindWindow::Last(MAX_FIND_ROWS)), &[])
                .map_err(|err| TestCaseError::fail(format!("Last(MAX_FIND_ROWS) failed: {err}")))?;
        for i in 0..count {
            // TagInfo is not Clone; rebuild the identical tag per finder.
            let seed = (i as u8).wrapping_add(1);
            let name = format!("item-{i:02}");
            f_first
                .push(make_tag(&name, seed))
                .map_err(|err| TestCaseError::fail(format!("push first failed: {err}")))?;
            f_last
                .push(make_tag(&name, seed))
                .map_err(|err| TestCaseError::fail(format!("push last failed: {err}")))?;
        }
        let (t1, r1) = f_first.finish();
        let (t2, r2) = f_last.finish();
        prop_assert_eq!(t1, count as u64);
        prop_assert_eq!(t2, count as u64);
        prop_assert_eq!(r1.len(), count.min(MAX_FIND_ROWS as usize));
        prop_assert_eq!(r2.len(), count.min(MAX_FIND_ROWS as usize));
    }
}

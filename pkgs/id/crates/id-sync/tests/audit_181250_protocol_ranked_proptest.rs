//! Property-based tests for `id_sync::protocol::ranked` (Crate Audit 1A).
//!
//! Verifies `FindWindow` bounds and postcard serialization round-trips,
//! exact equivalence between bounded `First`/`Last`/`Count` windows and slices
//! of unbounded `RankedFind` results, and exclusion filtering invariants.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn make_tag(name: &str, seed: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([seed; 32]),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn find_window_rows_serialization_and_limit_bounds(
        window in arb_window(),
        extra in 1_u32..=10_000_u32,
    ) {
        match window {
            FindWindow::Count => prop_assert_eq!(window.rows(), 0),
            FindWindow::First(n) | FindWindow::Last(n) => prop_assert_eq!(window.rows(), n),
        }

        let encoded = postcard::to_allocvec(&window)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded: FindWindow = postcard::from_bytes(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded, window);

        let over_limit = MAX_FIND_ROWS.saturating_add(extra);
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(over_limit)), &[]).is_err());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(over_limit)), &[]).is_err());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(MAX_FIND_ROWS)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Count), &[]).is_ok());
    }

    #[test]
    fn bounded_windows_match_unbounded_slices(
        items in prop::collection::vec(("[a-z0-9_-]{1,16}", any::<u8>()), 0..40),
        query in "[a-z0-9]{1,3}",
        prefer_name in any::<bool>(),
        limit in 0_u32..=20_u32,
    ) {
        let mut unbounded = RankedFind::new(&query, prefer_name, None, &[])
            .map_err(|err| TestCaseError::fail(format!("unbounded init failed: {err}")))?;
        let mut count_only = RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[])
            .map_err(|err| TestCaseError::fail(format!("count init failed: {err}")))?;
        let mut first_win =
            RankedFind::new(&query, prefer_name, Some(FindWindow::First(limit)), &[])
                .map_err(|err| TestCaseError::fail(format!("first init failed: {err}")))?;
        let mut last_win =
            RankedFind::new(&query, prefer_name, Some(FindWindow::Last(limit)), &[])
                .map_err(|err| TestCaseError::fail(format!("last init failed: {err}")))?;

        for (name, seed) in &items {
            unbounded
                .push(make_tag(name, *seed))
                .map_err(|err| TestCaseError::fail(format!("unbounded push failed: {err}")))?;
            count_only
                .push(make_tag(name, *seed))
                .map_err(|err| TestCaseError::fail(format!("count push failed: {err}")))?;
            first_win
                .push(make_tag(name, *seed))
                .map_err(|err| TestCaseError::fail(format!("first push failed: {err}")))?;
            last_win
                .push(make_tag(name, *seed))
                .map_err(|err| TestCaseError::fail(format!("last push failed: {err}")))?;
        }

        let (total_unb, rows_unb) = unbounded.finish();
        let (total_cnt, rows_cnt) = count_only.finish();
        let (total_first, rows_first) = first_win.finish();
        let (total_last, rows_last) = last_win.finish();

        prop_assert_eq!(total_cnt, total_unb);
        prop_assert!(rows_cnt.is_empty());
        prop_assert_eq!(total_first, total_unb);
        prop_assert_eq!(total_last, total_unb);

        let limit_usize = usize::try_from(limit)
            .map_err(|err| TestCaseError::fail(format!("limit conversion failed: {err}")))?;
        let keep = limit_usize.min(rows_unb.len());
        let expected_first: Vec<_> = rows_unb.iter().take(keep).cloned().collect();
        let expected_last: Vec<_> = rows_unb
            .iter()
            .skip(rows_unb.len().saturating_sub(keep))
            .cloned()
            .collect();

        // FindMatch has no PartialEq derive (protocol.rs:642-643); compare
        // the exact field projection (hash, name, kind, is_hash_match).
        let project = |rows: &[id_sync::protocol::FindMatch]| {
            rows.iter()
                .map(|r| (r.hash, r.name.clone(), r.kind, r.is_hash_match))
                .collect::<Vec<_>>()
        };
        prop_assert_eq!(project(&rows_first), project(&expected_first));
        prop_assert_eq!(project(&rows_last), project(&expected_last));
    }

    #[test]
    fn exclusions_remove_matching_tags_and_reduce_total(
        prefix in "[a-z]{2,6}",
        suffix in "[a-z]{2,6}",
        blocked in "[0-9]{2,4}",
        seed_a in any::<u8>(),
        seed_b in any::<u8>(),
    ) {
        let kept_name = format!("{prefix}-{suffix}");
        let excluded_name = format!("{prefix}-{blocked}-{suffix}");
        let excludes = vec![blocked];
        // Production exclusions match name OR hash substrings
        // (protocol/ranked.rs push: lower.contains(s) ||
        // hash.contains(s); production's own test uses the same rule).
        // The kept name is letters/dashes only, so it can never contain
        // the digit token; the kept row's hash string can, so premise
        // that draw out. The excluded row's name always contains the
        // token by construction.
        let kept_hash = Hash::from_bytes([seed_a; 32]).to_string();
        prop_assume!(!kept_hash.contains(&excludes[0]));

        let mut ranked = RankedFind::new(&prefix, true, Some(FindWindow::First(16)), &excludes)
            .map_err(|err| TestCaseError::fail(format!("init failed: {err}")))?;
        ranked
            .push(make_tag(&kept_name, seed_a))
            .map_err(|err| TestCaseError::fail(format!("push kept failed: {err}")))?;
        ranked
            .push(make_tag(&excluded_name, seed_b))
            .map_err(|err| TestCaseError::fail(format!("push excluded failed: {err}")))?;

        let (total, rows) = ranked.finish();
        prop_assert_eq!(total, 1);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].name.as_str(), kept_name.as_str());
    }
}

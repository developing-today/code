//! Run 63 property-based audit tests for `id_sync::protocol::ranked`.
//!
//! Covers:
//! - `FindWindow::rows()` and lossless `serde_json` + `postcard` round-trip serialization.
//! - `RankedFind::new()` boundary acceptance (`<= MAX_FIND_ROWS`) vs rejection (`> MAX_FIND_ROWS`).
//! - Full reference-oracle equivalence across `None`, `First(n)`, `Last(n)`, and `Count` windows,
//!   including case-insensitive queries, multi-term exclusions, name-over-hash precedence, and
//!   `prefer_name` tie-breaking.
//! - FIFO stability within identical rank and empty-query matching invariants.
//! - 8 MiB byte-budget enforcement rejecting oversized windows instead of silently truncating.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{MatchKind, match_kind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

fn find_window_strategy() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        any::<u32>().prop_map(FindWindow::First),
        any::<u32>().prop_map(FindWindow::Last),
    ]
}

proptest! {
    #[test]
    fn find_window_rows_and_serde_roundtrip(window in find_window_strategy()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_string(&window)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let from_json: FindWindow = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(from_json, window);

        let bytes = postcard::to_allocvec(&window)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let from_postcard: FindWindow = postcard::from_bytes(&bytes)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(from_postcard, window);
    }

    #[test]
    fn ranked_find_new_enforces_max_find_rows_boundary(
        valid_rows in 0u32..=MAX_FIND_ROWS,
        invalid_rows in (MAX_FIND_ROWS + 1)..=u32::MAX,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(valid_rows)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(valid_rows)), &[]).is_ok());

        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(invalid_rows)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(invalid_rows)), &[]).is_err());
    }

    #[test]
    fn ranked_find_matches_reference_oracle_across_windows_and_exclusions(
        items in proptest::collection::vec((0usize..10, any::<u8>()), 0..=80),
        query_idx in 0usize..5,
        prefer_name in any::<bool>(),
        limit in 0u32..=24,
        exclude_mask in 0u8..4,
    ) {
        let vocab = [
            "Alpha",
            "alpha-01",
            "pre-ALPHA-post",
            "BETA",
            "beta_gamma",
            "other",
            "00",
            "ff",
            "a",
            "",
        ];
        let queries = ["alpha", "ALPHA", "beta", "0", ""];
        let query = queries[query_idx];
        let needle = query.to_lowercase();

        let mut excludes = Vec::new();
        if (exclude_mask & 1) != 0 {
            excludes.push("GAMMA".to_owned());
        }
        if (exclude_mask & 2) != 0 {
            excludes.push("pre-".to_owned());
        }
        let lower_excludes: Vec<String> = excludes.iter().map(|s| s.to_lowercase()).collect();

        let mut expected: Vec<(MatchKind, bool, String, Hash)> = Vec::new();
        for &(name_idx, hash_byte) in &items {
            let raw_name = vocab[name_idx];
            let lower_name = raw_name.to_lowercase();
            let hash = Hash::from_bytes([hash_byte; 32]);
            let hash_str = hash.to_string();

            let name_match = match_kind(&lower_name, &needle);
            let chosen = if let Some(k) = name_match {
                Some((k, false))
            } else {
                match_kind(&hash_str, &needle).map(|k| (k, true))
            };
            let Some((kind, is_hash_match)) = chosen else {
                continue;
            };
            if lower_excludes
                .iter()
                .any(|ex| lower_name.contains(ex) || hash_str.contains(ex))
            {
                continue;
            }
            expected.push((kind, is_hash_match, raw_name.to_owned(), hash));
        }
        expected.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];

        for window in windows {
            let mut rf = RankedFind::new(query, prefer_name, window, &excludes)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            for &(name_idx, hash_byte) in &items {
                rf.push(make_tag(vocab[name_idx], hash_byte))
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            let (total, rows) = rf.finish();
            prop_assert_eq!(total, u64::try_from(expected.len()).unwrap_or(u64::MAX));

            let wanted = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(n)) => {
                    let take = usize::try_from(n).unwrap_or(usize::MAX).min(expected.len());
                    &expected[..take]
                }
                Some(FindWindow::Last(n)) => {
                    let take = usize::try_from(n).unwrap_or(usize::MAX);
                    &expected[expected.len().saturating_sub(take)..]
                }
            };

            let actual: Vec<(MatchKind, bool, String, Hash)> = rows
                .into_iter()
                .map(|m| (m.kind, m.is_hash_match, m.name, m.hash))
                .collect();
            prop_assert_eq!(actual.as_slice(), wanted);
        }
    }

    #[test]
    fn ranked_find_preserves_fifo_order_within_equal_rank(
        count in 1usize..=40,
        limit in 0u32..=20,
        prefer_name in any::<bool>(),
    ) {
        let mut unbounded = RankedFind::new("prefix-", prefer_name, None, &[])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut first = RankedFind::new("prefix-", prefer_name, Some(FindWindow::First(limit)), &[])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut last = RankedFind::new("prefix-", prefer_name, Some(FindWindow::Last(limit)), &[])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut all_names = Vec::with_capacity(count);
        for idx in 0..count {
            let name = format!("prefix-{idx:03}");
            all_names.push(name.clone());
            let b = u8::try_from(idx % 256).unwrap_or(0);
            unbounded.push(make_tag(&name, b)).map_err(|e| TestCaseError::fail(e.to_string()))?;
            first.push(make_tag(&name, b)).map_err(|e| TestCaseError::fail(e.to_string()))?;
            last.push(make_tag(&name, b)).map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let (u_total, u_rows) = unbounded.finish();
        let (f_total, f_rows) = first.finish();
        let (l_total, l_rows) = last.finish();

        let expected_total = u64::try_from(count).unwrap_or(u64::MAX);
        prop_assert_eq!(u_total, expected_total);
        prop_assert_eq!(f_total, expected_total);
        prop_assert_eq!(l_total, expected_total);

        let u_names: Vec<String> = u_rows.into_iter().map(|m| m.name).collect();
        let f_names: Vec<String> = f_rows.into_iter().map(|m| m.name).collect();
        let l_names: Vec<String> = l_rows.into_iter().map(|m| m.name).collect();

        let lim = usize::try_from(limit).unwrap_or(usize::MAX);
        prop_assert_eq!(u_names.as_slice(), all_names.as_slice());
        prop_assert_eq!(f_names.as_slice(), &all_names[..all_names.len().min(lim)]);
        prop_assert_eq!(l_names.as_slice(), &all_names[all_names.len().saturating_sub(lim)..]);
    }
}

#[test]
fn ranked_find_byte_budget_rejects_oversized_bounded_window() -> anyhow::Result<()> {
    let mut scan = RankedFind::new("", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[])?;
    let big_name = "a".repeat(4096);
    let mut rejected = false;
    for _ in 0..MAX_FIND_ROWS {
        if let Err(err) = scan.push(make_tag(&big_name, 1)) {
            assert!(err.to_string().contains("8 MiB"));
            rejected = true;
            break;
        }
    }
    assert!(
        rejected,
        "expected 8 MiB window byte budget to reject oversized window"
    );
    Ok(())
}

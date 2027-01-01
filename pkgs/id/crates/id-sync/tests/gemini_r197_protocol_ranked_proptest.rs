//! Property-based tests for `id_sync::protocol::ranked` windowing, ranking,
//! exclusion, and serde invariants (Run 197, Refs #4973).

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

fn find_window_strategy() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::First),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::Last),
    ]
}

#[test]
fn max_find_rows_matches_documented_cap() {
    assert_eq!(MAX_FIND_ROWS, 4096);
}

proptest! {
    #[test]
    fn find_window_rows_and_wire_roundtrips(window in find_window_strategy()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_string(&window)
            .map_err(|e| TestCaseError::fail(format!("json encode failed: {e}")))?;
        let from_json: FindWindow = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("json decode failed: {e}")))?;
        prop_assert_eq!(from_json, window);

        let wire = postcard::to_allocvec(&window)
            .map_err(|e| TestCaseError::fail(format!("postcard encode failed: {e}")))?;
        let from_wire: FindWindow = postcard::from_bytes(&wire)
            .map_err(|e| TestCaseError::fail(format!("postcard decode failed: {e}")))?;
        prop_assert_eq!(from_wire, window);
    }

    #[test]
    fn new_enforces_max_find_rows_boundary(
        prefer_name in any::<bool>(),
        extra in 1u32..=10_000u32,
        ok_limit in 0u32..=MAX_FIND_ROWS,
    ) {
        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(ok_limit)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(ok_limit)), &[]).is_ok());

        let over = MAX_FIND_ROWS.saturating_add(extra);
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn first_last_and_count_windows_match_unbounded_slices(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{1,10}", any::<u8>()), 0..80),
        query in "[a-zA-Z0-9]{1,3}",
        prefer_name in any::<bool>(),
        limit in 0u32..=32u32,
        exclude_token in prop::option::of("[a-zA-Z]{2,3}"),
    ) {
        let excludes: Vec<String> = exclude_token.into_iter().collect();

        let mut unbounded = RankedFind::new(&query, prefer_name, None, &excludes)
            .map_err(|e| TestCaseError::fail(format!("unbounded new failed: {e:#}")))?;
        let mut first = RankedFind::new(&query, prefer_name, Some(FindWindow::First(limit)), &excludes)
            .map_err(|e| TestCaseError::fail(format!("first new failed: {e:#}")))?;
        let mut last = RankedFind::new(&query, prefer_name, Some(FindWindow::Last(limit)), &excludes)
            .map_err(|e| TestCaseError::fail(format!("last new failed: {e:#}")))?;
        let mut count = RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &excludes)
            .map_err(|e| TestCaseError::fail(format!("count new failed: {e:#}")))?;

        for (name, hash_byte) in &items {
            unbounded
                .push(make_tag(name, *hash_byte))
                .map_err(|e| TestCaseError::fail(format!("unbounded push failed: {e:#}")))?;
            first
                .push(make_tag(name, *hash_byte))
                .map_err(|e| TestCaseError::fail(format!("first push failed: {e:#}")))?;
            last
                .push(make_tag(name, *hash_byte))
                .map_err(|e| TestCaseError::fail(format!("last push failed: {e:#}")))?;
            count
                .push(make_tag(name, *hash_byte))
                .map_err(|e| TestCaseError::fail(format!("count push failed: {e:#}")))?;
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_first, rows_first) = first.finish();
        let (total_last, rows_last) = last.finish();
        let (total_count, rows_count) = count.finish();

        prop_assert_eq!(total_all, rows_all.len() as u64);
        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);
        prop_assert_eq!(total_count, total_all);
        prop_assert!(rows_count.is_empty());

        let key_all: Vec<_> = rows_all
            .iter()
            .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash))
            .collect();
        let key_first: Vec<_> = rows_first
            .iter()
            .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash))
            .collect();
        let key_last: Vec<_> = rows_last
            .iter()
            .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash))
            .collect();

        let cap = limit as usize;
        prop_assert_eq!(key_first.as_slice(), &key_all[..key_all.len().min(cap)]);
        prop_assert_eq!(
            key_last.as_slice(),
            &key_all[key_all.len().saturating_sub(cap)..]
        );

        // Output ordering must be monotonically non-decreasing by (kind, is_hash_match == prefer_name).
        for pair in rows_all.windows(2) {
            let lhs = (pair[0].kind, pair[0].is_hash_match == prefer_name);
            let rhs = (pair[1].kind, pair[1].is_hash_match == prefer_name);
            prop_assert!(lhs <= rhs);
        }

        // Case-insensitive exclusions must never appear in retained rows.
        for excl in &excludes {
            let needle = excl.to_lowercase();
            for row in &rows_all {
                prop_assert!(!row.name.to_lowercase().contains(&needle));
                prop_assert!(!row.hash.to_string().contains(&needle));
            }
        }
    }
}

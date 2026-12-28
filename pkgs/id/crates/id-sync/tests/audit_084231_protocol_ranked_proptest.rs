#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::protocol::ranked`] (Run 124).
//!
//! Covers `FindWindow` row-bound calculation, postcard/JSON serde round-trips,
//! `MAX_FIND_ROWS` admission enforcement, and `RankedFind` consistency across
//! unbounded, `Count`, `First`, and `Last` windows with case-insensitive
//! queries and local exclusions.
//!
//! Refs #4406, #25105.

use id_sync::protocol::FindMatch;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn row_keys(rows: &[FindMatch]) -> Vec<(String, Hash)> {
    // FindMatch has no PartialEq in the current production API; the ranked
    // rows are identified by (name, hash) in order.
    rows.iter().map(|r| (r.name.clone(), r.hash)).collect()
}

fn make_tag(name: &str, byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([byte; 32]),
    }
}

proptest! {
    #[test]
    fn find_window_rows_serde_roundtrip_and_max_rows_gate(
        variant in 0u8..3u8,
        n in any::<u32>(),
    ) {
        let window = match variant {
            0 => FindWindow::Count,
            1 => FindWindow::First(n),
            _ => FindWindow::Last(n),
        };
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(v) | FindWindow::Last(v) => v,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        // Postcard round-trip.
        let encoded = postcard::to_allocvec(&window).unwrap();
        let decoded: FindWindow = postcard::from_bytes(&encoded).unwrap();
        prop_assert_eq!(decoded, window);

        // JSON round-trip.
        let json = serde_json::to_string(&window).unwrap();
        let from_json: FindWindow = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(from_json, window);

        // RankedFind::new enforces MAX_FIND_ROWS ceiling.
        let created = RankedFind::new("query", true, Some(window), &[]);
        if expected_rows <= MAX_FIND_ROWS {
            prop_assert!(created.is_ok());
        } else {
            prop_assert!(created.is_err());
        }
    }

    #[test]
    fn ranked_find_windows_exclusions_and_case_insensitivity(
        entries in prop::collection::vec(("[a-zA-Z0-9_-]{1,12}", any::<u8>()), 0..80),
        needle in "[a-z]{1,3}",
        excl in prop::option::of("[a-z]{1,3}"),
        prefer_name in any::<bool>(),
        limit in 0u32..=24,
    ) {
        let exclude_vec: Vec<String> = excl.into_iter().collect();

        let mut unbounded = RankedFind::new(&needle, prefer_name, None, &exclude_vec).unwrap();
        let mut unbounded_upper =
            RankedFind::new(&needle.to_uppercase(), prefer_name, None, &exclude_vec).unwrap();
        let mut count_only =
            RankedFind::new(&needle, prefer_name, Some(FindWindow::Count), &exclude_vec).unwrap();
        let mut first_win =
            RankedFind::new(&needle, prefer_name, Some(FindWindow::First(limit)), &exclude_vec)
                .unwrap();
        let mut last_win =
            RankedFind::new(&needle, prefer_name, Some(FindWindow::Last(limit)), &exclude_vec)
                .unwrap();

        for (name, byte) in &entries {
            unbounded.push(make_tag(name, *byte)).unwrap();
            unbounded_upper.push(make_tag(name, *byte)).unwrap();
            count_only.push(make_tag(name, *byte)).unwrap();
            first_win.push(make_tag(name, *byte)).unwrap();
            last_win.push(make_tag(name, *byte)).unwrap();
        }

        let (tot_all, rows_all) = unbounded.finish();
        let (tot_upper, rows_upper) = unbounded_upper.finish();
        let (tot_count, rows_count) = count_only.finish();
        let (tot_first, rows_first) = first_win.finish();
        let (tot_last, rows_last) = last_win.finish();

        // All modes agree on total match count and case-insensitive query yields identical rows.
        prop_assert_eq!(tot_all, rows_all.len() as u64);
        prop_assert_eq!(tot_upper, tot_all);
        prop_assert_eq!(tot_count, tot_all);
        prop_assert_eq!(tot_first, tot_all);
        prop_assert_eq!(tot_last, tot_all);
        prop_assert_eq!(row_keys(&rows_upper), row_keys(&rows_all));

        // Window slicing matches exact prefix/suffix of unbounded ranked output.
        prop_assert!(rows_count.is_empty());
        let lim = limit as usize;
        prop_assert_eq!(row_keys(&rows_first), row_keys(&rows_all[..rows_all.len().min(lim)]));
        prop_assert_eq!(
            row_keys(&rows_last),
            row_keys(&rows_all[rows_all.len().saturating_sub(lim)..])
        );

        // Exclusions remove matching names and hashes (case-insensitively).
        for ex in &exclude_vec {
            let ex_lower = ex.to_lowercase();
            for row in &rows_all {
                prop_assert!(!row.name.to_lowercase().contains(&ex_lower));
                prop_assert!(!row.hash.to_string().contains(&ex_lower));
            }
        }
    }
}

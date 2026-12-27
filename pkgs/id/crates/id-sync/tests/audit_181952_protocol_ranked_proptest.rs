//! Property-based tests for `id_sync::protocol::ranked` (Crate Audit 1A, Run 20261227-181952).
//!
//! Covers `FindWindow::rows` arithmetic, `MAX_FIND_ROWS` boundary enforcement,
//! exact prefix (`First(n)`) and suffix (`Last(n)`) equivalence with unbounded
//! scans, `Count` zero-retention total accounting, case-insensitive exclusion
//! filtering, and rank monotonicity in returned rows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn tag_corpus_strategy() -> impl Strategy<Value = Vec<(String, u8)>> {
    let names = prop_oneof![
        Just("sync".to_owned()),
        Just("SYNC-top".to_owned()),
        Just("pre-sync-post".to_owned()),
        Just("sync_item".to_owned()),
        Just("unrelated".to_owned()),
        Just("drop-sync".to_owned()),
        Just("zz-sync".to_owned()),
    ];
    prop::collection::vec((names, any::<u8>()), 0..=48)
}

proptest! {
    #[test]
    fn find_window_rows_and_max_find_rows_boundary(
        n in 0u32..=MAX_FIND_ROWS,
        over in 1u32..=1_000,
        prefer_name in any::<bool>(),
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        prop_assert!(RankedFind::new("sync", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("sync", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("sync", prefer_name, Some(FindWindow::First(n)), &[]).is_ok());
        prop_assert!(RankedFind::new("sync", prefer_name, Some(FindWindow::Last(n)), &[]).is_ok());

        let too_large = MAX_FIND_ROWS.saturating_add(over);
        prop_assert!(RankedFind::new("sync", prefer_name, Some(FindWindow::First(too_large)), &[]).is_err());
        prop_assert!(RankedFind::new("sync", prefer_name, Some(FindWindow::Last(too_large)), &[]).is_err());
    }

    #[test]
    fn bounded_first_last_and_count_match_unbounded_oracle(
        corpus in tag_corpus_strategy(),
        prefer_name in any::<bool>(),
        limit in 0u32..=20,
        use_exclude in any::<bool>(),
    ) {
        let excludes: Vec<String> = if use_exclude {
            vec!["DROP".to_owned()]
        } else {
            Vec::new()
        };

        let mut unbounded = RankedFind::new("SYNC", prefer_name, None, &excludes).unwrap();
        let mut count_only = RankedFind::new("SYNC", prefer_name, Some(FindWindow::Count), &excludes).unwrap();
        let mut first_n = RankedFind::new("SYNC", prefer_name, Some(FindWindow::First(limit)), &excludes).unwrap();
        let mut last_n = RankedFind::new("SYNC", prefer_name, Some(FindWindow::Last(limit)), &excludes).unwrap();

        for (name, h) in &corpus {
            unbounded.push(make_tag(name, *h)).unwrap();
            count_only.push(make_tag(name, *h)).unwrap();
            first_n.push(make_tag(name, *h)).unwrap();
            last_n.push(make_tag(name, *h)).unwrap();
        }

        let (total_all, all_rows) = unbounded.finish();
        let (total_count, count_rows) = count_only.finish();
        let (total_first, first_rows) = first_n.finish();
        let (total_last, last_rows) = last_n.finish();

        prop_assert_eq!(total_all, all_rows.len() as u64);
        prop_assert_eq!(total_count, total_all);
        prop_assert!(count_rows.is_empty());
        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);

        let keep = (limit as usize).min(all_rows.len());
        prop_assert_eq!(first_rows.len(), keep);
        prop_assert_eq!(last_rows.len(), keep);

        let expected_first: Vec<(&str, _)> = all_rows[..keep].iter().map(|r| (r.name.as_str(), r.hash)).collect();
        let got_first: Vec<(&str, _)> = first_rows.iter().map(|r| (r.name.as_str(), r.hash)).collect();
        prop_assert_eq!(got_first, expected_first);

        let start = all_rows.len() - keep;
        let expected_last: Vec<(&str, _)> = all_rows[start..].iter().map(|r| (r.name.as_str(), r.hash)).collect();
        let got_last: Vec<(&str, _)> = last_rows.iter().map(|r| (r.name.as_str(), r.hash)).collect();
        prop_assert_eq!(got_last, expected_last);

        // Excluded substrings must never appear in any retained row.
        if use_exclude {
            for row in &all_rows {
                prop_assert!(!row.name.to_lowercase().contains("drop"));
            }
        }
    }

    #[test]
    fn returned_rows_are_monotonically_non_decreasing_in_rank(
        corpus in tag_corpus_strategy(),
        prefer_name in any::<bool>(),
    ) {
        let mut finder = RankedFind::new("sync", prefer_name, None, &[]).unwrap();
        for (name, h) in &corpus {
            finder.push(make_tag(name, *h)).unwrap();
        }
        let (_, rows) = finder.finish();
        let ranks: Vec<usize> = rows
            .iter()
            .map(|r| (r.kind as usize) * 2 + usize::from(r.is_hash_match == prefer_name))
            .collect();
        for pair in ranks.windows(2) {
            prop_assert!(pair[0] <= pair[1]);
        }
    }
}

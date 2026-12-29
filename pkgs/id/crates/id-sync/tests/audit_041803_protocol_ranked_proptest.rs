#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::protocol::ranked` (Refs #4406, #25105).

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

fn sample_name(idx: u8) -> &'static str {
    match idx % 8 {
        0 => "alpha",
        1 => "ALPHA",
        2 => "alpha-doc",
        3 => "my-alpha-file",
        4 => "beta",
        5 => "gamma-exclude",
        6 => "delta-alpha-exclude",
        _ => "unrelated",
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn find_window_rows_and_oversized_window_rejection(
        n in 0_u32..=MAX_FIND_ROWS,
        excess in 1_u32..=10_000,
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::First(n)), &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::Last(n)), &[]).is_ok());

        let too_big = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::First(too_big)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", true, Some(FindWindow::Last(too_big)), &[]).is_err());
    }

    #[test]
    fn bounded_windows_agree_exactly_with_unbounded_ranked_slices(
        items in prop::collection::vec((0_u8..8, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0_u32..24,
        use_exclude in any::<bool>(),
    ) {
        let exclude = if use_exclude {
            vec!["EXCLUDE".to_owned()]
        } else {
            Vec::new()
        };

        let mut full = RankedFind::new("alpha", prefer_name, None, &exclude).unwrap();
        let mut count_only =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude).unwrap();
        let mut last =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &exclude).unwrap();

        for &(name_idx, hash_byte) in &items {
            let name = sample_name(name_idx);
            full.push(make_tag(name, hash_byte)).unwrap();
            count_only.push(make_tag(name, hash_byte)).unwrap();
            first.push(make_tag(name, hash_byte)).unwrap();
            last.push(make_tag(name, hash_byte)).unwrap();
        }

        let (total_full, rows_full) = full.finish();
        let (total_count, rows_count) = count_only.finish();
        let (total_first, rows_first) = first.finish();
        let (total_last, rows_last) = last.finish();

        prop_assert_eq!(total_full, rows_full.len() as u64);
        prop_assert_eq!(total_count, total_full);
        prop_assert!(rows_count.is_empty());
        prop_assert_eq!(total_first, total_full);
        prop_assert_eq!(total_last, total_full);

        let k = (limit as usize).min(rows_full.len());
        prop_assert_eq!(format!("{rows_first:?}"), format!("{:?}", &rows_full[..k]));
        prop_assert_eq!(format!("{rows_last:?}"), format!("{:?}", &rows_full[rows_full.len() - k..]));
    }

    #[test]
    fn rank_ordering_is_monotone_and_exclusions_remove_all_matching_entries(
        items in prop::collection::vec((0_u8..8, any::<u8>()), 0..80),
        prefer_name in any::<bool>(),
    ) {
        let exclude = vec!["exclude".to_owned()];
        let mut finder = RankedFind::new("a", prefer_name, None, &exclude).unwrap();
        for &(name_idx, hash_byte) in &items {
            finder.push(make_tag(sample_name(name_idx), hash_byte)).unwrap();
        }
        let (total, rows) = finder.finish();
        prop_assert_eq!(total, rows.len() as u64);

        let mut prev_rank: Option<usize> = None;
        for row in &rows {
            let lower = row.name.to_lowercase();
            let hash_str = row.hash.to_string();
            prop_assert!(!lower.contains("exclude"));
            prop_assert!(!hash_str.contains("exclude"));

            if row.is_hash_match {
                prop_assert_eq!(match_kind(&lower, "a"), None);
                prop_assert_eq!(match_kind(&hash_str, "a"), Some(row.kind));
            } else {
                prop_assert_eq!(match_kind(&lower, "a"), Some(row.kind));
            }

            let rank = (row.kind as usize) * 2 + usize::from(row.is_hash_match == prefer_name);
            if let Some(prev) = prev_rank {
                prop_assert!(rank >= prev);
            }
            prev_rank = Some(rank);
        }
    }

    #[test]
    fn find_window_serde_round_trip(
        window in prop_oneof![
            Just(FindWindow::Count),
            any::<u32>().prop_map(FindWindow::First),
            any::<u32>().prop_map(FindWindow::Last),
        ],
    ) {
        let json = serde_json::to_string(&window).unwrap();
        let decoded: FindWindow = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, window);
    }
}

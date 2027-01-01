//! Property-based tests for `id_sync::protocol::ranked` (Run 211 audit, Refs #4406 #4973).

#![forbid(unsafe_code)]

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const SAMPLE_NAMES: [&str; 8] = [
    "alpha",
    "ALPHA",
    "alpha-beta",
    "pre-alpha",
    "beta",
    "gamma-alpha-tail",
    "delta",
    "ALPH",
];

fn make_tag(name: &str, byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([byte; 32]),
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
    #[test]
    fn find_window_rows_and_serde_roundtrip(window in arb_window()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let Ok(json) = serde_json::to_string(&window) else {
            return Err(TestCaseError::fail("FindWindow JSON serialization failed"));
        };
        let Ok(from_json) = serde_json::from_str::<FindWindow>(&json) else {
            return Err(TestCaseError::fail("FindWindow JSON deserialization failed"));
        };
        prop_assert_eq!(from_json, window);

        let Ok(bytes) = postcard::to_allocvec(&window) else {
            return Err(TestCaseError::fail("FindWindow postcard serialization failed"));
        };
        let Ok(from_postcard) = postcard::from_bytes::<FindWindow>(&bytes) else {
            return Err(TestCaseError::fail("FindWindow postcard deserialization failed"));
        };
        prop_assert_eq!(from_postcard, window);
    }

    #[test]
    fn ranked_find_new_enforces_max_find_rows_bound(
        over in (MAX_FIND_ROWS + 1)..=u32::MAX,
        within in 0_u32..=MAX_FIND_ROWS,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("alpha", prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::First(within)), &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(within)), &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn bounded_windows_match_exact_slices_of_unbounded_ranked_order(
        items in prop::collection::vec((0_usize..SAMPLE_NAMES.len(), any::<u8>()), 0..64),
        prefer_name in any::<bool>(),
        limit in 0_u32..24_u32,
        exclude_beta in any::<bool>(),
    ) {
        let exclude: Vec<String> = if exclude_beta {
            vec!["BETA".to_owned()]
        } else {
            Vec::new()
        };

        let Ok(mut unbounded) = RankedFind::new("AlPhA", prefer_name, None, &exclude) else {
            return Err(TestCaseError::fail("unbounded RankedFind::new failed"));
        };
        let Ok(mut first_scan) = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude) else {
            return Err(TestCaseError::fail("First RankedFind::new failed"));
        };
        let Ok(mut last_scan) = RankedFind::new("ALPHA", prefer_name, Some(FindWindow::Last(limit)), &exclude) else {
            return Err(TestCaseError::fail("Last RankedFind::new failed"));
        };
        let Ok(mut count_scan) = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude) else {
            return Err(TestCaseError::fail("Count RankedFind::new failed"));
        };

        for &(idx, byte) in &items {
            let name = SAMPLE_NAMES[idx];
            if unbounded.push(make_tag(name, byte)).is_err()
                || first_scan.push(make_tag(name, byte)).is_err()
                || last_scan.push(make_tag(name, byte)).is_err()
                || count_scan.push(make_tag(name, byte)).is_err()
            {
                return Err(TestCaseError::fail("RankedFind::push unexpectedly failed"));
            }
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_first, rows_first) = first_scan.finish();
        let (total_last, rows_last) = last_scan.finish();
        let (total_count, rows_count) = count_scan.finish();

        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);
        prop_assert_eq!(total_count, total_all);
        prop_assert_eq!(usize::try_from(total_all), Ok(rows_all.len()));
        prop_assert!(rows_count.is_empty());

        let limit_usize = usize::try_from(limit).unwrap_or(usize::MAX);
        let expected_first_len = rows_all.len().min(limit_usize);
        prop_assert_eq!(rows_first.len(), expected_first_len);
        for (a, b) in rows_first.iter().zip(rows_all.iter().take(expected_first_len)) {
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
        }

        let expected_last_start = rows_all.len().saturating_sub(limit_usize);
        prop_assert_eq!(rows_last.len(), rows_all.len() - expected_last_start);
        for (a, b) in rows_last.iter().zip(rows_all.iter().skip(expected_last_start)) {
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
        }

        if exclude_beta {
            for m in &rows_all {
                prop_assert!(!m.name.to_lowercase().contains("beta"));
                prop_assert!(!m.hash.to_string().contains("beta"));
            }
        }
    }
}

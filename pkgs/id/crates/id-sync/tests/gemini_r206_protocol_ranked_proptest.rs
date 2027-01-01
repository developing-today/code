//! Property-based audit suite for `id_sync::protocol::ranked`
//! (Run 206, Refs #4406).
//!
//! Covers:
//! - `FindWindow::rows` and `MAX_FIND_ROWS` admission/rejection boundaries.
//! - `RankedFind` streaming equivalence against a full stable reference sort across
//!   `None`, `First(n)`, `Last(n)`, and `Count` windows, `prefer_name` toggles,
//!   case-insensitive matching, and local exclusion filtering.
//! - Name-match priority over hash-match classification and `FindWindow` postcard/JSON
//!   round-trip stability.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{FindMatch, match_kind};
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

fn arb_window() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        (0_u32..=MAX_FIND_ROWS).prop_map(FindWindow::First),
        (0_u32..=MAX_FIND_ROWS).prop_map(FindWindow::Last),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn find_window_rows_and_serde_roundtrip(window in arb_window()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let encoded = serde_json::to_string(&window)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;
        let decoded: FindWindow = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("json decode failed: {err}")))?;
        prop_assert_eq!(decoded, window);

        let ok_scan = RankedFind::new("a", true, Some(window), &[]);
        prop_assert!(ok_scan.is_ok());
    }

    #[test]
    fn ranked_find_rejects_windows_above_max_find_rows(
        excess in 1_u32..=10_000_u32,
        use_first in any::<bool>(),
        prefer_name in any::<bool>(),
    ) {
        let limit = MAX_FIND_ROWS.saturating_add(excess);
        let window = if use_first {
            FindWindow::First(limit)
        } else {
            FindWindow::Last(limit)
        };
        let res = RankedFind::new("needle", prefer_name, Some(window), &[]);
        prop_assert!(res.is_err());
    }

    #[test]
    fn streaming_ranked_find_matches_reference_stable_sort(
        items in prop::collection::vec((0_usize..8_usize, any::<u8>()), 0..=120),
        prefer_name in any::<bool>(),
        limit in 0_u32..=32_u32,
        use_exclude in any::<bool>(),
    ) {
        let corpus = [
            "Alpha",
            "alpha-01",
            "x-alpha-y",
            "BETA",
            "skip-alpha",
            "gamma",
            "ALPHA",
            "delta-skip",
        ];
        let exclude = if use_exclude {
            vec!["SKIP".to_owned()]
        } else {
            Vec::new()
        };

        let mut expected = Vec::new();
        for &(idx, hb) in &items {
            let raw_name = corpus[idx];
            let lower = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([hb; 32]).to_string();
            let name_m = match_kind(&lower, "alpha");
            let hash_m = if name_m.is_none() {
                match_kind(&hash_str, "alpha")
            } else {
                None
            };
            let Some(kind) = name_m.or(hash_m) else {
                continue;
            };
            if use_exclude && (lower.contains("skip") || hash_str.contains("skip")) {
                continue;
            }
            let is_hash_match = name_m.is_none();
            expected.push((kind, is_hash_match, raw_name.to_owned(), hb));
        }
        expected.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];

        for window in windows {
            let mut finder = RankedFind::new("AlPhA", prefer_name, window, &exclude)
                .map_err(|err| TestCaseError::fail(format!("RankedFind::new failed: {err}")))?;
            for &(idx, hb) in &items {
                finder
                    .push(make_tag(corpus[idx], hb))
                    .map_err(|err| TestCaseError::fail(format!("push failed: {err}")))?;
            }
            let (total, rows) = finder.finish();
            prop_assert_eq!(total, expected.len() as u64);

            let wanted = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(n)) => &expected[..expected.len().min(n as usize)],
                Some(FindWindow::Last(n)) => {
                    &expected[expected.len().saturating_sub(n as usize)..]
                }
            };

            let actual: Vec<_> = rows
                .iter()
                .map(|m: &FindMatch| (m.kind, m.is_hash_match, m.name.clone(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), wanted);
        }
    }

    #[test]
    fn case_insensitive_query_and_exclusion_invariance(
        items in prop::collection::vec(("[A-Za-z0-9_-]{1,16}", any::<u8>()), 0..=64),
        prefer_name in any::<bool>(),
        limit in 1_u32..=16_u32,
    ) {
        let mut lower_finder = RankedFind::new(
            "abc",
            prefer_name,
            Some(FindWindow::First(limit)),
            &["xyz".to_owned()],
        )
        .map_err(|err| TestCaseError::fail(format!("lower init failed: {err}")))?;
        let mut upper_finder = RankedFind::new(
            "ABC",
            prefer_name,
            Some(FindWindow::First(limit)),
            &["XYZ".to_owned()],
        )
        .map_err(|err| TestCaseError::fail(format!("upper init failed: {err}")))?;

        for (name, hb) in &items {
            lower_finder
                .push(make_tag(name, *hb))
                .map_err(|err| TestCaseError::fail(format!("lower push failed: {err}")))?;
            upper_finder
                .push(make_tag(name, *hb))
                .map_err(|err| TestCaseError::fail(format!("upper push failed: {err}")))?;
        }

        let (t1, r1) = lower_finder.finish();
        let (t2, r2) = upper_finder.finish();
        prop_assert_eq!(t1, t2);
        prop_assert_eq!(r1.len(), r2.len());
        for (a, b) in r1.iter().zip(r2.iter()) {
            prop_assert_eq!(&a.name, &b.name);
            prop_assert_eq!(a.hash, b.hash);
            prop_assert_eq!(a.kind, b.kind);
            prop_assert_eq!(a.is_hash_match, b.is_hash_match);
        }
    }
}

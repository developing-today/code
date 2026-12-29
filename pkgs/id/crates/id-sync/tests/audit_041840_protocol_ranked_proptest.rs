//! Property-based audit tests for [`id_sync::protocol::ranked`].
//!
//! Covers `FindWindow::rows` and `MAX_FIND_ROWS` bounds, streaming-vs-oracle
//! equivalence across all window variants, name-over-hash classification
//! precedence, case-insensitive exclusion invariance, and 8 MiB byte-budget
//! enforcement.
//!
//! Refs #4406.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::match_kind;
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([byte; 32]),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_find_window_rows_and_max_bounds(
        valid_n in 0u32..=MAX_FIND_ROWS,
        invalid_delta in 1u32..=10_000u32,
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(valid_n).rows(), valid_n);
        prop_assert_eq!(FindWindow::Last(valid_n).rows(), valid_n);

        prop_assert!(RankedFind::new("alpha", true, None, &[]).is_ok());
        prop_assert!(RankedFind::new("alpha", false, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(
            RankedFind::new("alpha", true, Some(FindWindow::First(valid_n)), &[]).is_ok()
        );
        prop_assert!(
            RankedFind::new("alpha", false, Some(FindWindow::Last(valid_n)), &[]).is_ok()
        );

        let too_large = MAX_FIND_ROWS.saturating_add(invalid_delta);
        prop_assert!(
            RankedFind::new("alpha", true, Some(FindWindow::First(too_large)), &[]).is_err()
        );
        prop_assert!(
            RankedFind::new("alpha", false, Some(FindWindow::Last(too_large)), &[]).is_err()
        );
    }

    #[test]
    fn prop_ranked_find_streaming_matches_oracle_across_windows(
        query in "[a-fA-F0-9]{1,3}",
        excl in prop::option::of("[a-fA-F0-9]{2,3}"),
        prefer_name in any::<bool>(),
        window_n in 0u32..=24u32,
        entries in prop::collection::vec(("[a-fA-F0-9_-]{1,8}", any::<u8>()), 0..=64),
    ) {
        let exclusions: Vec<String> = excl.into_iter().collect();
        let needle_lower = query.to_lowercase();
        let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();

        let mut oracle = Vec::new();
        for (name, hash_byte) in &entries {
            let lower_name = name.to_lowercase();
            let hash = Hash::from_bytes([*hash_byte; 32]);
            let hash_str = hash.to_string();
            let name_match = match_kind(&lower_name, &needle_lower);
            let (kind, is_hash) = if let Some(k) = name_match {
                (k, false)
            } else if let Some(k) = match_kind(&hash_str, &needle_lower) {
                (k, true)
            } else {
                continue;
            };
            if excl_lower
                .iter()
                .any(|e| lower_name.contains(e) || hash_str.contains(e))
            {
                continue;
            }
            oracle.push((kind, is_hash, name.clone(), hash));
        }
        oracle.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let expected_total = u64::try_from(oracle.len());
        prop_assert!(expected_total.is_ok());
        let expected_total = match expected_total {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(0)),
            Some(FindWindow::Last(0)),
            Some(FindWindow::First(window_n)),
            Some(FindWindow::Last(window_n)),
        ];

        for window in windows {
            let finder = RankedFind::new(&query, prefer_name, window, &exclusions);
            prop_assert!(finder.is_ok());
            let mut finder = match finder {
                Ok(f) => f,
                Err(_) => return Ok(()),
            };
            for (name, hash_byte) in &entries {
                prop_assert!(finder.push(make_tag(name, *hash_byte)).is_ok());
            }
            let (total, rows) = finder.finish();
            prop_assert_eq!(total, expected_total);

            let limit = usize::try_from(window_n).unwrap_or(usize::MAX);
            let expected_slice = match window {
                None => &oracle[..],
                Some(FindWindow::Count) => &oracle[..0],
                Some(FindWindow::First(n)) => {
                    let take_n = usize::try_from(n).unwrap_or(limit).min(oracle.len());
                    &oracle[..take_n]
                }
                Some(FindWindow::Last(n)) => {
                    let take_n = usize::try_from(n).unwrap_or(limit).min(oracle.len());
                    &oracle[oracle.len().saturating_sub(take_n)..]
                }
            };

            prop_assert_eq!(rows.len(), expected_slice.len());
            for (actual, (exp_kind, exp_hash_match, exp_name, exp_hash)) in
                rows.iter().zip(expected_slice.iter())
            {
                prop_assert_eq!(actual.kind, *exp_kind);
                prop_assert_eq!(actual.is_hash_match, *exp_hash_match);
                prop_assert_eq!(&actual.name, exp_name);
                prop_assert_eq!(actual.hash, *exp_hash);
            }
        }
    }

    #[test]
    fn prop_ranked_find_name_precedence_and_case_insensitive_exclusions(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash = Hash::from_bytes([hash_byte; 32]);
        let hash_prefix: String = hash.to_string().chars().take(4).collect();
        let tag_name = format!("zz_{hash_prefix}_tail");

        let finder = RankedFind::new(&hash_prefix, prefer_name, Some(FindWindow::First(4)), &[]);
        prop_assert!(finder.is_ok());
        if let Ok(mut finder) = finder {
            prop_assert!(finder.push(make_tag(&tag_name, hash_byte)).is_ok());
            let (total, rows) = finder.finish();
            prop_assert_eq!(total, 1);
            prop_assert_eq!(rows.len(), 1);
            if let Some(first) = rows.first() {
                prop_assert!(!first.is_hash_match);
            }
        }

        let upper_excl = vec![hash_prefix.to_uppercase()];
        let excluded_finder =
            RankedFind::new(&hash_prefix, prefer_name, Some(FindWindow::First(4)), &upper_excl);
        prop_assert!(excluded_finder.is_ok());
        if let Ok(mut excluded_finder) = excluded_finder {
            prop_assert!(excluded_finder.push(make_tag(&tag_name, hash_byte)).is_ok());
            let (total, rows) = excluded_finder.finish();
            prop_assert_eq!(total, 0);
            prop_assert!(rows.is_empty());
        }
    }
}

#[test]
fn bounded_window_rejects_oversized_row_byte_budget() {
    let oversized_name = "a".repeat(8 * 1024 * 1024);
    let finder = RankedFind::new("a", true, Some(FindWindow::First(1)), &[]);
    assert!(finder.is_ok());
    if let Ok(mut finder) = finder {
        let res = finder.push(make_tag(&oversized_name, 1));
        assert!(res.is_err());
    }
}

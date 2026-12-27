#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::protocol::ranked`] (Run 118).
//!
//! Covers `FindWindow::rows` and `RankedFind::new` `MAX_FIND_ROWS` boundary
//! enforcement; streaming-vs-full-sort oracle equivalence across arbitrary
//! ASCII queries, exclusions, and `prefer_name` toggles; name-over-hash
//! classification precedence; FIFO tie-breaking stability for `First(n)` vs
//! `Last(n)`; and case-insensitive exclusion invariance on `total`.
//!
//! Refs #4406.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{MatchKind, match_kind};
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
    #[test]
    fn find_window_rows_and_new_bounds_invariants(
        valid_n in 0u32..=MAX_FIND_ROWS,
        invalid_delta in 1u32..=10_000,
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(valid_n).rows(), valid_n);
        prop_assert_eq!(FindWindow::Last(valid_n).rows(), valid_n);

        prop_assert!(RankedFind::new("q", true, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(valid_n)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(valid_n)), &[]).is_ok());

        let too_large = MAX_FIND_ROWS.saturating_add(invalid_delta);
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::First(too_large)), &[]).is_err());
        prop_assert!(RankedFind::new("q", true, Some(FindWindow::Last(too_large)), &[]).is_err());
    }

    #[test]
    fn streaming_ranked_find_matches_full_sort_oracle_across_arbitrary_queries(
        query in "[a-fA-F0-9]{1,3}",
        excl in prop::option::of("[a-fA-F0-9]{2,3}"),
        prefer_name in any::<bool>(),
        window_n in 0u32..24,
        entries in prop::collection::vec(("[a-fA-F0-9_-]{1,8}", any::<u8>()), 0..80),
    ) {
        let exclusions: Vec<String> = excl.into_iter().collect();
        let needle_lower = query.to_lowercase();
        let excl_lower: Vec<String> = exclusions.iter().map(|s| s.to_lowercase()).collect();

        let mut oracle = Vec::new();
        for (name, hash_byte) in &entries {
            let lower_name = name.to_lowercase();
            let hash_str = Hash::from_bytes([*hash_byte; 32]).to_string();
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
            oracle.push((kind, is_hash, name.clone(), *hash_byte));
        }
        oracle.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(0)),
            Some(FindWindow::Last(0)),
            Some(FindWindow::First(window_n)),
            Some(FindWindow::Last(window_n)),
        ];

        for window in windows {
            let mut finder = RankedFind::new(&query, prefer_name, window, &exclusions).unwrap();
            for (name, hash_byte) in &entries {
                finder.push(make_tag(name, *hash_byte)).unwrap();
            }
            let (total, rows) = finder.finish();
            prop_assert_eq!(total, oracle.len() as u64);

            let expected_slice = match window {
                None => &oracle[..],
                Some(FindWindow::Count) => &oracle[..0],
                Some(FindWindow::First(n)) => &oracle[..oracle.len().min(n as usize)],
                Some(FindWindow::Last(n)) => {
                    &oracle[oracle.len().saturating_sub(n as usize)..]
                }
            };
            let actual: Vec<(MatchKind, bool, String, u8)> = rows
                .into_iter()
                .map(|m| (m.kind, m.is_hash_match, m.name, m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), expected_slice);
        }
    }

    #[test]
    fn name_match_beats_hash_match_and_tie_order_is_stable(
        hash_byte in any::<u8>(),
        count in 2usize..32,
        take_n in 1u32..16,
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        // Use a 4-char prefix of the hash as the query so the hash is a Prefix match,
        // while the tag name only Contains the query (weaker MatchKind).
        let needle = &hash_str[..4];

        let mut first = RankedFind::new(needle, false, Some(FindWindow::First(take_n)), &[]).unwrap();
        let mut last = RankedFind::new(needle, false, Some(FindWindow::Last(take_n)), &[]).unwrap();

        let names: Vec<String> = (0..count).map(|i| format!("zz-{needle}-{i:02}")).collect();
        for name in &names {
            first.push(make_tag(name, hash_byte)).unwrap();
            last.push(make_tag(name, hash_byte)).unwrap();
        }

        let (total_first, rows_first) = first.finish();
        let (total_last, rows_last) = last.finish();
        prop_assert_eq!(total_first, count as u64);
        prop_assert_eq!(total_last, count as u64);

        // Name classification must win over hash match even though hash was Prefix and name was Contains.
        for row in rows_first.iter().chain(rows_last.iter()) {
            prop_assert_eq!(row.kind, MatchKind::Contains);
            prop_assert!(!row.is_hash_match);
        }

        let keep = count.min(take_n as usize);
        let first_names: Vec<&str> = rows_first.iter().map(|m| m.name.as_str()).collect();
        let last_names: Vec<&str> = rows_last.iter().map(|m| m.name.as_str()).collect();
        let expected_first: Vec<&str> = names[..keep].iter().map(String::as_str).collect();
        let expected_last: Vec<&str> = names[count - keep..].iter().map(String::as_str).collect();
        prop_assert_eq!(first_names, expected_first);
        prop_assert_eq!(last_names, expected_last);
    }

    #[test]
    fn case_insensitive_exclusion_suppresses_rows_and_total(
        token in "[a-z]{3,6}",
        upper_excl in any::<bool>(),
        keep_count in 0usize..12,
        drop_count in 1usize..12,
    ) {
        let excl = if upper_excl {
            token.to_uppercase()
        } else {
            token.clone()
        };
        let exclusions = vec![excl];
        let mut finder = RankedFind::new("item", true, None, &exclusions).unwrap();

        for i in 0..keep_count {
            finder.push(make_tag(&format!("item-ok-{i}"), 0x11)).unwrap();
        }
        for i in 0..drop_count {
            finder
                .push(make_tag(&format!("item-{token}-{i}"), 0x11))
                .unwrap();
        }

        let (total, rows) = finder.finish();
        // Only check kept rows when the hash itself does not accidentally contain `token`.
        let hash_str = Hash::from_bytes([0x11; 32]).to_string();
        if !hash_str.contains(&token) {
            prop_assert_eq!(total, keep_count as u64);
            prop_assert_eq!(rows.len(), keep_count);
            prop_assert!(rows.iter().all(|r| !r.name.to_lowercase().contains(&token)));
        } else {
            prop_assert_eq!(total, 0);
            prop_assert!(rows.is_empty());
        }
    }
}

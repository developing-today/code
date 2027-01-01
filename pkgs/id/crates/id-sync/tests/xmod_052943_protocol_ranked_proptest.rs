//! Complementary property-based audit tests for [`id_sync::protocol::ranked`].
//!
//! Covers:
//! - [`FindWindow`] `rows()` semantics, postcard wire round-trip, and
//!   [`MAX_FIND_ROWS`] constructor boundary enforcement.
//! - Case-insensitive exclusions and empty-exclusion total suppression.
//! - Zero-row windows (`Count`, `First(0)`, `Last(0)`) preserving exact
//!   unbounded totals while retaining zero rows.
//! - `prefer_name` tie-breaking across same-`MatchKind` name vs. hash matches
//!   and name-classification precedence when both name and hash match.
//! - Late-arriving high-rank eviction consistency for `First(n)` and `Last(n)`
//!   against the unbounded (`window: None`) full result.
//!
//! Refs #4406, #3447.

use id_sync::protocol::MatchKind;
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

proptest! {
    #[test]
    fn prop_find_window_rows_and_postcard_roundtrip(
        n in any::<u32>(),
        variant in 0u8..3u8,
    ) {
        let window = match variant {
            0 => FindWindow::Count,
            1 => FindWindow::First(n),
            _ => FindWindow::Last(n),
        };

        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(k) | FindWindow::Last(k) => k,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let encoded = postcard::to_allocvec(&window);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded = postcard::from_bytes::<FindWindow>(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, window);
            }
        }

        let created = RankedFind::new("q", true, Some(window), &[]);
        if expected_rows <= MAX_FIND_ROWS {
            prop_assert!(created.is_ok());
        } else {
            prop_assert!(created.is_err());
        }
    }

    #[test]
    fn prop_empty_exclude_suppresses_all_matches_and_case_insensitive_exclude(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{1,16}", any::<u8>()), 0..40),
        prefer_name in any::<bool>(),
        limit in 0u32..16,
    ) {
        let empty_excl = vec![String::new()];
        for window in [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ] {
            let created = RankedFind::new("", prefer_name, window, &empty_excl);
            prop_assert!(created.is_ok());
            if let Ok(mut scan) = created {
                for (name, byte) in &items {
                    prop_assert!(scan.push(make_tag(name, *byte)).is_ok());
                }
                let (total, rows) = scan.finish();
                prop_assert_eq!(total, 0);
                prop_assert!(rows.is_empty());
            }
        }

        let upper_excl = vec![String::from("SKIP")];
        let lower_excl = vec![String::from("skip")];
        let upper_scan = RankedFind::new("a", prefer_name, None, &upper_excl);
        let lower_scan = RankedFind::new("a", prefer_name, None, &lower_excl);
        prop_assert!(upper_scan.is_ok());
        prop_assert!(lower_scan.is_ok());
        if let (Ok(mut u), Ok(mut l)) = (upper_scan, lower_scan) {
            for (name, byte) in &items {
                let tagged_name = format!("a_{name}_SkIp");
                prop_assert!(u.push(make_tag(&tagged_name, *byte)).is_ok());
                prop_assert!(l.push(make_tag(&tagged_name, *byte)).is_ok());
            }
            let (u_total, u_rows) = u.finish();
            let (l_total, l_rows) = l.finish();
            prop_assert_eq!(u_total, 0);
            prop_assert_eq!(l_total, 0);
            prop_assert!(u_rows.is_empty());
            prop_assert!(l_rows.is_empty());
        }
    }

    #[test]
    fn prop_zero_row_windows_and_count_window_match_unbounded_total(
        items in prop::collection::vec(("[a-zA-Z0-9._-]{0,20}", any::<u8>()), 0..64),
        query in "[a-zA-Z0-9]{0,4}",
        prefer_name in any::<bool>(),
    ) {
        let unbounded_res = RankedFind::new(&query, prefer_name, None, &[]);
        let count_res = RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[]);
        let first0_res = RankedFind::new(&query, prefer_name, Some(FindWindow::First(0)), &[]);
        let last0_res = RankedFind::new(&query, prefer_name, Some(FindWindow::Last(0)), &[]);

        prop_assert!(unbounded_res.is_ok());
        prop_assert!(count_res.is_ok());
        prop_assert!(first0_res.is_ok());
        prop_assert!(last0_res.is_ok());

        if let (Ok(mut unb), Ok(mut cnt), Ok(mut f0), Ok(mut l0)) =
            (unbounded_res, count_res, first0_res, last0_res)
        {
            for (name, byte) in &items {
                prop_assert!(unb.push(make_tag(name, *byte)).is_ok());
                prop_assert!(cnt.push(make_tag(name, *byte)).is_ok());
                prop_assert!(f0.push(make_tag(name, *byte)).is_ok());
                prop_assert!(l0.push(make_tag(name, *byte)).is_ok());
            }

            let (unb_total, unb_rows) = unb.finish();
            let (cnt_total, cnt_rows) = cnt.finish();
            let (f0_total, f0_rows) = f0.finish();
            let (l0_total, l0_rows) = l0.finish();

            prop_assert_eq!(unb_total, unb_rows.len() as u64);
            prop_assert_eq!(cnt_total, unb_total);
            prop_assert_eq!(f0_total, unb_total);
            prop_assert_eq!(l0_total, unb_total);
            prop_assert!(cnt_rows.is_empty());
            prop_assert!(f0_rows.is_empty());
            prop_assert!(l0_rows.is_empty());
        }
    }

    #[test]
    fn prop_prefer_name_tiebreaks_same_match_kind_and_name_wins_over_hash(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash = Hash::from_bytes([hash_byte; 32]);
        let hash_str = hash.to_string();
        let needle = hash_str.get(..4).unwrap_or("");
        prop_assume!(!needle.is_empty());

        let name_only = format!("{needle}_suffix");
        let hash_only = String::from("zzzz_nonmatching_name");

        let created = RankedFind::new(needle, prefer_name, None, &[]);
        prop_assert!(created.is_ok());
        if let Ok(mut scan) = created {
            // Push hash-only match first, then name+hash match second.
            prop_assert!(scan.push(make_tag(&hash_only, hash_byte)).is_ok());
            prop_assert!(scan.push(make_tag(&name_only, hash_byte)).is_ok());

            let (total, rows) = scan.finish();
            prop_assert_eq!(total, 2);
            prop_assert_eq!(rows.len(), 2);

            if let (Some(first), Some(second)) = (rows.first(), rows.get(1)) {
                prop_assert_eq!(first.kind, MatchKind::Prefix);
                prop_assert_eq!(second.kind, MatchKind::Prefix);
                if prefer_name {
                    prop_assert!(!first.is_hash_match);
                    prop_assert_eq!(first.name.as_str(), name_only.as_str());
                    prop_assert!(second.is_hash_match);
                    prop_assert_eq!(second.name.as_str(), hash_only.as_str());
                } else {
                    prop_assert!(first.is_hash_match);
                    prop_assert_eq!(first.name.as_str(), hash_only.as_str());
                    prop_assert!(!second.is_hash_match);
                    prop_assert_eq!(second.name.as_str(), name_only.as_str());
                }
            }
        }
    }

    #[test]
    fn prop_first_and_last_windows_agree_with_unbounded_slices_under_late_arriving_high_ranks(
        low_count in 1usize..24,
        mid_count in 0usize..12,
        high_count in 0usize..12,
        limit in 1u32..20,
        prefer_name in any::<bool>(),
    ) {
        // TagInfo is not Clone in the pinned iroh-blobs; keep the
        // construction specs and rebuild a fresh tag per push.
        let mut tag_specs: Vec<(String, u8)> = Vec::with_capacity(low_count + mid_count + high_count);
        for i in 0..low_count {
            tag_specs.push((format!("z_{i}_key_tail"), (i % 251) as u8));
        }
        for i in 0..mid_count {
            tag_specs.push((format!("key_prefix_{i}"), ((i + 17) % 251) as u8));
        }
        for i in 0..high_count {
            tag_specs.push(("KEY".to_owned(), ((i + 53) % 251) as u8));
        }

        let unb_res = RankedFind::new("key", prefer_name, None, &[]);
        let first_res = RankedFind::new("key", prefer_name, Some(FindWindow::First(limit)), &[]);
        let last_res = RankedFind::new("key", prefer_name, Some(FindWindow::Last(limit)), &[]);
        prop_assert!(unb_res.is_ok());
        prop_assert!(first_res.is_ok());
        prop_assert!(last_res.is_ok());

        if let (Ok(mut unb), Ok(mut first), Ok(mut last)) = (unb_res, first_res, last_res) {
            for (name, byte) in &tag_specs {
                prop_assert!(unb.push(make_tag(name, *byte)).is_ok());
                prop_assert!(first.push(make_tag(name, *byte)).is_ok());
                prop_assert!(last.push(make_tag(name, *byte)).is_ok());
            }

            let (unb_total, unb_rows) = unb.finish();
            let (first_total, first_rows) = first.finish();
            let (last_total, last_rows) = last.finish();

            prop_assert_eq!(first_total, unb_total);
            prop_assert_eq!(last_total, unb_total);

            let key_of = |m: &id_sync::protocol::FindMatch| {
                (m.hash, m.name.clone(), m.kind, m.is_hash_match)
            };
            let all_keys: Vec<_> = unb_rows.iter().map(key_of).collect();
            let first_keys: Vec<_> = first_rows.iter().map(key_of).collect();
            let last_keys: Vec<_> = last_rows.iter().map(key_of).collect();

            let n = limit as usize;
            let expected_first = all_keys.get(..all_keys.len().min(n)).unwrap_or(&[]);
            let expected_last = all_keys
                .get(all_keys.len().saturating_sub(n)..)
                .unwrap_or(&[]);

            prop_assert_eq!(first_keys.as_slice(), expected_first);
            prop_assert_eq!(last_keys.as_slice(), expected_last);
        }
    }
}

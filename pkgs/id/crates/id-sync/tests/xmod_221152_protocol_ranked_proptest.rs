//! Property-based tests for stable ranked blob search
//! (`id_sync::protocol::ranked`, Refs #4406).
//!
//! Covers `FindWindow` row-limit and serde (`postcard` + `serde_json`)
//! roundtrips, `MAX_FIND_ROWS` construction boundaries, streaming equivalence
//! against a stable full-sort oracle across `None`/`Count`/`First`/`Last`,
//! zero-row window equivalence, case-insensitive query and exclusion
//! matching, name-over-hash classification precedence, `prefer_name` tie
//! ordering, exclusion filtering on both names and hashes, and the 8 MiB
//! bounded window byte-budget rejection path.

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{FindMatch, MatchKind, match_kind};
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
        any::<u32>().prop_map(FindWindow::First),
        any::<u32>().prop_map(FindWindow::Last),
    ]
}

fn oracle_rank(
    items: &[(String, u8)],
    query: &str,
    prefer_name: bool,
    exclude: &[String],
) -> Vec<(MatchKind, bool, String, u8)> {
    let needle = query.to_lowercase();
    let lower_excl: Vec<String> = exclude.iter().map(|s| s.to_lowercase()).collect();
    let mut out = Vec::new();
    for (name, byte) in items {
        let lower_name = name.to_lowercase();
        let hash_str = Hash::from_bytes([*byte; 32]).to_string();
        let name_hit = match_kind(&lower_name, &needle);
        let Some(kind) = name_hit.or_else(|| match_kind(&hash_str, &needle)) else {
            continue;
        };
        if lower_excl
            .iter()
            .any(|ex| lower_name.contains(ex) || hash_str.contains(ex))
        {
            continue;
        }
        let is_hash_match = name_hit.is_none();
        out.push((kind, is_hash_match, name.clone(), *byte));
    }
    out.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));
    out
}

fn project_rows(rows: &[FindMatch]) -> Vec<(MatchKind, bool, String, u8)> {
    rows.iter()
        .map(|m| {
            (
                m.kind,
                m.is_hash_match,
                m.name.clone(),
                m.hash.as_bytes()[0],
            )
        })
        .collect()
}

proptest! {
    #[test]
    fn prop_find_window_rows_and_serde_roundtrip(window in find_window_strategy()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let Ok(wire) = postcard::to_allocvec(&window) else {
            prop_assert!(false, "postcard encode FindWindow must succeed");
            return Ok(());
        };
        let Ok(decoded_wire) = postcard::from_bytes::<FindWindow>(&wire) else {
            prop_assert!(false, "postcard decode FindWindow must succeed");
            return Ok(());
        };
        prop_assert_eq!(decoded_wire, window);

        let Ok(json) = serde_json::to_string(&window) else {
            prop_assert!(false, "serde_json encode FindWindow must succeed");
            return Ok(());
        };
        let Ok(decoded_json) = serde_json::from_str::<FindWindow>(&json) else {
            prop_assert!(false, "serde_json decode FindWindow must succeed");
            return Ok(());
        };
        prop_assert_eq!(decoded_json, window);
    }

    #[test]
    fn prop_new_enforces_max_find_rows_boundary(
        query in "[a-zA-Z0-9_-]{0,12}",
        prefer_name in any::<bool>(),
        rows in prop_oneof![
            0u32..=MAX_FIND_ROWS,
            (MAX_FIND_ROWS + 1)..=(MAX_FIND_ROWS + 1000),
            Just(u32::MAX),
        ],
        use_last in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new(&query, prefer_name, None, &[]).is_ok());
        prop_assert!(RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[]).is_ok());

        let window = if use_last {
            FindWindow::Last(rows)
        } else {
            FindWindow::First(rows)
        };
        let res = RankedFind::new(&query, prefer_name, Some(window), &[]);
        if rows <= MAX_FIND_ROWS {
            prop_assert!(res.is_ok());
        } else {
            let Err(err) = res else {
                prop_assert!(false, "rows above MAX_FIND_ROWS must fail");
                return Ok(());
            };
            prop_assert!(err.to_string().contains("4096"));
        }
    }

    #[test]
    fn prop_streaming_windows_match_stable_full_sort_oracle(
        items in prop::collection::vec(("[a-zA-Z0-9_-]{0,10}", any::<u8>()), 0..80),
        query in "[a-fA-F0-9]{1,3}",
        prefer_name in any::<bool>(),
        limit in 0u32..32u32,
        exclude in prop::collection::vec("[a-fA-F0-9]{1,2}", 0..2),
    ) {
        let expected = oracle_rank(&items, &query, prefer_name, &exclude);

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];
        for window in windows {
            let Ok(mut scan) = RankedFind::new(&query, prefer_name, window, &exclude) else {
                prop_assert!(false, "valid RankedFind::new must succeed");
                return Ok(());
            };
            for (name, byte) in &items {
                let push_res = scan.push(make_tag(name, *byte));
                prop_assert!(push_res.is_ok());
            }
            let (total, rows) = scan.finish();
            prop_assert_eq!(total, expected.len() as u64);

            let want_slice = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(n)) => &expected[..expected.len().min(n as usize)],
                Some(FindWindow::Last(n)) => {
                    &expected[expected.len().saturating_sub(n as usize)..]
                }
            };
            let projected = project_rows(&rows);
            prop_assert_eq!(projected.as_slice(), want_slice);
        }
    }

    #[test]
    fn prop_zero_row_windows_match_count_total_and_return_empty(
        items in prop::collection::vec(("[a-z0-9]{1,8}", any::<u8>()), 0..50),
        query in "[a-f0-9]{1,2}",
        prefer_name in any::<bool>(),
    ) {
        let Ok(mut unbounded) = RankedFind::new(&query, prefer_name, None, &[]) else {
            prop_assert!(false, "unbounded new");
            return Ok(());
        };
        let Ok(mut count) = RankedFind::new(&query, prefer_name, Some(FindWindow::Count), &[]) else {
            prop_assert!(false, "count new");
            return Ok(());
        };
        let Ok(mut first_zero) = RankedFind::new(&query, prefer_name, Some(FindWindow::First(0)), &[]) else {
            prop_assert!(false, "first(0) new");
            return Ok(());
        };
        let Ok(mut last_zero) = RankedFind::new(&query, prefer_name, Some(FindWindow::Last(0)), &[]) else {
            prop_assert!(false, "last(0) new");
            return Ok(());
        };

        for (name, byte) in &items {
            prop_assert!(unbounded.push(make_tag(name, *byte)).is_ok());
            prop_assert!(count.push(make_tag(name, *byte)).is_ok());
            prop_assert!(first_zero.push(make_tag(name, *byte)).is_ok());
            prop_assert!(last_zero.push(make_tag(name, *byte)).is_ok());
        }

        let (total_u, _) = unbounded.finish();
        let (total_c, rows_c) = count.finish();
        let (total_f, rows_f) = first_zero.finish();
        let (total_l, rows_l) = last_zero.finish();

        prop_assert_eq!(total_c, total_u);
        prop_assert_eq!(total_f, total_u);
        prop_assert_eq!(total_l, total_u);
        prop_assert!(rows_c.is_empty());
        prop_assert!(rows_f.is_empty());
        prop_assert!(rows_l.is_empty());
    }

    #[test]
    fn prop_query_and_exclude_are_case_insensitive(
        items in prop::collection::vec(("[a-zA-Z0-9]{1,8}", any::<u8>()), 0..40),
        query in "[a-z]{1,3}",
        excl in "[a-z]{1,2}",
        prefer_name in any::<bool>(),
        limit in 1u32..16u32,
    ) {
        let lower_excl = vec![excl.to_lowercase()];
        let upper_excl = vec![excl.to_uppercase()];

        let Ok(mut lower_scan) = RankedFind::new(
            &query.to_lowercase(),
            prefer_name,
            Some(FindWindow::First(limit)),
            &lower_excl,
        ) else {
            prop_assert!(false, "lower_scan new");
            return Ok(());
        };
        let Ok(mut upper_scan) = RankedFind::new(
            &query.to_uppercase(),
            prefer_name,
            Some(FindWindow::First(limit)),
            &upper_excl,
        ) else {
            prop_assert!(false, "upper_scan new");
            return Ok(());
        };

        for (name, byte) in &items {
            prop_assert!(lower_scan.push(make_tag(name, *byte)).is_ok());
            prop_assert!(upper_scan.push(make_tag(name, *byte)).is_ok());
        }

        let (t1, r1) = lower_scan.finish();
        let (t2, r2) = upper_scan.finish();
        prop_assert_eq!(t1, t2);
        prop_assert_eq!(project_rows(&r1), project_rows(&r2));
    }

    #[test]
    fn prop_name_match_always_takes_precedence_over_stronger_hash_match(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        // Query is a 4-char prefix of the hash, so hash matches as Prefix.
        let query = &hash_str[..4];
        // Name contains the query in the middle, so name matches only as Contains.
        let name = format!("zzz-{query}-zzz");

        let Ok(mut scan) = RankedFind::new(query, prefer_name, Some(FindWindow::First(4)), &[]) else {
            prop_assert!(false, "scan new");
            return Ok(());
        };
        prop_assert!(scan.push(make_tag(&name, hash_byte)).is_ok());

        let (total, rows) = scan.finish();
        prop_assert_eq!(total, 1);
        prop_assert_eq!(rows.len(), 1);
        prop_assert!(!rows[0].is_hash_match);
        prop_assert_eq!(rows[0].kind, MatchKind::Contains);
    }

    #[test]
    fn prop_prefer_name_controls_source_tie_order(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        let query = &hash_str[..4];
        // Name-only Prefix match (hash unlikely to share "zzzz", use non-hex chars).
        let name_match_item = format!("{query}-tail");
        // Hash-only Prefix match (name does not contain query).
        let hash_match_item = "unrelated-tag-zzzz";
        prop_assume!(!hash_match_item.contains(query));

        let Ok(mut scan) = RankedFind::new(query, prefer_name, Some(FindWindow::First(4)), &[]) else {
            prop_assert!(false, "scan new");
            return Ok(());
        };
        prop_assert!(scan.push(make_tag(hash_match_item, hash_byte)).is_ok());
        prop_assert!(scan.push(make_tag(&name_match_item, hash_byte)).is_ok());

        let (total, rows) = scan.finish();
        prop_assert_eq!(total, 2);
        prop_assert_eq!(rows.len(), 2);
        prop_assert_eq!(rows[0].kind, MatchKind::Prefix);
        prop_assert_eq!(rows[1].kind, MatchKind::Prefix);
        if prefer_name {
            prop_assert!(!rows[0].is_hash_match);
            prop_assert!(rows[1].is_hash_match);
        } else {
            prop_assert!(rows[0].is_hash_match);
            prop_assert!(!rows[1].is_hash_match);
        }
    }

    #[test]
    fn prop_exclude_filters_matching_hashes_and_names(
        hash_byte in any::<u8>(),
        prefer_name in any::<bool>(),
    ) {
        let hash_str = Hash::from_bytes([hash_byte; 32]).to_string();
        let query = &hash_str[..3];
        let excl = vec![hash_str[3..6].to_owned()];

        let Ok(mut scan) = RankedFind::new(query, prefer_name, Some(FindWindow::First(4)), &excl) else {
            prop_assert!(false, "scan new");
            return Ok(());
        };
        prop_assert!(scan.push(make_tag("no-match-name", hash_byte)).is_ok());
        let (total, rows) = scan.finish();
        prop_assert_eq!(total, 0);
        prop_assert!(rows.is_empty());
    }
}

#[test]
fn bounded_window_rejects_single_row_over_8_mib_while_count_accepts() {
    let huge_name = "a".repeat(8 * 1024 * 1024);

    let Ok(mut first) = RankedFind::new("a", true, Some(FindWindow::First(1)), &[]) else {
        assert!(false, "first(1) new must succeed");
        return;
    };
    let Err(err) = first.push(make_tag(&huge_name, 1)) else {
        assert!(false, "oversized row in bounded First(1) must fail");
        return;
    };
    assert!(err.to_string().contains("8 MiB"));

    let Ok(mut count) = RankedFind::new("a", true, Some(FindWindow::Count), &[]) else {
        assert!(false, "count new must succeed");
        return;
    };
    assert!(count.push(make_tag(&huge_name, 1)).is_ok());
    let (total, rows) = count.finish();
    assert_eq!(total, 1);
    assert!(rows.is_empty());
}

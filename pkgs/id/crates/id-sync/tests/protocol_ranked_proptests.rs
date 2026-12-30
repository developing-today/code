//! Property-based tests for `id_sync::protocol::ranked`.
//!
//! Covers `MAX_FIND_ROWS` window validation, `FindWindow::{Count, First, Last}`
//! row-count and total-count invariants, case-insensitive exclusion filtering,
//! and exact prefix/suffix equivalence between bounded windows and unbounded scans.
//!
//! Refs #4406, #20785.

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

fn arb_tags() -> impl Strategy<Value = Vec<(String, u8)>> {
    let vocab = prop_oneof![
        Just("alpha".to_owned()),
        Just("ALPHA-1".to_owned()),
        Just("beta-alpha".to_owned()),
        Just("gamma".to_owned()),
        Just("skip-alpha".to_owned()),
        Just("al".to_owned()),
        Just("z-alpha-z".to_owned()),
    ];
    prop::collection::vec((vocab, any::<u8>()), 0..60)
}

proptest! {
    /// `RankedFind::new` rejects `First(n)` / `Last(n)` above `MAX_FIND_ROWS` and
    /// accepts every window at or below `MAX_FIND_ROWS` as well as `Count` and `None`.
    #[test]
    fn window_bounds_validation(
        ok_n in 0u32..=MAX_FIND_ROWS,
        over in 1u32..10_000u32,
        prefer in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("q", prefer, None, &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer, Some(FindWindow::First(ok_n)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer, Some(FindWindow::Last(ok_n)), &[]).is_ok());

        let too_big = MAX_FIND_ROWS.saturating_add(over);
        prop_assert!(RankedFind::new("q", prefer, Some(FindWindow::First(too_big)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer, Some(FindWindow::Last(too_big)), &[]).is_err());
    }

    /// `FindWindow::Count`, `First(k)`, and `Last(k)` agree with an unbounded `None`
    /// scan on `total`, retain exact prefix/suffix slices of the unbounded ranked order,
    /// and never emit any item matching a case-insensitive exclusion substring.
    #[test]
    fn bounded_windows_match_unbounded_prefix_suffix_and_respect_exclusions(
        tags in arb_tags(),
        prefer_name in any::<bool>(),
        limit in 0u32..25u32,
        use_exclude in any::<bool>(),
    ) {
        let exclude = if use_exclude {
            vec!["SKIP".to_owned()]
        } else {
            Vec::new()
        };

        let mut full = RankedFind::new("alpha", prefer_name, None, &exclude).unwrap();
        let mut count_only = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude).unwrap();
        let mut last = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &exclude).unwrap();

        for (name, h) in &tags {
            full.push(make_tag(name, *h)).unwrap();
            count_only.push(make_tag(name, *h)).unwrap();
            first.push(make_tag(name, *h)).unwrap();
            last.push(make_tag(name, *h)).unwrap();
        }

        let (full_total, full_rows) = full.finish();
        let (count_total, count_rows) = count_only.finish();
        let (first_total, first_rows) = first.finish();
        let (last_total, last_rows) = last.finish();

        // All modes agree on total match count.
        prop_assert_eq!(full_total, full_rows.len() as u64);
        prop_assert_eq!(count_total, full_total);
        prop_assert_eq!(first_total, full_total);
        prop_assert_eq!(last_total, full_total);

        // Count retains zero rows.
        prop_assert!(count_rows.is_empty());

        // First(limit) is the exact prefix of full_rows; Last(limit) is the exact suffix.
        let k = (limit as usize).min(full_rows.len());
        prop_assert_eq!(first_rows.len(), k);
        prop_assert_eq!(last_rows.len(), k);
        prop_assert_eq!(format!("{first_rows:?}"), format!("{:?}", &full_rows[..k]));
        prop_assert_eq!(format!("{last_rows:?}"), format!("{:?}", &full_rows[full_rows.len() - k..]));

        // Exclusion filter is strictly enforced (case-insensitive) on every returned row.
        if use_exclude {
            for row in &full_rows {
                prop_assert!(!row.name.to_lowercase().contains("skip"));
                prop_assert!(!row.hash.to_string().contains("skip"));
            }
        }
    }
}

fn candidate_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("alpha")),
        Just(String::from("ALPHA")),
        Just(String::from("alpha-1")),
        Just(String::from("beta-alpha")),
        Just(String::from("gamma")),
        Just(String::from("skip-alpha")),
        "[a-z0-9\\-]{1,12}".prop_map(String::from),
    ]
}

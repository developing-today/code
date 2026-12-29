//! Property-based integration tests for `id_sync::protocol::ranked` (Crate Audit 1A).
//!
//! Covers `FindWindow` row-count mapping and postcard round-trips,
//! `MAX_FIND_ROWS` rejection, `RankedFind` streaming equivalence against a full
//! stable sort across `None`/`First`/`Last`/`Count` windows, case-insensitive
//! query and exclusion matching, and exact total-count preservation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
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

fn window_strategy() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::First),
        (0u32..=MAX_FIND_ROWS).prop_map(FindWindow::Last),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `FindWindow::rows` maps `Count` to 0 and `First(n)`/`Last(n)` to `n`,
    /// and postcard serialization round-trips every variant losslessly.
    #[test]
    fn find_window_rows_and_postcard_round_trip(window in window_strategy()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let encoded = postcard::to_allocvec(&window).unwrap();
        let decoded: FindWindow = postcard::from_bytes(&encoded).unwrap();
        prop_assert_eq!(decoded, window);
    }

    /// Any `First(n)` or `Last(n)` window strictly above `MAX_FIND_ROWS` is
    /// rejected by `RankedFind::new`, while `<= MAX_FIND_ROWS` succeeds.
    #[test]
    fn ranked_find_enforces_max_find_rows_bound(
        extra in 1u32..1000,
        valid in 0u32..=MAX_FIND_ROWS,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(MAX_FIND_ROWS + extra)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(MAX_FIND_ROWS + extra)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(valid)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(valid)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, None, &[]).is_ok());
    }

    /// `FindWindow::First(n)`, `FindWindow::Last(n)`, and `FindWindow::Count`
    /// always return the exact same `total` as an unbounded (`None`) scan, and
    /// their retained rows are exact prefix/suffix/empty slices of the
    /// unbounded ranked order.
    #[test]
    fn bounded_windows_are_exact_slices_of_unbounded_ranked_order(
        items in prop::collection::vec((0usize..8, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0u32..32,
        use_exclude in any::<bool>(),
    ) {
        let vocab = ["alpha", "ALPHA-1", "my-alpha", "beta", "al", "gamma", "alpha_x", "00"];
        let exclude = if use_exclude {
            vec!["BETA".to_owned(), "x".to_owned()]
        } else {
            Vec::new()
        };

        let mut unbounded = RankedFind::new("AlPhA", prefer_name, None, &exclude).unwrap();
        let mut first = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude).unwrap();
        let mut last = RankedFind::new("ALPHA", prefer_name, Some(FindWindow::Last(limit)), &exclude).unwrap();
        let mut count = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();

        for &(idx, hash_byte) in &items {
            // TagInfo is not Clone; rebuild the identical tag per finder.
            unbounded.push(make_tag(vocab[idx], hash_byte)).unwrap();
            first.push(make_tag(vocab[idx], hash_byte)).unwrap();
            last.push(make_tag(vocab[idx], hash_byte)).unwrap();
            count.push(make_tag(vocab[idx], hash_byte)).unwrap();
        }

        let (total_u, rows_u) = unbounded.finish();
        let (total_f, rows_f) = first.finish();
        let (total_l, rows_l) = last.finish();
        let (total_c, rows_c) = count.finish();

        prop_assert_eq!(total_u, rows_u.len() as u64);
        prop_assert_eq!(total_f, total_u);
        prop_assert_eq!(total_l, total_u);
        prop_assert_eq!(total_c, total_u);
        prop_assert!(rows_c.is_empty());

        let n = limit as usize;
        prop_assert_eq!(format!("{rows_f:?}"), format!("{:?}", &rows_u[..rows_u.len().min(n)]));
        prop_assert_eq!(
            format!("{rows_l:?}"),
            format!("{:?}", &rows_u[rows_u.len().saturating_sub(n)..])
        );
    }

    /// Exclusion filters remove matching names and hashes case-insensitively
    /// so no returned row ever contains an excluded substring in its lowercase
    /// name or hash.
    #[test]
    fn exclusions_filter_both_name_and_hash_case_insensitively(
        items in prop::collection::vec((0usize..6, any::<u8>()), 0..64),
        prefer_name in any::<bool>(),
    ) {
        let vocab = ["doc-one", "DOC-SKIP", "skip-two", "doc-three", "other", "doc"];
        let exclude = vec!["SkIp".to_owned()];

        let mut scan = RankedFind::new("doc", prefer_name, None, &exclude).unwrap();
        for &(idx, b) in &items {
            scan.push(make_tag(vocab[idx], b)).unwrap();
        }
        let (total, rows) = scan.finish();
        prop_assert_eq!(total, rows.len() as u64);
        for row in &rows {
            prop_assert!(!row.name.to_lowercase().contains("skip"));
            prop_assert!(!row.hash.to_string().contains("skip"));
        }
    }
}

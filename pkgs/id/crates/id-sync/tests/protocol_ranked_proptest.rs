//! Property-based tests for `id_sync::protocol::ranked`.
//!
//! Covers window limit validation, `Count`/`First`/`Last`/unbounded invariants,
//! case-insensitive exclusions, tie-breaking, and 8 MiB byte-budget enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

fn tag_strategy() -> impl Strategy<Value = (String, u8)> {
    (
        prop::sample::select(vec![
            "alpha".to_owned(),
            "ALPHA".to_owned(),
            "alpha-prefix".to_owned(),
            "mid-alpha-tail".to_owned(),
            "beta-item".to_owned(),
            "skip-alpha".to_owned(),
            "gamma".to_owned(),
        ]),
        any::<u8>(),
    )
}

proptest! {
    #[test]
    fn window_limit_validation_enforces_max_find_rows(n in 0u32..=MAX_FIND_ROWS.saturating_add(512)) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        let first = RankedFind::new("alpha", true, Some(FindWindow::First(n)), &[]);
        let last = RankedFind::new("alpha", false, Some(FindWindow::Last(n)), &[]);
        if n <= MAX_FIND_ROWS {
            prop_assert!(first.is_ok());
            prop_assert!(last.is_ok());
        } else {
            prop_assert!(first.is_err());
            prop_assert!(last.is_err());
        }
    }

    #[test]
    fn bounded_windows_match_unbounded_slices(
        items in prop::collection::vec(tag_strategy(), 0..80),
        prefer_name in any::<bool>(),
        limit in 0u32..=40,
        exclude_skip in any::<bool>(),
    ) {
        let exclude: Vec<String> = if exclude_skip {
            vec!["SKIP".to_owned()]
        } else {
            Vec::new()
        };

        let mut full = RankedFind::new("alpha", prefer_name, None, &exclude).unwrap();
        let mut count = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude).unwrap();
        let mut last = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &exclude).unwrap();

        for (name, h) in &items {
            full.push(tag(name, *h)).unwrap();
            count.push(tag(name, *h)).unwrap();
            first.push(tag(name, *h)).unwrap();
            last.push(tag(name, *h)).unwrap();
        }

        let (full_total, full_rows) = full.finish();
        let (count_total, count_rows) = count.finish();
        let (first_total, first_rows) = first.finish();
        let (last_total, last_rows) = last.finish();

        prop_assert_eq!(full_total, full_rows.len() as u64);
        prop_assert_eq!(count_total, full_total);
        prop_assert!(count_rows.is_empty());
        prop_assert_eq!(first_total, full_total);
        prop_assert_eq!(last_total, full_total);

        let k = limit as usize;
        let expected_first: Vec<(&str, Hash, bool)> = full_rows
            .iter()
            .take(k)
            .map(|m| (m.name.as_str(), m.hash, m.is_hash_match))
            .collect();
        let actual_first: Vec<(&str, Hash, bool)> = first_rows
            .iter()
            .map(|m| (m.name.as_str(), m.hash, m.is_hash_match))
            .collect();
        prop_assert_eq!(actual_first, expected_first);

        let skip_len = full_rows.len().saturating_sub(k);
        let expected_last: Vec<(&str, Hash, bool)> = full_rows
            .iter()
            .skip(skip_len)
            .map(|m| (m.name.as_str(), m.hash, m.is_hash_match))
            .collect();
        let actual_last: Vec<(&str, Hash, bool)> = last_rows
            .iter()
            .map(|m| (m.name.as_str(), m.hash, m.is_hash_match))
            .collect();
        prop_assert_eq!(actual_last, expected_last);

        if exclude_skip {
            for row in &full_rows {
                prop_assert!(!row.name.to_lowercase().contains("skip"));
            }
        }
    }
}

#[test]
fn u32_max_window_is_rejected() {
    assert!(RankedFind::new("a", true, Some(FindWindow::First(u32::MAX)), &[]).is_err());
    assert!(RankedFind::new("a", false, Some(FindWindow::Last(u32::MAX)), &[]).is_err());
}

#[test]
fn byte_budget_rejects_oversized_bounded_window() {
    let mut ranked =
        RankedFind::new("needle", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[]).unwrap();
    let big_name = format!("needle-{}", "x".repeat(64 * 1024));
    let mut rejected = false;
    for i in 0u16..200 {
        let mut bytes = [0u8; 32];
        bytes[..2].copy_from_slice(&i.to_le_bytes());
        let item = TagInfo {
            name: big_name.clone().into(),
            format: BlobFormat::Raw,
            hash: Hash::from_bytes(bytes),
        };
        if let Err(err) = ranked.push(item) {
            assert!(err.to_string().contains("8 MiB"), "unexpected error: {err}");
            rejected = true;
            break;
        }
    }
    assert!(rejected, "expected 8 MiB window budget rejection");
}

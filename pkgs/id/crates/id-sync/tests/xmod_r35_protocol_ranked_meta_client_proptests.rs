//! Property-based tests for `protocol`, `protocol::ranked`, and `meta_client` (`id-sync`).
//!
//! Run 35 (2026-12-23T17:03:28Z / 2026-12-23T11:03:28-06:00, Rank 3 `207717425260fd42`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{META_PROTOCOL_DOMAIN, MetaResponse};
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RankedFind::new` rejects any `FindWindow::First(n)` or `FindWindow::Last(n)`
    /// strictly exceeding `MAX_FIND_ROWS`, while accepting every `0..=MAX_FIND_ROWS`.
    #[test]
    fn ranked_find_window_row_bounds(
        valid_rows in 0_u32..=MAX_FIND_ROWS,
        excess_rows in (MAX_FIND_ROWS + 1)..=(MAX_FIND_ROWS + 10_000),
        prefer_name in any::<bool>(),
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(valid_rows).rows(), valid_rows);
        prop_assert_eq!(FindWindow::Last(valid_rows).rows(), valid_rows);

        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(valid_rows)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(valid_rows)), &[]).is_ok());

        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(excess_rows)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(excess_rows)), &[]).is_err());
    }

    /// `RankedFind` returns identical total counts across `None`, `Count`, `First(k)`, and
    /// `Last(k)` windows; `First(k)` equals the first `k` items of the unbounded result,
    /// `Last(k)` equals the last `k` items, and exclusions filter out matching tags.
    #[test]
    fn ranked_find_window_slices_match_unbounded_and_respect_exclusions(
        items in prop::collection::vec(("[a-z]{1,8}", any::<u8>()), 0..80),
        prefer_name in any::<bool>(),
        k in 0_u32..25_u32,
        exclude_token in prop_oneof![Just(""), Just("zz")],
    ) {
        let exclude: Vec<String> = if exclude_token.is_empty() {
            Vec::new()
        } else {
            vec![exclude_token.to_owned()]
        };

        let mut unbounded = RankedFind::new("a", prefer_name, None, &exclude).unwrap();
        let mut count_only = RankedFind::new("a", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first_k = RankedFind::new("a", prefer_name, Some(FindWindow::First(k)), &exclude).unwrap();
        let mut last_k = RankedFind::new("a", prefer_name, Some(FindWindow::Last(k)), &exclude).unwrap();

        for (name, h) in &items {
            unbounded.push(make_tag(name, *h)).unwrap();
            count_only.push(make_tag(name, *h)).unwrap();
            first_k.push(make_tag(name, *h)).unwrap();
            last_k.push(make_tag(name, *h)).unwrap();
        }

        let (tot_all, all_rows) = unbounded.finish();
        let (tot_cnt, cnt_rows) = count_only.finish();
        let (tot_first, first_rows) = first_k.finish();
        let (tot_last, last_rows) = last_k.finish();

        prop_assert_eq!(tot_all as usize, all_rows.len());
        prop_assert_eq!(tot_cnt, tot_all);
        prop_assert_eq!(tot_first, tot_all);
        prop_assert_eq!(tot_last, tot_all);
        prop_assert!(cnt_rows.is_empty());

        let k_usize = (k as usize).min(all_rows.len());
        prop_assert_eq!(first_rows.len(), k_usize);
        prop_assert_eq!(last_rows.len(), k_usize);

        let expected_first: Vec<_> = all_rows.iter().take(k_usize).map(|m| (&m.name, m.hash)).collect();
        let got_first: Vec<_> = first_rows.iter().map(|m| (&m.name, m.hash)).collect();
        prop_assert_eq!(got_first, expected_first);

        let expected_last: Vec<_> = all_rows
            .iter()
            .skip(all_rows.len().saturating_sub(k_usize))
            .map(|m| (&m.name, m.hash))
            .collect();
        let got_last: Vec<_> = last_rows.iter().map(|m| (&m.name, m.hash)).collect();
        prop_assert_eq!(got_last, expected_last);

        if !exclude_token.is_empty() {
            for m in &all_rows {
                prop_assert!(!m.name.to_lowercase().contains(exclude_token));
                prop_assert!(!m.hash.to_string().contains(exclude_token));
            }
        }
    }

    /// `meta_client::expect_ok` converts every `MetaResponse::Error { message }` into
    /// an `Err` preserving `message`, while passing non-error responses through unchanged.
    #[test]
    fn meta_client_expect_ok_and_constants(msg in "[a-zA-Z0-9 _.:/-]{1,64}") {
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT.as_secs(), 45);

        let err = expect_ok(MetaResponse::Error { message: msg.clone() }).unwrap_err();
        prop_assert!(err.to_string().contains(&msg));

        let ok = expect_ok(MetaResponse::Put { success: true }).unwrap();
        prop_assert!(matches!(ok, MetaResponse::Put { success: true }), "expected Put success");
    }
}

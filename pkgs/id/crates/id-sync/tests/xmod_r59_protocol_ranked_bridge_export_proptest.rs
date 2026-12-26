//! Property-based tests for `id_sync::protocol::ranked` and `id_sync::bridge_export`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/protocol/ranked.rs`
//! - `pkgs/id/crates/id-sync/src/bridge_export.rs`
//!
//! Refs #4406.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use id_sync::protocol::match_kind;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn make_tag(name: &str, byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([byte; 32]),
    }
}

proptest! {
    #[test]
    fn find_window_rows_and_serde_round_trip(
        kind in 0_u8..3_u8,
        n in any::<u32>(),
    ) {
        let window = match kind {
            0 => FindWindow::Count,
            1 => FindWindow::First(n),
            _ => FindWindow::Last(n),
        };
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(v) | FindWindow::Last(v) => v,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let json = serde_json::to_string(&window).map_err(failed("FindWindow should serialize"))?;
        let back: FindWindow = serde_json::from_str(&json).map_err(failed("FindWindow should deserialize"))?;
        prop_assert_eq!(back, window);
    }

    #[test]
    fn ranked_find_rejects_windows_above_max_rows(
        excess in 1_u32..=100_000_u32,
        is_last in any::<bool>(),
        prefer_name in any::<bool>(),
    ) {
        let rows = MAX_FIND_ROWS.saturating_add(excess);
        let window = if is_last {
            FindWindow::Last(rows)
        } else {
            FindWindow::First(rows)
        };
        prop_assert!(RankedFind::new("q", prefer_name, Some(window), &[]).is_err());
    }

    #[test]
    fn ranked_find_streaming_matches_reference_sort_with_exclusions(
        items in prop::collection::vec((0_u8..6_u8, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0_u32..24_u32,
        exclude_bar in any::<bool>(),
    ) {
        let vocab = ["foo", "foobar", "xxfoo", "barfoo", "zzz", "FOO"];
        let exclude = if exclude_bar {
            vec![String::from("BAR")]
        } else {
            Vec::new()
        };

        let mut expected = Vec::new();
        for &(idx, byte) in &items {
            let raw_name = vocab[usize::from(idx)];
            let lower = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([byte; 32]).to_string();
            let name_match = match_kind(&lower, "foo");
            let kind = name_match.or_else(|| match_kind(&hash_str, "foo"));
            let Some(kind) = kind else {
                continue;
            };
            if exclude_bar && (lower.contains("bar") || hash_str.contains("bar")) {
                continue;
            }
            let is_hash_match = name_match.is_none();
            expected.push((kind, is_hash_match, raw_name, byte));
        }
        expected.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        let windows = [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(limit)),
            Some(FindWindow::Last(limit)),
        ];

        for window in windows {
            let mut finder = RankedFind::new("FOO", prefer_name, window, &exclude)
                .map_err(failed("window <= MAX_FIND_ROWS must be accepted"))?;
            for &(idx, byte) in &items {
                finder
                    .push(make_tag(vocab[usize::from(idx)], byte))
                    .map_err(failed("small tags stay within 8 MiB window budget"))?;
            }
            let (total, rows) = finder.finish();
            prop_assert_eq!(total, u64::try_from(expected.len()).unwrap_or(u64::MAX));

            let lim_usize = usize::try_from(limit).unwrap_or(usize::MAX);
            let slice = match window {
                None => &expected[..],
                Some(FindWindow::Count) => &expected[..0],
                Some(FindWindow::First(_)) => &expected[..expected.len().min(lim_usize)],
                Some(FindWindow::Last(_)) => &expected[expected.len().saturating_sub(lim_usize)..],
            };
            let actual: Vec<_> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), slice);
        }
    }

    #[test]
    fn export_page_limit_stays_clamped_and_monotonic(
        event_a in any::<usize>(),
        event_b in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let (ev_lo, ev_hi) = if event_a <= event_b {
            (event_a, event_b)
        } else {
            (event_b, event_a)
        };
        let (resp_lo, resp_hi) = if resp_a <= resp_b {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };

        let limits_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let limits_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let p_lo_lo = export_page_limit(&limits_lo, resp_lo);
        let p_lo_hi = export_page_limit(&limits_lo, resp_hi);
        let p_hi_lo = export_page_limit(&limits_hi, resp_lo);
        let p_hi_hi = export_page_limit(&limits_hi, resp_hi);

        for p in [p_lo_lo, p_lo_hi, p_hi_lo, p_hi_hi] {
            prop_assert!((1..=MAX_EXPORT_PAGE).contains(&p));
        }

        // Larger response budget never shrinks the page limit.
        prop_assert!(p_lo_lo <= p_lo_hi);
        prop_assert!(p_hi_lo <= p_hi_hi);

        // Larger max_event_bytes never grows the page limit.
        prop_assert!(p_hi_lo <= p_lo_lo);
        prop_assert!(p_hi_hi <= p_lo_hi);
    }

    #[test]
    fn export_wire_types_json_round_trip(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..6),
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let obj_json = serde_json::to_vec(&obj).map_err(failed("ExportObjectWire should serialize"))?;
        let obj_back: ExportObjectWire =
            serde_json::from_slice(&obj_json).map_err(failed("ExportObjectWire should deserialize"))?;
        prop_assert_eq!(obj_back, obj);

        let blob = ExportBlobWire { hash, bytes };
        let blob_json = serde_json::to_vec(&blob).map_err(failed("ExportBlobWire should serialize"))?;
        let blob_back: ExportBlobWire =
            serde_json::from_slice(&blob_json).map_err(failed("ExportBlobWire should deserialize"))?;
        prop_assert_eq!(blob_back, blob);
    }
}

#[test]
fn bridge_export_constants_are_positive() {
    assert_eq!(MAX_EXPORT_PAGE, 1024);
    assert_eq!(EXPORT_RESTARTS, 3);
}

//! Property-based tests for `id_sync::bridge_export` (#4406, #29830).
//!
//! Covers `export_page_limit` clamping (`1..=MAX_EXPORT_PAGE`), monotonicity
//! in `max_response_bytes`, anti-monotonicity in `max_event_bytes`, saturating
//! boundary behavior near `usize::MAX`, and `ExportObjectWire` / `ExportBlobWire`
//! serde JSON round-trips with `deny_unknown_fields` enforcement.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn export_page_limit_is_always_clamped_and_monotone_in_response_budget(
        max_event_bytes in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let (lo, hi) = if resp_a <= resp_b {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };

        let lim_lo = export_page_limit(&limits, lo);
        let lim_hi = export_page_limit(&limits, hi);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_lo));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_hi));
        prop_assert!(lim_lo <= lim_hi);

        // Extreme upper bound must never panic or exceed MAX_EXPORT_PAGE.
        let lim_max = export_page_limit(&limits, usize::MAX);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_max));
        prop_assert!(lim_hi <= lim_max);
    }

    #[test]
    fn export_page_limit_is_anti_monotone_in_event_size(
        ev_a in 0usize..=1_048_576usize,
        ev_b in 0usize..=1_048_576usize,
        max_response_bytes in 0usize..=64_000_000usize,
    ) {
        let (small_ev, large_ev) = if ev_a <= ev_b {
            (ev_a, ev_b)
        } else {
            (ev_b, ev_a)
        };
        let limits_small = BridgeLimits {
            max_event_bytes: small_ev,
            ..BridgeLimits::default()
        };
        let limits_large = BridgeLimits {
            max_event_bytes: large_ev,
            ..BridgeLimits::default()
        };

        let lim_small = export_page_limit(&limits_small, max_response_bytes);
        let lim_large = export_page_limit(&limits_large, max_response_bytes);
        prop_assert!(lim_small >= lim_large);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_small));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_large));
    }

    #[test]
    fn export_wire_types_round_trip_json_and_reject_unknown_fields(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let Ok(obj_json) = serde_json::to_string(&obj) else {
            prop_assert!(false, "ExportObjectWire must serialize to JSON");
            return Ok(());
        };
        let Ok(obj_back) = serde_json::from_str::<ExportObjectWire>(&obj_json) else {
            prop_assert!(false, "ExportObjectWire must deserialize from JSON");
            return Ok(());
        };
        prop_assert_eq!(obj_back, obj);

        let blob = ExportBlobWire { hash, bytes };
        let Ok(blob_json) = serde_json::to_string(&blob) else {
            prop_assert!(false, "ExportBlobWire must serialize to JSON");
            return Ok(());
        };
        let Ok(blob_back) = serde_json::from_str::<ExportBlobWire>(&blob_json) else {
            prop_assert!(false, "ExportBlobWire must deserialize from JSON");
            return Ok(());
        };
        prop_assert_eq!(blob_back, blob);

        // `deny_unknown_fields` must reject extra top-level keys on both wire structs.
        let mut obj_val = match serde_json::from_str::<serde_json::Value>(&obj_json) {
            Ok(v) => v,
            Err(_) => {
                prop_assert!(false, "valid JSON object expected");
                return Ok(());
            }
        };
        if let Some(map) = obj_val.as_object_mut() {
            map.insert("unexpected".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());

        let mut blob_val = match serde_json::from_str::<serde_json::Value>(&blob_json) {
            Ok(v) => v,
            Err(_) => {
                prop_assert!(false, "valid JSON blob expected");
                return Ok(());
            }
        };
        if let Some(map) = blob_val.as_object_mut() {
            map.insert("unexpected".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());
    }
}

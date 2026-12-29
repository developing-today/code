//! Property-based tests for `id_sync::bridge_export` (#29830, #4406).

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_export_page_limit_bounds_and_monotonicity(
        max_event_a in prop_oneof![
            Just(0usize),
            1usize..=262_144usize,
            Just(usize::MAX),
        ],
        max_event_b in prop_oneof![
            Just(0usize),
            1usize..=262_144usize,
            Just(usize::MAX),
        ],
        resp_a in prop_oneof![
            Just(0usize),
            1usize..=32_000_000usize,
            Just(usize::MAX),
        ],
        resp_b in prop_oneof![
            Just(0usize),
            1usize..=32_000_000usize,
            Just(usize::MAX),
        ],
    ) {
        let (ev_lo, ev_hi) = if max_event_a <= max_event_b {
            (max_event_a, max_event_b)
        } else {
            (max_event_b, max_event_a)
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

        let lim_ev_lo_resp_lo = export_page_limit(&limits_lo, resp_lo);
        let lim_ev_lo_resp_hi = export_page_limit(&limits_lo, resp_hi);
        let lim_ev_hi_resp_lo = export_page_limit(&limits_hi, resp_lo);
        let lim_ev_hi_resp_hi = export_page_limit(&limits_hi, resp_hi);

        for lim in [
            lim_ev_lo_resp_lo,
            lim_ev_lo_resp_hi,
            lim_ev_hi_resp_lo,
            lim_ev_hi_resp_hi,
        ] {
            prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim));
        }

        // Larger response budget never reduces the allowed page size.
        prop_assert!(lim_ev_lo_resp_lo <= lim_ev_lo_resp_hi);
        prop_assert!(lim_ev_hi_resp_lo <= lim_ev_hi_resp_hi);

        // Larger per-event bound never increases the allowed page size.
        prop_assert!(lim_ev_lo_resp_lo >= lim_ev_hi_resp_lo);
        prop_assert!(lim_ev_lo_resp_hi >= lim_ev_hi_resp_hi);
    }

    #[test]
    fn proptest_export_object_wire_json_roundtrip_and_deny_unknown_fields(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let wire = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let Ok(json) = serde_json::to_string(&wire) else {
            prop_assert!(false, "ExportObjectWire serialize must succeed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<ExportObjectWire>(&json) else {
            prop_assert!(false, "ExportObjectWire deserialize must succeed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &wire);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            prop_assert!(false, "Value parse must succeed");
            return Ok(());
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(val).is_err());
    }

    #[test]
    fn proptest_export_blob_wire_json_roundtrip_and_deny_unknown_fields(
        hash in "[0-9a-f]{64}",
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let wire = ExportBlobWire { hash, bytes };
        let Ok(json) = serde_json::to_string(&wire) else {
            prop_assert!(false, "ExportBlobWire serialize must succeed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<ExportBlobWire>(&json) else {
            prop_assert!(false, "ExportBlobWire deserialize must succeed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &wire);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            prop_assert!(false, "Value parse must succeed");
            return Ok(());
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(val).is_err());
    }
}

//! Property-based tests for `id_sync::bridge_export` invariants.
//!
//! Covers `export_page_limit` clamping, monotonicity, and saturating
//! arithmetic at `0` and `usize::MAX`, plus `ExportObjectWire` and
//! `ExportBlobWire` JSON serde round-trips and unknown-field rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn export_page_limit_is_always_clamped_and_monotonic(
        max_event_bytes in any::<usize>(),
        resp_a in 0_usize..100_000_000_usize,
        resp_b in 0_usize..100_000_000_usize,
    ) {
        let (lo_resp, hi_resp) = if resp_a <= resp_b {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };

        let lo_limit = export_page_limit(&limits, lo_resp);
        let hi_limit = export_page_limit(&limits, hi_resp);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lo_limit));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&hi_limit));
        prop_assert!(lo_limit <= hi_limit);
    }

    #[test]
    fn export_page_limit_is_anti_monotonic_in_event_size_and_saturates_safely(
        ev_a in 0_usize..1_000_000_usize,
        ev_b in 0_usize..1_000_000_usize,
        max_response_bytes in any::<usize>(),
    ) {
        let (small_ev, big_ev) = if ev_a <= ev_b { (ev_a, ev_b) } else { (ev_b, ev_a) };
        let small_limits = BridgeLimits {
            max_event_bytes: small_ev,
            ..BridgeLimits::default()
        };
        let big_limits = BridgeLimits {
            max_event_bytes: big_ev,
            ..BridgeLimits::default()
        };

        let small_cap = export_page_limit(&small_limits, max_response_bytes);
        let big_cap = export_page_limit(&big_limits, max_response_bytes);
        prop_assert!(small_cap >= big_cap);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&small_cap));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&big_cap));

        // Extreme boundaries must never overflow or panic.
        let extreme = BridgeLimits {
            max_event_bytes: usize::MAX,
            ..BridgeLimits::default()
        };
        prop_assert_eq!(export_page_limit(&extreme, 0), 1);
        prop_assert_eq!(export_page_limit(&extreme, usize::MAX), 1);
        prop_assert!(EXPORT_RESTARTS >= 1);
    }

    #[test]
    fn export_wire_types_json_roundtrip_and_reject_unknown_fields(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..4),
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let obj_json = serde_json::to_vec(&obj).unwrap();
        let obj_decoded: ExportObjectWire = serde_json::from_slice(&obj_json).unwrap();
        prop_assert_eq!(&obj_decoded, &obj);

        let mut obj_val: serde_json::Value = serde_json::from_slice(&obj_json).unwrap();
        obj_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        prop_assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());

        let blob = ExportBlobWire { hash, bytes };
        let blob_json = serde_json::to_vec(&blob).unwrap();
        let blob_decoded: ExportBlobWire = serde_json::from_slice(&blob_json).unwrap();
        prop_assert_eq!(&blob_decoded, &blob);

        let mut blob_val: serde_json::Value = serde_json::from_slice(&blob_json).unwrap();
        blob_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        prop_assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());
    }
}

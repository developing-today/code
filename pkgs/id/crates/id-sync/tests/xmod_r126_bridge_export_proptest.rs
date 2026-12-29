//! Property-based tests for `bridge_export` (Refs #29830, #4406).

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_export_page_limit_always_clamped_and_monotonic(
        max_event_a in 0usize..=1_000_000,
        max_event_delta in 0usize..=1_000_000,
        max_resp_a in 0usize..=50_000_000,
        max_resp_delta in 0usize..=50_000_000,
    ) {
        let limits_a = BridgeLimits {
            max_event_bytes: max_event_a,
            ..BridgeLimits::default()
        };
        let limits_b = BridgeLimits {
            max_event_bytes: max_event_a.saturating_add(max_event_delta),
            ..BridgeLimits::default()
        };

        let lim_a = export_page_limit(&limits_a, max_resp_a);
        let lim_more_resp = export_page_limit(&limits_a, max_resp_a.saturating_add(max_resp_delta));
        let lim_larger_event = export_page_limit(&limits_b, max_resp_a);

        // Always clamped to [1, MAX_EXPORT_PAGE].
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_a));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_more_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_larger_event));

        // Monotonic in max_response_bytes (non-decreasing) and max_event_bytes (non-increasing).
        prop_assert!(lim_more_resp >= lim_a);
        prop_assert!(lim_larger_event <= lim_a);

        // Saturating boundary checks: zero and usize::MAX never panic.
        let lim_zero = export_page_limit(&limits_a, 0);
        prop_assert_eq!(lim_zero, 1);
        let lim_extreme = export_page_limit(
            &BridgeLimits {
                max_event_bytes: usize::MAX,
                ..BridgeLimits::default()
            },
            usize::MAX,
        );
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_extreme));
    }

    #[test]
    fn prop_export_object_wire_json_roundtrip_and_deny_unknown_fields(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let obj = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let Ok(json) = serde_json::to_string(&obj) else {
            return Err(TestCaseError::fail("serialize ExportObjectWire failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ExportObjectWire>(&json) else {
            return Err(TestCaseError::fail("deserialize ExportObjectWire failed"));
        };
        prop_assert_eq!(decoded, obj);

        // Unknown field must be rejected.
        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("parse json value failed"));
        };
        if let Some(map) = val.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(val).is_err());
    }

    #[test]
    fn prop_export_blob_wire_json_roundtrip_and_deny_unknown_fields(
        hash in "[0-9a-f]{64}",
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let blob = ExportBlobWire { hash, bytes };
        let Ok(json) = serde_json::to_string(&blob) else {
            return Err(TestCaseError::fail("serialize ExportBlobWire failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ExportBlobWire>(&json) else {
            return Err(TestCaseError::fail("deserialize ExportBlobWire failed"));
        };
        prop_assert_eq!(decoded, blob);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("parse json value failed"));
        };
        if let Some(map) = val.as_object_mut() {
            map.insert("extra".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(val).is_err());
    }
}

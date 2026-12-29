//! Property-based tests for `id_sync::bridge_export` paging bounds and wire codecs.
//!
//! Covers `export_page_limit` clamping, monotonicity, and extreme `usize` safety,
//! plus `ExportObjectWire` / `ExportBlobWire` JSON round-trips and
//! `deny_unknown_fields` enforcement (`Refs #4406`, `Refs #25105`).

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_export_page_limit_clamped_and_monotonic(
        max_event_a in 0usize..1_000_000usize,
        event_delta in 0usize..1_000_000usize,
        max_resp_a in 0usize..100_000_000usize,
        resp_delta in 0usize..100_000_000usize,
    ) {
        let max_event_b = max_event_a.saturating_add(event_delta);
        let max_resp_b = max_resp_a.saturating_add(resp_delta);

        let limits_a = BridgeLimits {
            max_event_bytes: max_event_a,
            ..BridgeLimits::default()
        };
        let limits_b = BridgeLimits {
            max_event_bytes: max_event_b,
            ..BridgeLimits::default()
        };

        let lim_aa = export_page_limit(&limits_a, max_resp_a);
        let lim_ab = export_page_limit(&limits_a, max_resp_b);
        let lim_ba = export_page_limit(&limits_b, max_resp_a);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_aa));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_ab));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_ba));

        // Larger response budget never reduces the page limit.
        prop_assert!(lim_ab >= lim_aa);
        // Larger per-event bound never increases the page limit.
        prop_assert!(lim_ba <= lim_aa);
    }

    #[test]
    fn proptest_export_page_limit_extreme_usize_no_overflow(
        max_event_bytes in prop_oneof![
            Just(0usize),
            Just(1usize),
            Just(usize::MAX / 4),
            Just(usize::MAX),
            any::<usize>(),
        ],
        max_response_bytes in prop_oneof![
            Just(0usize),
            Just(4096usize),
            Just(usize::MAX),
            any::<usize>(),
        ],
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let limit = export_page_limit(&limits, max_response_bytes);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit));
        if max_response_bytes <= 4096 {
            prop_assert_eq!(limit, 1);
        }
    }

    #[test]
    fn proptest_export_object_wire_json_roundtrip_and_deny_unknown(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..8),
        bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let obj = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let encoded = serde_json::to_vec(&obj)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportObjectWire failed: {err}")))?;
        let decoded: ExportObjectWire = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportObjectWire failed: {err}")))?;
        prop_assert_eq!(decoded, obj);

        let mut value: serde_json::Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("to Value failed: {err}")))?;
        if let Some(map) = value.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        let with_extra = serde_json::to_vec(&value)
            .map_err(|err| TestCaseError::fail(format!("serialize extra failed: {err}")))?;
        prop_assert!(serde_json::from_slice::<ExportObjectWire>(&with_extra).is_err());
    }

    #[test]
    fn proptest_export_blob_wire_json_roundtrip_and_deny_unknown(
        hash in "[0-9a-f]{64}",
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let blob = ExportBlobWire { hash, bytes };
        let encoded = serde_json::to_vec(&blob)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportBlobWire failed: {err}")))?;
        let decoded: ExportBlobWire = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportBlobWire failed: {err}")))?;
        prop_assert_eq!(decoded, blob);

        let mut value: serde_json::Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("to Value failed: {err}")))?;
        if let Some(map) = value.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::Value::Null);
        }
        let with_extra = serde_json::to_vec(&value)
            .map_err(|err| TestCaseError::fail(format!("serialize extra failed: {err}")))?;
        prop_assert!(serde_json::from_slice::<ExportBlobWire>(&with_extra).is_err());
    }
}

#[test]
fn export_constants_are_positive() {
    assert!(MAX_EXPORT_PAGE >= 1);
    assert!(EXPORT_RESTARTS >= 1);
}

//! Property-based tests for `id_sync::bridge_export`.
//!
//! Covers `export_page_limit` clamping, monotonicity, and overflow safety,
//! plus `ExportObjectWire` and `ExportBlobWire` JSON round-trips and
//! `deny_unknown_fields` enforcement.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

#[test]
fn export_constants_and_extreme_bounds_never_overflow() {
    assert!(MAX_EXPORT_PAGE >= 1);
    assert!(EXPORT_RESTARTS >= 1);

    let zero_limits = BridgeLimits {
        max_event_bytes: 0,
        ..BridgeLimits::default()
    };
    assert_eq!(export_page_limit(&zero_limits, 0), 1);
    assert_eq!(export_page_limit(&zero_limits, usize::MAX), MAX_EXPORT_PAGE);

    let max_limits = BridgeLimits {
        max_event_bytes: usize::MAX,
        ..BridgeLimits::default()
    };
    assert_eq!(export_page_limit(&max_limits, 0), 1);
    assert_eq!(export_page_limit(&max_limits, usize::MAX), 1);
}

proptest! {
    #[test]
    fn export_page_limit_is_clamped_and_monotonic(
        event_small in 0usize..1_000_000,
        event_delta in 0usize..1_000_000,
        budget_small in 0usize..10_000_000,
        budget_delta in 0usize..10_000_000,
    ) {
        let event_large = event_small.saturating_add(event_delta);
        let budget_large = budget_small.saturating_add(budget_delta);

        let limits_small = BridgeLimits {
            max_event_bytes: event_small,
            ..BridgeLimits::default()
        };
        let limits_large = BridgeLimits {
            max_event_bytes: event_large,
            ..BridgeLimits::default()
        };

        let page_small_budget = export_page_limit(&limits_small, budget_small);
        let page_large_budget = export_page_limit(&limits_small, budget_large);
        let page_large_event = export_page_limit(&limits_large, budget_large);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_small_budget));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_large_budget));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_large_event));

        // Larger response budget never shrinks the page limit.
        prop_assert!(page_large_budget >= page_small_budget);
        // Larger per-event bound never expands the page limit.
        prop_assert!(page_large_event <= page_large_budget);
    }

    #[test]
    fn export_object_wire_json_round_trip_and_denies_unknown_fields(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..4),
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let wire = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let encoded = serde_json::to_vec(&wire)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ExportObjectWire = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);

        let mut value = serde_json::to_value(&decoded)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(value).is_err());
    }

    #[test]
    fn export_blob_wire_json_round_trip_and_denies_unknown_fields(
        hash in "[0-9a-f]{64}",
        bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let wire = ExportBlobWire { hash, bytes };
        let encoded = serde_json::to_vec(&wire)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ExportBlobWire = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &wire);

        let mut value = serde_json::to_value(&decoded)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(42));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(value).is_err());
    }
}

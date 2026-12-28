//! Property-based tests for `id_sync::bridge_export` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `export_page_limit` clamping (`1..=MAX_EXPORT_PAGE`) and monotonicity
//! with respect to `max_response_bytes` and `BridgeLimits::max_event_bytes`,
//! plus `ExportObjectWire` and `ExportBlobWire` JSON serde round-trips and
//! `deny_unknown_fields` enforcement.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

fn arb_hex64() -> impl Strategy<Value = String> {
    let hex_chars: Vec<u8> = b"0123456789abcdef".to_vec();
    prop::collection::vec(proptest::sample::select(hex_chars), 64..=64)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

#[test]
fn export_constants_match_contract() {
    assert_eq!(MAX_EXPORT_PAGE, 1024);
    assert_eq!(EXPORT_RESTARTS, 3);
}

proptest! {
    #[test]
    fn export_page_limit_is_clamped_and_monotone(
        max_event_a in 0_usize..=500_000_usize,
        max_event_b in 0_usize..=500_000_usize,
        max_resp_a in 0_usize..=100_000_000_usize,
        max_resp_b in 0_usize..=100_000_000_usize,
    ) {
        let mut limits_lo_ev = BridgeLimits::default();
        limits_lo_ev.max_event_bytes = max_event_a.min(max_event_b);
        let mut limits_hi_ev = BridgeLimits::default();
        limits_hi_ev.max_event_bytes = max_event_a.max(max_event_b);

        let resp_lo = max_resp_a.min(max_resp_b);
        let resp_hi = max_resp_a.max(max_resp_b);

        let lim_lo_resp = export_page_limit(&limits_lo_ev, resp_lo);
        let lim_hi_resp = export_page_limit(&limits_lo_ev, resp_hi);
        let lim_hi_ev = export_page_limit(&limits_hi_ev, resp_hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_lo_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_hi_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_hi_ev));

        // Larger response budget never reduces the page limit.
        prop_assert!(lim_hi_resp >= lim_lo_resp);
        // Larger per-event ceiling never increases the page limit.
        prop_assert!(lim_hi_ev <= lim_hi_resp);
    }

    #[test]
    fn export_object_wire_json_roundtrip_and_denies_unknown_fields(
        hash in arb_hex64(),
        signer in arb_hex64(),
        signature in arb_hex64(),
        blob_refs in prop::collection::vec(arb_hex64(), 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let obj = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let encoded = match serde_json::to_string(&obj) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ExportObjectWire = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, obj);

        let mut val = match serde_json::from_str::<serde_json::Value>(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("value parse failed: {err}"))),
        };
        if let Some(map) = val.as_object_mut() {
            map.insert("unexpected_extra_field".to_owned(), serde_json::Value::Bool(true));
        }
        let extra_res = serde_json::from_value::<ExportObjectWire>(val);
        prop_assert!(extra_res.is_err());
    }

    #[test]
    fn export_blob_wire_json_roundtrip_and_denies_unknown_fields(
        hash in arb_hex64(),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let blob = ExportBlobWire { hash, bytes };
        let encoded = match serde_json::to_string(&blob) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ExportBlobWire = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, blob);

        let mut val = match serde_json::from_str::<serde_json::Value>(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("value parse failed: {err}"))),
        };
        if let Some(map) = val.as_object_mut() {
            map.insert("unexpected_extra_field".to_owned(), serde_json::Value::Bool(true));
        }
        let extra_res = serde_json::from_value::<ExportBlobWire>(val);
        prop_assert!(extra_res.is_err());
    }
}

//! Property-based audit suite for `id_sync::bridge_export` (Run 176, Refs #29830).
//!
//! Covers:
//! - `export_page_limit` clamping (`1..=MAX_EXPORT_PAGE`), overflow-free boundary
//!   arithmetic (`0`, `usize::MAX`), and monotonicity with respect to both
//!   `max_response_bytes` and `BridgeLimits::max_event_bytes`,
//! - `ExportObjectWire` and `ExportBlobWire` JSON round-trips and strict
//!   `#[serde(deny_unknown_fields)]` rejection of unexpected keys,
//! - `ExportPage`, `PagedExport`, and module constant invariants.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, ExportPage, MAX_EXPORT_PAGE, PagedExport,
    export_page_limit,
};
use proptest::prelude::*;

fn arb_hex64() -> impl Strategy<Value = String> {
    prop::collection::vec(0_u8..16_u8, 64).prop_map(|nibbles| {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        nibbles
            .into_iter()
            .map(|n| char::from(HEX[usize::from(n)]))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn export_page_limit_stays_clamped_and_monotone_without_overflow(
        ev_a in any::<usize>(),
        ev_b in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let (ev_lo, ev_hi) = if ev_a <= ev_b { (ev_a, ev_b) } else { (ev_b, ev_a) };
        let (resp_lo, resp_hi) = if resp_a <= resp_b { (resp_a, resp_b) } else { (resp_b, resp_a) };

        let lim_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let lim_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let page_lo_resp = export_page_limit(&lim_lo, resp_lo);
        let page_hi_resp = export_page_limit(&lim_lo, resp_hi);
        let page_hi_ev = export_page_limit(&lim_hi, resp_hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_lo_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_hi_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_hi_ev));

        // Larger response budget never shrinks the page limit.
        prop_assert!(page_hi_resp >= page_lo_resp);
        // Larger per-event size never increases the page limit.
        prop_assert!(page_hi_ev <= page_hi_resp);
    }

    #[test]
    fn export_object_wire_roundtrips_json_and_rejects_unknown_fields(
        hash in arb_hex64(),
        signer in arb_hex64(),
        signature in arb_hex64(),
        blob_refs in prop::collection::vec(arb_hex64(), 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
        extra_key in "[a-z]{3,12}",
    ) {
        let wire = ExportObjectWire {
            hash,
            signer,
            signature,
            blob_refs,
            bytes,
        };
        let encoded = serde_json::to_string(&wire)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportObjectWire failed: {err}")))?;
        let decoded: ExportObjectWire = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportObjectWire failed: {err}")))?;
        prop_assert_eq!(decoded, wire);

        // Injecting an unknown top-level field must fail due to deny_unknown_fields.
        if !matches!(
            extra_key.as_str(),
            "hash" | "signer" | "signature" | "blob_refs" | "bytes"
        ) {
            let mut val: serde_json::Value = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("parse JSON value failed: {err}")))?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert(extra_key, serde_json::Value::Bool(true));
                let rejected: Result<ExportObjectWire, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err(), "unknown field must be rejected");
            }
        }
    }

    #[test]
    fn export_blob_wire_roundtrips_json_and_rejects_unknown_fields(
        hash in arb_hex64(),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
        extra_key in "[a-z]{3,12}",
    ) {
        let wire = ExportBlobWire { hash, bytes };
        let encoded = serde_json::to_string(&wire)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportBlobWire failed: {err}")))?;
        let decoded: ExportBlobWire = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportBlobWire failed: {err}")))?;
        prop_assert_eq!(decoded, wire);

        if !matches!(extra_key.as_str(), "hash" | "bytes") {
            let mut val: serde_json::Value = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("parse JSON value failed: {err}")))?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert(extra_key, serde_json::Value::Null);
                let rejected: Result<ExportBlobWire, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err(), "unknown field must be rejected");
            }
        }
    }
}

#[test]
fn bridge_export_constants_and_extremal_page_limits_are_sane() -> Result<(), String> {
    if MAX_EXPORT_PAGE != 1024 || EXPORT_RESTARTS == 0 {
        return Err(format!(
            "unexpected constants: MAX_EXPORT_PAGE={MAX_EXPORT_PAGE}, EXPORT_RESTARTS={EXPORT_RESTARTS}"
        ));
    }
    let zero_lim = BridgeLimits {
        max_event_bytes: 0,
        ..BridgeLimits::default()
    };
    let max_lim = BridgeLimits {
        max_event_bytes: usize::MAX,
        ..BridgeLimits::default()
    };
    if export_page_limit(&zero_lim, 0) != 1 {
        return Err("zero response budget must clamp to 1".to_owned());
    }
    if export_page_limit(&max_lim, usize::MAX) != 1 {
        return Err("usize::MAX event size must clamp to 1 without overflow".to_owned());
    }
    if export_page_limit(&zero_lim, usize::MAX) != MAX_EXPORT_PAGE {
        return Err(
            "unbounded response budget with zero event size must clamp to MAX_EXPORT_PAGE"
                .to_owned(),
        );
    }

    let page = ExportPage {
        objects: Vec::new(),
        next: None,
        watermark: 0,
    };
    let export = PagedExport {
        objects: Vec::new(),
        blobs: Vec::new(),
        watermark: page.watermark,
        pages: 1,
        restarts: 0,
    };
    if export.clone() != export || format!("{export:?}").is_empty() {
        return Err("PagedExport Clone/Debug/PartialEq invariant failed".to_owned());
    }
    Ok(())
}

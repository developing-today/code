//! Property-based integration tests for `id_sync::bridge_export` (Crate Audit 1A).
//!
//! Covers `export_page_limit` clamping, overflow safety, and monotonicity,
//! `ExportObjectWire` / `ExportBlobWire` JSON round-trip and `deny_unknown_fields`,
//! and fail-closed validation of `export_page` limits/cursors and `export_blob`
//! SHA-256 hex identifiers before any network request is issued.

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use proptest::prelude::*;

struct NeverCalledHttp {
    calls: usize,
}

impl BridgeHttp for NeverCalledHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, _request: HttpRequest) -> Result<HttpResponse> {
        self.calls = self.calls.saturating_add(1);
        bail!("network should not be called on invalid input")
    }
}

fn make_client() -> Result<BridgeHttpClient, TestCaseError> {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    BridgeHttpClient::new("https://hosted.example", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", key)
        .map_err(|err| TestCaseError::fail(format!("BridgeHttpClient::new failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `export_page_limit` always stays within `1..=MAX_EXPORT_PAGE` without
    /// overflow and is monotonic in both `max_response_bytes` and `max_event_bytes`.
    #[test]
    fn export_page_limit_bounds_and_monotonicity(
        ev_small in 0_usize..=1_000_000_usize,
        ev_delta in 0_usize..=1_000_000_usize,
        resp_small in 0_usize..=16_000_000_usize,
        resp_delta in 0_usize..=16_000_000_usize,
    ) {
        let ev_large = ev_small.saturating_add(ev_delta);
        let resp_large = resp_small.saturating_add(resp_delta);

        let limits_small = BridgeLimits {
            max_event_bytes: ev_small,
            ..BridgeLimits::default()
        };
        let limits_large = BridgeLimits {
            max_event_bytes: ev_large,
            ..BridgeLimits::default()
        };

        let a = export_page_limit(&limits_small, resp_small);
        let b = export_page_limit(&limits_small, resp_large);
        let c = export_page_limit(&limits_large, resp_large);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&a));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&b));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&c));

        // Larger response budget never shrinks the page limit.
        prop_assert!(b >= a);
        // Larger per-event bound never grows the page limit.
        prop_assert!(c <= b);

        // Extreme boundary values never panic or overflow.
        let extreme_limits = BridgeLimits {
            max_event_bytes: usize::MAX,
            ..BridgeLimits::default()
        };
        prop_assert_eq!(export_page_limit(&extreme_limits, 0), 1);
        prop_assert_eq!(export_page_limit(&extreme_limits, usize::MAX), 1);
        let zero_limits = BridgeLimits {
            max_event_bytes: 0,
            ..BridgeLimits::default()
        };
        prop_assert_eq!(export_page_limit(&zero_limits, usize::MAX), MAX_EXPORT_PAGE);
    }

    /// `ExportObjectWire` and `ExportBlobWire` round-trip through JSON and
    /// reject unknown trailing fields via `#[serde(deny_unknown_fields)]`.
    #[test]
    fn wire_types_json_round_trip_and_deny_unknown_fields(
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
        let Ok(obj_json) = serde_json::to_vec(&obj) else {
            return Err(TestCaseError::fail("ExportObjectWire serialize failed"));
        };
        let Ok(decoded_obj) = serde_json::from_slice::<ExportObjectWire>(&obj_json) else {
            return Err(TestCaseError::fail("ExportObjectWire deserialize failed"));
        };
        prop_assert_eq!(&decoded_obj, &obj);

        let Ok(mut obj_val) = serde_json::to_value(&obj) else {
            return Err(TestCaseError::fail("to_value failed"));
        };
        if let Some(map) = obj_val.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());

        let blob = ExportBlobWire { hash, bytes };
        let Ok(blob_json) = serde_json::to_vec(&blob) else {
            return Err(TestCaseError::fail("ExportBlobWire serialize failed"));
        };
        let Ok(decoded_blob) = serde_json::from_slice::<ExportBlobWire>(&blob_json) else {
            return Err(TestCaseError::fail("ExportBlobWire deserialize failed"));
        };
        prop_assert_eq!(&decoded_blob, &blob);

        let Ok(mut blob_val) = serde_json::to_value(&blob) else {
            return Err(TestCaseError::fail("blob to_value failed"));
        };
        if let Some(map) = blob_val.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());
    }

    /// `export_page` rejects out-of-range limits and malformed `after` cursors,
    /// and `export_blob` rejects non-64-lowercase-hex hashes before any HTTP call.
    #[test]
    fn client_rejects_invalid_limits_cursors_and_hashes_before_network(
        over_delta in 1_usize..=100_usize,
        bad_cursor in "[g-zG-Z0-9_-]{0,40}",
        bad_hash in "[g-zG-Z0-9_-]{0,63}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime failed: {err}")))?;
        let client = make_client()?;
        let mut http = NeverCalledHttp { calls: 0 };

        let res_zero = rt.block_on(client.export_page(&mut http, None, 0));
        prop_assert!(res_zero.is_err());

        let over_limit = MAX_EXPORT_PAGE.saturating_add(over_delta);
        let res_over = rt.block_on(client.export_page(&mut http, None, over_limit));
        prop_assert!(res_over.is_err());

        let res_cursor = rt.block_on(client.export_page(&mut http, Some(&bad_cursor), 1));
        prop_assert!(res_cursor.is_err());

        let res_blob = rt.block_on(client.export_blob(&mut http, &bad_hash));
        prop_assert!(res_blob.is_err());

        prop_assert_eq!(http.calls, 0);
    }
}

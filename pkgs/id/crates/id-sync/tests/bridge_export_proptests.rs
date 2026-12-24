//! Property-based tests for `id_sync::bridge_export` page-limit bounds,
//! wire serde round-trips, and pre-network cursor/hash/limit validation.

use std::future::Future;

use anyhow::{Result, bail};
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct NeverCalledHttp;

impl BridgeHttp for NeverCalledHttp {
    fn request(
        &mut self,
        _request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        async { bail!("transport must not be called for invalid export parameters") }
    }
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn export_page_limit_stays_clamped_and_overflow_free(
        max_event_bytes in prop_oneof![
            Just(0_usize),
            Just(1_usize),
            Just(usize::MAX / 4),
            Just(usize::MAX),
            any::<usize>(),
        ],
        max_response_bytes in prop_oneof![
            Just(0_usize),
            Just(4096_usize),
            Just(usize::MAX),
            any::<usize>(),
        ],
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let page_limit = export_page_limit(&limits, max_response_bytes);
        prop_assert!(page_limit >= 1);
        prop_assert!(page_limit <= MAX_EXPORT_PAGE);
    }

    #[test]
    fn export_page_limit_is_monotonic_in_response_and_anti_monotonic_in_event_size(
        event_a in 0_usize..=1_000_000,
        event_b in 0_usize..=1_000_000,
        resp_a in 0_usize..=16_000_000,
        resp_b in 0_usize..=16_000_000,
    ) {
        let (ev_lo, ev_hi) = if event_a <= event_b { (event_a, event_b) } else { (event_b, event_a) };
        let (rs_lo, rs_hi) = if resp_a <= resp_b { (resp_a, resp_b) } else { (resp_b, resp_a) };

        let lim_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let lim_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        prop_assert!(export_page_limit(&lim_lo, rs_lo) <= export_page_limit(&lim_lo, rs_hi));
        prop_assert!(export_page_limit(&lim_lo, rs_hi) >= export_page_limit(&lim_hi, rs_hi));
    }

    #[test]
    fn export_object_and_blob_wire_json_round_trip(
        hash in hex64_strategy(),
        signer in hex64_strategy(),
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec(hex64_strategy(), 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let obj_json = serde_json::to_vec(&obj)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportObjectWire: {err}")))?;
        let obj_back: ExportObjectWire = serde_json::from_slice(&obj_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportObjectWire: {err}")))?;
        prop_assert_eq!(obj_back, obj);

        let blob = ExportBlobWire { hash, bytes };
        let blob_json = serde_json::to_vec(&blob)
            .map_err(|err| TestCaseError::fail(format!("serialize ExportBlobWire: {err}")))?;
        let blob_back: ExportBlobWire = serde_json::from_slice(&blob_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize ExportBlobWire: {err}")))?;
        prop_assert_eq!(blob_back, blob);
    }

    #[test]
    fn export_page_and_blob_reject_invalid_inputs_before_transport(
        over_delta in 1_usize..=10_000,
        bad_cursor in prop_oneof![
            Just(String::new()),
            "[0-9a-f]{1,63}:[0-9]{1,6}",
            "[0-9a-f]{64}:",
            "[0-9a-f]{64}:[a-z]{1,6}",
            "[0-9A-F]{64}:1",
        ],
        bad_hash in prop_oneof![
            Just(String::new()),
            "[0-9a-f]{1,63}",
            "[0-9a-f]{65,70}",
            "[A-F]{64}",
            "[g-z]{64}",
        ],
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build: {err}")))?;
        let client = BridgeHttpClient::new(
            "binding-1",
            SigningKey::from_bytes(&[7_u8; 32]),
            "https://bridge.example",
        );

        rt.block_on(async {
            let mut http = NeverCalledHttp;
            let zero_err = client.export_page(&mut http, None, 0).await;
            prop_assert!(zero_err.is_err());

            let over_limit = MAX_EXPORT_PAGE.saturating_add(over_delta);
            let over_err = client.export_page(&mut http, None, over_limit).await;
            prop_assert!(over_err.is_err());

            let cursor_err = client.export_page(&mut http, Some(&bad_cursor), 1).await;
            prop_assert!(cursor_err.is_err());

            let blob_err = client.export_blob(&mut http, &bad_hash).await;
            prop_assert!(blob_err.is_err());

            Ok(())
        })?;
    }
}

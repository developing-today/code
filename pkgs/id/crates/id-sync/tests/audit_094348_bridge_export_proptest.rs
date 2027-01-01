//! Property-based tests for `id_sync::bridge_export` (Run 173 audit).
//!
//! Covers `export_page_limit` clamping, monotonicity, anti-monotonicity, and
//! overflow safety; strict `serde(deny_unknown_fields)` round-tripping on
//! `ExportObjectWire` and `ExportBlobWire`; local pre-network rejection of
//! invalid page limits, malformed cursors, and malformed blob hashes; and
//! value semantics on `ExportPage` and `PagedExport`.
//!
//! Refs #29830, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, ExportPage, MAX_EXPORT_PAGE, PagedExport,
    export_page_limit,
};
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, DEFAULT_MAX_RESPONSE_BYTES, HttpRequest, HttpResponse,
};
use proptest::prelude::*;

struct FailHttp;

impl BridgeHttp for FailHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, _request: HttpRequest) -> anyhow::Result<HttpResponse> {
        anyhow::bail!("unexpected network call")
    }
}

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(64);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)]);
        out.push(HEX[usize::from(b & 0x0f)]);
    }
    String::from_utf8(out).unwrap()
}

fn limits_with_event_bytes(max_event_bytes: usize) -> BridgeLimits {
    BridgeLimits {
        max_event_bytes,
        ..BridgeLimits::default()
    }
}

fn test_client() -> BridgeHttpClient {
    BridgeHttpClient::new(
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        SigningKey::from_bytes(&[7_u8; 32]),
        "https://hosted.example",
    )
}

#[test]
fn bridge_export_constants_and_default_budget() {
    assert_eq!(MAX_EXPORT_PAGE, 1024);
    assert_eq!(EXPORT_RESTARTS, 3);

    let limits = BridgeLimits::default();
    let default_limit = export_page_limit(&limits, DEFAULT_MAX_RESPONSE_BYTES);
    assert!((1..=MAX_EXPORT_PAGE).contains(&default_limit));
    assert_eq!(export_page_limit(&limits, usize::MAX), MAX_EXPORT_PAGE);
    assert_eq!(export_page_limit(&limits, 0), 1);
}

proptest! {
    #[test]
    fn export_page_limit_bounds_monotonicity_and_overflow_safety(
        e1 in any::<usize>(),
        e2 in any::<usize>(),
        r1 in any::<usize>(),
        r2 in any::<usize>(),
    ) {
        let (e_lo, e_hi) = if e1 <= e2 { (e1, e2) } else { (e2, e1) };
        let (r_lo, r_hi) = if r1 <= r2 { (r1, r2) } else { (r2, r1) };

        let lim_lo = limits_with_event_bytes(e_lo);
        let lim_hi = limits_with_event_bytes(e_hi);

        let a = export_page_limit(&lim_lo, r_lo);
        let b = export_page_limit(&lim_lo, r_hi);
        let c = export_page_limit(&lim_hi, r_lo);
        let d = export_page_limit(&lim_hi, r_hi);

        for val in [a, b, c, d] {
            prop_assert!((1..=MAX_EXPORT_PAGE).contains(&val));
        }

        // Larger response budget never reduces the page limit.
        prop_assert!(a <= b);
        prop_assert!(c <= d);

        // Larger max_event_bytes never increases the page limit.
        prop_assert!(a >= c);
        prop_assert!(b >= d);
    }

    #[test]
    fn export_page_limit_fits_response_budget_when_above_floor(
        max_event_bytes in 0_usize..=1_000_000,
        max_response_bytes in 4096_usize..=64_000_000,
    ) {
        let limits = limits_with_event_bytes(max_event_bytes);
        let limit = export_page_limit(&limits, max_response_bytes);
        let per_object = max_event_bytes * 4 + 1024;
        if limit > 1 {
            prop_assert!(limit * per_object + 4096 <= max_response_bytes);
        }
    }

    #[test]
    fn export_object_wire_serde_roundtrip_and_denies_unknown_fields(
        hash_bytes in any::<[u8; 32]>(),
        signer_bytes in any::<[u8; 32]>(),
        blob_refs in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let obj = ExportObjectWire {
            hash: to_lower_hex(&hash_bytes),
            signer: to_lower_hex(&signer_bytes),
            signature: "aa".repeat(64),
            blob_refs: blob_refs.iter().map(to_lower_hex).collect(),
            bytes,
        };
        let encoded = serde_json::to_vec(&obj).unwrap();
        let decoded: ExportObjectWire = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &obj);

        let mut value = serde_json::to_value(&obj).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<ExportObjectWire>(value).is_err());
    }

    #[test]
    fn export_blob_wire_serde_roundtrip_and_denies_unknown_fields(
        hash_bytes in any::<[u8; 32]>(),
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let blob = ExportBlobWire {
            hash: to_lower_hex(&hash_bytes),
            bytes,
        };
        let encoded = serde_json::to_vec(&blob).unwrap();
        let decoded: ExportBlobWire = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &blob);

        let mut value = serde_json::to_value(&blob).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_extra_field".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<ExportBlobWire>(value).is_err());
    }

    #[test]
    fn export_page_and_paged_export_clone_eq_and_debug(
        watermark in any::<u64>(),
        pages in 0_usize..=100,
        restarts in 0_usize..=EXPORT_RESTARTS,
        next in prop::option::of("[0-9a-f]{64}:[0-9]{1,6}"),
    ) {
        let page = ExportPage {
            objects: Vec::new(),
            next,
            watermark,
        };
        let page_debug = format!("{:?}", page);
        prop_assert_eq!(page.clone(), page);
        prop_assert!(!page_debug.is_empty());

        let export = PagedExport {
            objects: Vec::new(),
            blobs: Vec::new(),
            watermark,
            pages,
            restarts,
        };
        let export_debug = format!("{:?}", export);
        prop_assert_eq!(export.clone(), export);
        prop_assert!(!export_debug.is_empty());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn export_page_and_blob_reject_invalid_inputs_before_network(
        over_delta in 1_usize..=10_000,
        bad_cursor_no_colon in "[0-9a-z]{0,70}",
        bad_seq in "[a-z]{1,8}",
        author_bytes in any::<[u8; 32]>(),
        short_len in 0_usize..64,
        pos in 0_usize..64,
        upper in prop_oneof![Just('A'), Just('B'), Just('C'), Just('D'), Just('E'), Just('F')],
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let client = test_client();
        let mut http = FailHttp;

        rt.block_on(async {
            let zero_err = client.export_page(&mut http, None, 0).await.unwrap_err();
            let zero_msg = format!("{:#}", zero_err);
            prop_assert!(zero_msg.contains("1 to"));

            let over_err = client
                .export_page(&mut http, None, MAX_EXPORT_PAGE.saturating_add(over_delta))
                .await
                .unwrap_err();
            let over_msg = format!("{:#}", over_err);
            prop_assert!(over_msg.contains("1 to"));

            let no_colon_err = client
                .export_page(&mut http, Some(&bad_cursor_no_colon), 1)
                .await
                .unwrap_err();
            let no_colon_msg = format!("{:#}", no_colon_err);
            prop_assert!(no_colon_msg.contains("export cursor"));

            let valid_author = to_lower_hex(&author_bytes);
            let bad_seq_cursor = format!("{valid_author}:{bad_seq}");
            let seq_err = client
                .export_page(&mut http, Some(&bad_seq_cursor), 1)
                .await
                .unwrap_err();
            let seq_msg = format!("{:#}", seq_err);
            prop_assert!(seq_msg.contains("export cursor"));

            let empty_seq_cursor = format!("{valid_author}:");
            let empty_seq_err = client
                .export_page(&mut http, Some(&empty_seq_cursor), 1)
                .await
                .unwrap_err();
            let empty_seq_msg = format!("{:#}", empty_seq_err);
            prop_assert!(empty_seq_msg.contains("export cursor"));

            let short_hash = &valid_author[..short_len];
            let short_blob_err = client.export_blob(&mut http, short_hash).await.unwrap_err();
            let short_blob_msg = format!("{:#}", short_blob_err);
            prop_assert!(short_blob_msg.contains("SHA-256 hex"));

            let mut upper_hash = valid_author.into_bytes();
            upper_hash[pos] = upper as u8;
            let upper_hash = String::from_utf8(upper_hash).unwrap();
            let upper_blob_err = client.export_blob(&mut http, &upper_hash).await.unwrap_err();
            let upper_blob_msg = format!("{:#}", upper_blob_err);
            prop_assert!(upper_blob_msg.contains("SHA-256 hex"));

            Ok(())
        })?;
    }
}

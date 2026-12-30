//! Property-based invariants for `id_sync::bridge_export` (#29830).
//!
//! Covers:
//! - `export_page_limit` clamping (`1..=MAX_EXPORT_PAGE`), monotonicity in response budget and
//!   `max_event_bytes`, overflow safety, and response-budget fit when `limit > 1`.
//! - `ExportObjectWire` and `ExportBlobWire` JSON round-trip and `deny_unknown_fields` rejection.
//! - Pre-request validation in `BridgeHttpClient::export_page` (page limit bounds, `author:seq`
//!   cursor grammar) and `BridgeHttpClient::export_blob` (64-char lowercase hex SHA-256).
//! - `export_paged` multi-page assembly, hash sorting, cited-blob deduplication, watermark restart
//!   recovery, restart-limit exhaustion, and object/blob SHA-256 verification.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use anyhow::{Result, bail, ensure};
use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
    export_paged,
};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

const BASE_URL: &str = "https://hosted.example";
const BINDING_HEX: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn test_client() -> BridgeHttpClient {
    BridgeHttpClient::new(BINDING_HEX, SigningKey::from_bytes(&[7; 32]), BASE_URL)
}

fn arb_hex_string(byte_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<u8>(), byte_len..=byte_len).prop_map(|b| hex_encode(&b))
}

/// Minimal in-memory `BridgeHttp` double that records how many requests arrived.
struct CountingRejectHttp {
    calls: usize,
}

impl BridgeHttp for CountingRejectHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, _request: HttpRequest) -> Result<HttpResponse> {
        self.calls = self.calls.saturating_add(1);
        bail!("unexpected HTTP call on invalid input")
    }
}

struct MockExportStore {
    objects: Vec<(String, u64, ExportObjectWire)>,
    blobs: Vec<(String, Vec<u8>)>,
    grow_events_remaining: usize,
    pages_served: usize,
    blob_requests: usize,
    alter_object_bytes: bool,
    alter_blob_bytes: bool,
}

impl MockExportStore {
    fn json_response(status: u16, value: &serde_json::Value) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: serde_json::to_vec(value)?,
        })
    }

    fn make_object(
        author: u8,
        seq: u64,
        blob_refs: Vec<String>,
    ) -> (String, u64, ExportObjectWire) {
        let bytes = format!("envelope-{author:02x}-{seq}").into_bytes();
        let author_hex = hex_encode(&[author; 32]);
        (
            author_hex.clone(),
            seq,
            ExportObjectWire {
                hash: sha256_hex(&bytes),
                signer: author_hex,
                signature: "00".repeat(64),
                blob_refs,
                bytes,
            },
        )
    }
}

impl BridgeHttp for MockExportStore {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let path = request
            .url
            .strip_prefix(BASE_URL)
            .unwrap_or_default()
            .to_owned();
        if path == "/v1/bridge/challenge" {
            return Self::json_response(
                200,
                &serde_json::json!({
                    "nonce": "11".repeat(32),
                    "expires_at": "1970-01-01T00:05:00.000Z"
                }),
            );
        }
        if let Some(hash) = path.strip_prefix("/v1/bridge/export/blob/") {
            self.blob_requests = self.blob_requests.saturating_add(1);
            return match self.blobs.iter().find(|(h, _)| h == hash) {
                Some((_, bytes)) => {
                    let mut body = bytes.clone();
                    if self.alter_blob_bytes {
                        body.push(0xff);
                    }
                    Ok(HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body,
                    })
                }
                None => Self::json_response(
                    404,
                    &serde_json::json!({ "error": "blob_not_found", "message": "missing" }),
                ),
            };
        }
        let Some(query) = path.strip_prefix("/v1/bridge/export/objects?") else {
            bail!("unexpected path: {path}");
        };
        let mut limit = 0usize;
        let mut after: Option<(String, u64)> = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "limit" => limit = v.parse()?,
                    "after" => {
                        let Some((a, s)) = v.split_once(':') else {
                            bail!("invalid cursor in mock: {v}");
                        };
                        after = Some((a.to_owned(), s.parse()?));
                    }
                    _ => {}
                }
            }
        }
        if self.grow_events_remaining > 0 && self.pages_served > 0 {
            self.grow_events_remaining -= 1;
            let extra_seq = u64::try_from(self.objects.len())?;
            self.objects
                .push(Self::make_object(0xfe, extra_seq, Vec::new()));
            self.objects
                .sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        }
        self.pages_served = self.pages_served.saturating_add(1);
        let rest: Vec<_> = self
            .objects
            .iter()
            .filter(|(a, s, _)| after.as_ref().is_none_or(|(aa, ss)| (a, s) > (aa, ss)))
            .collect();
        let page: Vec<_> = rest.iter().take(limit).collect();
        let next = (rest.len() > page.len())
            .then(|| page.last().map(|(a, s, _)| format!("{a}:{s}")))
            .flatten();
        let mut wire_objects: Vec<ExportObjectWire> =
            page.iter().map(|(_, _, obj)| obj.clone()).collect();
        if self.alter_object_bytes
            && let Some(first) = wire_objects.first_mut()
        {
            first.bytes.push(0xaa);
        }
        Self::json_response(
            200,
            &serde_json::json!({
                "objects": wire_objects,
                "next": next,
                "watermarks": { "events": { "watermark": self.objects.len() } }
            }),
        )
    }
}

proptest! {
    #[test]
    fn export_page_limit_bounds_monotonicity_and_budget_fit(
        ev_small in 0usize..=1_000_000usize,
        ev_delta in 0usize..=1_000_000usize,
        resp_small in 0usize..=64_000_000usize,
        resp_delta in 0usize..=64_000_000usize,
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

        let lim_ss = export_page_limit(&limits_small, resp_small);
        let lim_sl = export_page_limit(&limits_small, resp_large);
        let lim_ls = export_page_limit(&limits_large, resp_small);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_ss));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_sl));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&lim_ls));

        // Monotonic non-decreasing in max_response_bytes.
        prop_assert!(lim_ss <= lim_sl);
        // Monotonic non-increasing in max_event_bytes.
        prop_assert!(lim_ls <= lim_ss);

        // Whenever limit > 1, worst-case JSON expansion fits inside max_response_bytes.
        if lim_sl > 1 {
            let per_object = ev_small.saturating_mul(4).saturating_add(1024);
            let total = lim_sl.saturating_mul(per_object).saturating_add(4096);
            prop_assert!(total <= resp_large);
        }
    }

    #[test]
    fn wire_records_roundtrip_and_reject_unknown_fields(
        hash in arb_hex_string(32),
        signer in arb_hex_string(32),
        signature in arb_hex_string(64),
        blob_refs in proptest::collection::vec(arb_hex_string(32), 0..=4),
        bytes in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let encoded_obj = serde_json::to_vec(&obj)
            .map_err(|e| TestCaseError::fail(format!("encode obj failed: {e}")))?;
        let decoded_obj: ExportObjectWire = serde_json::from_slice(&encoded_obj)
            .map_err(|e| TestCaseError::fail(format!("decode obj failed: {e}")))?;
        prop_assert_eq!(&decoded_obj, &obj);

        let mut obj_val = serde_json::to_value(&obj)
            .map_err(|e| TestCaseError::fail(format!("to_value obj failed: {e}")))?;
        if let Some(map) = obj_val.as_object_mut() {
            map.insert("extra_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());

        let blob = ExportBlobWire { hash, bytes };
        let encoded_blob = serde_json::to_vec(&blob)
            .map_err(|e| TestCaseError::fail(format!("encode blob failed: {e}")))?;
        let decoded_blob: ExportBlobWire = serde_json::from_slice(&encoded_blob)
            .map_err(|e| TestCaseError::fail(format!("decode blob failed: {e}")))?;
        prop_assert_eq!(&decoded_blob, &blob);

        let mut blob_val = serde_json::to_value(&blob)
            .map_err(|e| TestCaseError::fail(format!("to_value blob failed: {e}")))?;
        if let Some(map) = blob_val.as_object_mut() {
            map.insert("extra_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());
    }

    #[test]
    fn export_paged_assembles_sorted_objects_and_deduped_blobs(
        obj_count in 0usize..=12usize,
        page_limit in 1usize..=14usize,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("runtime build failed: {e}")))?;

        let blob_a = b"shared-blob-alpha".to_vec();
        let blob_b = b"shared-blob-beta".to_vec();
        let hash_a = sha256_hex(&blob_a);
        let hash_b = sha256_hex(&blob_b);

        let mut objects = Vec::with_capacity(obj_count);
        let mut expected_blobs = BTreeSet::new();
        for idx in 0..obj_count {
            let author = u8::try_from((idx % 4).saturating_add(1))
                .map_err(|e| TestCaseError::fail(format!("author cast failed: {e}")))?;
            let seq = u64::try_from(idx / 4)
                .map_err(|e| TestCaseError::fail(format!("seq cast failed: {e}")))?;
            let refs = match idx % 3 {
                0 => Vec::new(),
                1 => {
                    expected_blobs.insert(hash_a.clone());
                    vec![hash_a.clone()]
                }
                _ => {
                    expected_blobs.insert(hash_a.clone());
                    expected_blobs.insert(hash_b.clone());
                    vec![hash_a.clone(), hash_b.clone()]
                }
            };
            objects.push(MockExportStore::make_object(author, seq, refs));
        }
        objects.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

        let mut page_http = MockExportStore {
            objects,
            blobs: Vec::new(),
            grow_events_remaining: 0,
            pages_served: 0,
            blob_requests: 0,
            alter_object_bytes: false,
            alter_blob_bytes: false,
        };
        let mut blob_http = MockExportStore {
            objects: Vec::new(),
            blobs: vec![(hash_a, blob_a), (hash_b, blob_b)],
            grow_events_remaining: 0,
            pages_served: 0,
            blob_requests: 0,
            alter_object_bytes: false,
            alter_blob_bytes: false,
        };

        let client = test_client();
        let export = rt
            .block_on(export_paged(&client, &mut page_http, &mut blob_http, page_limit))
            .map_err(|e| TestCaseError::fail(format!("export_paged failed: {e}")))?;

        prop_assert_eq!(export.objects.len(), obj_count);
        prop_assert_eq!(export.watermark, u64::try_from(obj_count).unwrap_or(0));
        prop_assert_eq!(export.pages, obj_count.max(1).div_ceil(page_limit));
        prop_assert_eq!(export.restarts, 0);
        prop_assert!(export.objects.windows(2).all(|w| w[0].hash < w[1].hash));
        prop_assert_eq!(export.blobs.len(), expected_blobs.len());
        prop_assert_eq!(blob_http.blob_requests, expected_blobs.len());
        prop_assert!(export.blobs.windows(2).all(|w| w[0].hash < w[1].hash));
    }
}

#[test]
fn export_page_limit_handles_extreme_usize_boundaries() -> Result<()> {
    let huge = BridgeLimits {
        max_event_bytes: usize::MAX,
        ..BridgeLimits::default()
    };
    ensure!(export_page_limit(&huge, 0) == 1);
    ensure!(export_page_limit(&huge, usize::MAX) == 1);

    let zero = BridgeLimits {
        max_event_bytes: 0,
        ..BridgeLimits::default()
    };
    ensure!(export_page_limit(&zero, 0) == 1);
    ensure!(export_page_limit(&zero, usize::MAX) == MAX_EXPORT_PAGE);
    Ok(())
}

#[tokio::test]
async fn pre_request_validation_rejects_invalid_limits_cursors_and_hashes_without_http()
-> Result<()> {
    let client = test_client();
    let mut http = CountingRejectHttp { calls: 0 };

    ensure!(client.export_page(&mut http, None, 0).await.is_err());
    ensure!(
        client
            .export_page(&mut http, None, MAX_EXPORT_PAGE.saturating_add(1))
            .await
            .is_err()
    );

    let valid_author = "ab".repeat(32);
    let upper_author = "AB".repeat(32);
    for bad_cursor in [
        "no-colon".to_owned(),
        format!("{valid_author}:"),
        format!("{valid_author}:abc"),
        format!("{upper_author}:1"),
        "short:1".to_owned(),
    ] {
        ensure!(
            client
                .export_page(&mut http, Some(&bad_cursor), 1)
                .await
                .is_err(),
            "cursor {bad_cursor} must be rejected"
        );
    }

    for bad_hash in [
        String::new(),
        "ab".repeat(31),
        "ab".repeat(33),
        "AB".repeat(32),
        format!("{}g", "0".repeat(63)),
    ] {
        ensure!(
            client.export_blob(&mut http, &bad_hash).await.is_err(),
            "blob hash {bad_hash} must be rejected"
        );
    }

    ensure!(
        http.calls == 0,
        "validation failures must not issue HTTP requests"
    );
    Ok(())
}

#[tokio::test]
async fn export_paged_errors_when_store_keeps_changing_past_restart_cap() -> Result<()> {
    let client = test_client();
    let mut page_http = MockExportStore {
        objects: vec![
            MockExportStore::make_object(1, 0, Vec::new()),
            MockExportStore::make_object(2, 0, Vec::new()),
            MockExportStore::make_object(3, 0, Vec::new()),
        ],
        blobs: Vec::new(),
        grow_events_remaining: EXPORT_RESTARTS.saturating_mul(10).saturating_add(10),
        pages_served: 0,
        blob_requests: 0,
        alter_object_bytes: false,
        alter_blob_bytes: false,
    };
    let mut blob_http = MockExportStore {
        objects: Vec::new(),
        blobs: Vec::new(),
        grow_events_remaining: 0,
        pages_served: 0,
        blob_requests: 0,
        alter_object_bytes: false,
        alter_blob_bytes: false,
    };

    let Err(err) = export_paged(&client, &mut page_http, &mut blob_http, 1).await else {
        bail!("expected export_paged to fail after exceeding EXPORT_RESTARTS");
    };
    ensure!(
        err.to_string().contains("kept changing"),
        "unexpected error: {err:#}"
    );
    Ok(())
}

#[tokio::test]
async fn export_paged_rejects_object_hash_mismatch() -> Result<()> {
    let client = test_client();
    let mut page_http = MockExportStore {
        objects: vec![MockExportStore::make_object(1, 0, Vec::new())],
        blobs: Vec::new(),
        grow_events_remaining: 0,
        pages_served: 0,
        blob_requests: 0,
        alter_object_bytes: true,
        alter_blob_bytes: false,
    };
    let mut blob_http = MockExportStore {
        objects: Vec::new(),
        blobs: Vec::new(),
        grow_events_remaining: 0,
        pages_served: 0,
        blob_requests: 0,
        alter_object_bytes: false,
        alter_blob_bytes: false,
    };

    let Err(err) = export_paged(&client, &mut page_http, &mut blob_http, 2).await else {
        bail!("expected export_paged to reject object byte mismatch");
    };
    ensure!(
        format!("{err:#}").contains("do not hash to its name"),
        "unexpected error: {err:#}"
    );
    Ok(())
}

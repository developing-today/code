//! Property-based tests for `id_sync::bridge_export` (Refs #29830).
//!
//! Verifies `export_page_limit` bounds and monotonicity, `export_paged`
//! complete sorted snapshot reconstruction and single-fetch blob deduplication
//! across arbitrary page limits, watermark-change restart convergence, and
//! hash-mismatch rejection on corrupted blob payloads.

use std::collections::BTreeSet;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit, export_paged,
};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse};
use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

const BASE_URL: &str = "https://hosted.example";
const BINDING_ID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_encode(digest.as_slice())
}

fn make_object(author: u8, seq: u64, blob_ref: Option<&str>) -> (String, u64, ExportObjectWire) {
    let bytes = format!("bridge-export-envelope-{author}-{seq}").into_bytes();
    let signer = hex_encode(&[author; 32]);
    (
        signer.clone(),
        seq,
        ExportObjectWire {
            hash: sha256_hex(&bytes),
            signer,
            signature: "00".repeat(64),
            blob_refs: blob_ref.map(str::to_owned).into_iter().collect(),
            bytes,
        },
    )
}

struct MockExportServer {
    objects: Vec<(String, u64, ExportObjectWire)>,
    blobs: Vec<(String, Vec<u8>)>,
    grow_after_pages: Option<usize>,
    pages_served: usize,
    blob_requests: usize,
}

impl MockExportServer {
    fn json_response(status: u16, value: &serde_json::Value) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: serde_json::to_vec(value)?,
        })
    }
}

impl BridgeHttp for MockExportServer {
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
            self.blob_requests += 1;
            return match self.blobs.iter().find(|(h, _)| h == hash) {
                Some((_, bytes)) => Ok(HttpResponse {
                    status: 200,
                    headers: Vec::new(),
                    body: bytes.clone(),
                }),
                None => Self::json_response(
                    404,
                    &serde_json::json!({ "error": "blob_not_found", "message": "missing" }),
                ),
            };
        }
        let query = path
            .strip_prefix("/v1/bridge/export/objects?")
            .ok_or_else(|| anyhow::anyhow!("unexpected path: {path}"))?;
        let mut limit: usize = 1;
        let mut after: Option<(String, u64)> = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "limit" => limit = v.parse()?,
                    "after" => {
                        if let Some((a, s)) = v.split_once(':') {
                            after = Some((a.to_owned(), s.parse()?));
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.grow_after_pages == Some(self.pages_served) {
            self.objects.push(make_object(0xee, 99, None));
            self.objects
                .sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
            self.grow_after_pages = None;
        }
        self.pages_served += 1;

        let remaining: Vec<&(String, u64, ExportObjectWire)> = self
            .objects
            .iter()
            .filter(|(a, s, _)| match &after {
                Some((aa, ss)) => (a, *s) > (aa, *ss),
                None => true,
            })
            .collect();
        let slice_end = remaining.len().min(limit);
        let page_items = &remaining[..slice_end];
        let next = if remaining.len() > limit {
            page_items
                .last()
                .map(|(a, s, _)| format!("{a}:{s}"))
        } else {
            None
        };
        let objects: Vec<&ExportObjectWire> = page_items.iter().map(|(_, _, o)| o).collect();
        Self::json_response(
            200,
            &serde_json::json!({
                "objects": objects,
                "next": next,
                "watermarks": { "events": { "watermark": self.objects.len() as u64 } },
            }),
        )
    }
}

fn make_client() -> BridgeHttpClient {
    BridgeHttpClient::new(BINDING_ID, SigningKey::from_bytes(&[7; 32]), BASE_URL)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn export_page_limit_is_bounded_and_monotonic_in_response_budget(
        max_event_bytes in 64usize..16_384,
        b1 in 0usize..2_000_000,
        delta in 0usize..2_000_000,
    ) {
        let mut limits = BridgeLimits::default();
        limits.max_event_bytes = max_event_bytes;
        let l1 = export_page_limit(&limits, b1);
        let l2 = export_page_limit(&limits, b1.saturating_add(delta));
        prop_assert!(l1 >= 1);
        prop_assert!(l1 <= MAX_EXPORT_PAGE);
        prop_assert!(l2 >= 1);
        prop_assert!(l2 <= MAX_EXPORT_PAGE);
        prop_assert!(l1 <= l2);
    }

    #[test]
    fn export_paged_reconstructs_sorted_snapshot_and_deduplicates_blobs(
        obj_count in 1usize..=8,
        page_limit in 1usize..=6,
        blob_a in proptest::collection::vec(any::<u8>(), 1..32),
        blob_b in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(blob_a != blob_b);
        let hash_a = sha256_hex(&blob_a);
        let hash_b = sha256_hex(&blob_b);

        let mut objects = Vec::new();
        for idx in 0..obj_count {
            let blob_ref = if idx % 2 == 0 {
                Some(hash_a.as_str())
            } else {
                Some(hash_b.as_str())
            };
            objects.push(make_object((idx as u8) + 1, idx as u64, blob_ref));
        }
        objects.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));

        let expected_blob_count = if obj_count == 1 { 1 } else { 2 };
        let mut http = MockExportServer {
            objects: objects.clone(),
            blobs: vec![(hash_a.clone(), blob_a.clone()), (hash_b.clone(), blob_b.clone())],
            grow_after_pages: None,
            pages_served: 0,
            blob_requests: 0,
        };
        let mut blobs = MockExportServer {
            objects,
            blobs: vec![(hash_a, blob_a), (hash_b, blob_b)],
            grow_after_pages: None,
            pages_served: 0,
            blob_requests: 0,
        };

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        let export = rt
            .block_on(export_paged(&make_client(), &mut http, &mut blobs, page_limit))
            .map_err(|err| TestCaseError::fail(format!("export_paged failed: {err:#}")))?;

        prop_assert_eq!(export.objects.len(), obj_count);
        prop_assert_eq!(export.watermark, obj_count as u64);
        prop_assert_eq!(export.pages, obj_count.div_ceil(page_limit));
        prop_assert_eq!(export.restarts, 0);
        prop_assert!(export.objects.windows(2).all(|w| w[0].hash < w[1].hash));
        prop_assert_eq!(export.blobs.len(), expected_blob_count);
        prop_assert_eq!(blobs.blob_requests, expected_blob_count);
    }

    #[test]
    fn export_paged_restarts_on_watermark_advance_and_rejects_corrupt_blobs(
        obj_count in 3usize..=6,
        blob_bytes in proptest::collection::vec(any::<u8>(), 4..32),
    ) {
        let blob_hash = sha256_hex(&blob_bytes);
        let mut objects = Vec::new();
        for idx in 0..obj_count {
            objects.push(make_object((idx as u8) + 10, idx as u64, Some(&blob_hash)));
        }
        objects.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        // 1. Watermark advances after page 1 -> restarts cleanly and captures new object.
        let mut http = MockExportServer {
            objects: objects.clone(),
            blobs: vec![(blob_hash.clone(), blob_bytes.clone())],
            grow_after_pages: Some(1),
            pages_served: 0,
            blob_requests: 0,
        };
        let mut blobs = MockExportServer {
            objects: objects.clone(),
            blobs: vec![(blob_hash.clone(), blob_bytes.clone())],
            grow_after_pages: None,
            pages_served: 0,
            blob_requests: 0,
        };
        let export = rt
            .block_on(export_paged(&make_client(), &mut http, &mut blobs, 2))
            .map_err(|err| TestCaseError::fail(format!("restart export failed: {err:#}")))?;
        prop_assert_eq!(export.restarts, 1);
        prop_assert_eq!(export.objects.len(), obj_count + 1);
        prop_assert_eq!(export.watermark, (obj_count + 1) as u64);
        let unique_hashes: BTreeSet<&str> = export.objects.iter().map(|o| o.hash.as_str()).collect();
        prop_assert_eq!(unique_hashes.len(), obj_count + 1);

        // 2. Corrupted blob payload fails hash verification.
        let mut bad_bytes = blob_bytes;
        bad_bytes[0] ^= 0xff;
        let mut http_ok = MockExportServer {
            objects: objects.clone(),
            blobs: vec![],
            grow_after_pages: None,
            pages_served: 0,
            blob_requests: 0,
        };
        let mut blobs_bad = MockExportServer {
            objects,
            blobs: vec![(blob_hash, bad_bytes)],
            grow_after_pages: None,
            pages_served: 0,
            blob_requests: 0,
        };
        let corrupt_res = rt.block_on(export_paged(&make_client(), &mut http_ok, &mut blobs_bad, 4));
        prop_assert!(corrupt_res.is_err());
    }
}

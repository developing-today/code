//! Property-based tests for `id_sync::bridge_export`.
//!
//! Covers `export_page_limit` clamping/monotonicity/saturation across extreme
//! bounds, `ExportObjectWire` and `ExportBlobWire` serde JSON round-trips,
//! pre-flight validation of `export_page` limits/cursors and `export_blob`
//! hashes (zero HTTP requests on invalid inputs), and end-to-end `export_paged`
//! hash sorting, blob deduplication, and watermark-drift restart bounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use anyhow::Result;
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
const BINDING_HEX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn author_hex(tag: u8) -> String {
    format!("{tag:02x}").repeat(32)
}

fn test_client() -> BridgeHttpClient {
    BridgeHttpClient::new(BINDING_HEX, SigningKey::from_bytes(&[9u8; 32]), BASE_URL)
}

#[derive(Default)]
struct CountingFailHttp {
    calls: usize,
}

impl BridgeHttp for CountingFailHttp {
    async fn request(&mut self, _request: HttpRequest) -> Result<HttpResponse> {
        self.calls += 1;
        anyhow::bail!("unexpected HTTP request on invalid input")
    }
}

struct MockPagedStore {
    objects: Vec<(String, u64, ExportObjectWire)>,
    blobs: Vec<(String, Vec<u8>)>,
    grow_after_pages: Option<usize>,
    always_move: bool,
    pages_served: usize,
    blob_requests: usize,
}

impl MockPagedStore {
    fn json_response(status: u16, value: &serde_json::Value) -> HttpResponse {
        HttpResponse {
            status,
            headers: Vec::new(),
            body: serde_json::to_vec(value).unwrap(),
        }
    }
}

impl BridgeHttp for MockPagedStore {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let path = request
            .url
            .strip_prefix(BASE_URL)
            .unwrap_or_default()
            .to_owned();
        if path == "/v1/bridge/challenge" {
            return Ok(Self::json_response(
                200,
                &serde_json::json!({
                    "nonce": "22".repeat(32),
                    "expires_at": "1970-01-01T00:05:00.000Z"
                }),
            ));
        }
        if let Some(hash) = path.strip_prefix("/v1/bridge/export/blob/") {
            self.blob_requests += 1;
            return Ok(match self.blobs.iter().find(|(h, _)| h == hash) {
                Some((_, bytes)) => HttpResponse {
                    status: 200,
                    headers: Vec::new(),
                    body: bytes.clone(),
                },
                None => Self::json_response(
                    404,
                    &serde_json::json!({ "error": "blob_not_found", "message": "missing" }),
                ),
            });
        }
        let query = path.strip_prefix("/v1/bridge/export/objects?").unwrap();
        let mut limit = 1usize;
        let mut after: Option<(String, u64)> = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "limit" => limit = v.parse().unwrap(),
                    "after" => {
                        let (a, s) = v.split_once(':').unwrap();
                        after = Some((a.to_owned(), s.parse().unwrap()));
                    }
                    _ => {}
                }
            }
        }
        if self.always_move || self.grow_after_pages == Some(self.pages_served) {
            let extra_seq = self.pages_served as u64 + 10_000;
            let bytes = format!("drift-{extra_seq}").into_bytes();
            let a = author_hex(0xfe);
            let wire = ExportObjectWire {
                hash: sha256_hex(&bytes),
                signer: a.clone(),
                signature: "00".repeat(64),
                blob_refs: Vec::new(),
                bytes,
            };
            self.objects.push((a, extra_seq, wire));
            self.objects
                .sort_by(|x, y| (x.0.as_str(), x.1).cmp(&(y.0.as_str(), y.1)));
            self.grow_after_pages = None;
        }
        self.pages_served += 1;
        let rest: Vec<_> = self
            .objects
            .iter()
            .filter(|(a, s, _)| after.as_ref().is_none_or(|(aa, ss)| (a, s) > (aa, ss)))
            .collect();
        let page: Vec<_> = rest.iter().take(limit).collect();
        let next = (rest.len() > page.len())
            .then(|| page.last().map(|(a, s, _)| format!("{a}:{s}")))
            .flatten();
        Ok(Self::json_response(
            200,
            &serde_json::json!({
                "objects": page.iter().map(|(_, _, o)| o).collect::<Vec<_>>(),
                "next": next,
                "watermarks": { "events": { "residency": "do", "watermark": self.objects.len() } },
            }),
        ))
    }
}

proptest! {
    #[test]
    fn export_page_limit_is_clamped_saturating_and_monotonic(
        max_event_a in any::<usize>(),
        max_event_b in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let mut limits_lo = BridgeLimits::default();
        limits_lo.max_event_bytes = max_event_a.min(max_event_b);
        let mut limits_hi = BridgeLimits::default();
        limits_hi.max_event_bytes = max_event_a.max(max_event_b);

        let resp_lo = resp_a.min(resp_b);
        let resp_hi = resp_a.max(resp_b);

        let l1 = export_page_limit(&limits_lo, resp_lo);
        let l2 = export_page_limit(&limits_lo, resp_hi);
        let l3 = export_page_limit(&limits_hi, resp_hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&l1));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&l2));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&l3));

        // Larger response budget never reduces the page limit.
        prop_assert!(l1 <= l2);
        // Larger per-event bound never increases the page limit.
        prop_assert!(l3 <= l2);
    }

    #[test]
    fn export_wire_types_round_trip_through_json(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..=4),
        obj_bytes in prop::collection::vec(any::<u8>(), 0..=128),
        blob_bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: obj_bytes,
        };
        let obj_json = serde_json::to_vec(&obj).unwrap();
        let obj_back: ExportObjectWire = serde_json::from_slice(&obj_json).unwrap();
        prop_assert_eq!(obj_back, obj);

        let blob = ExportBlobWire {
            hash,
            bytes: blob_bytes,
        };
        let blob_json = serde_json::to_vec(&blob).unwrap();
        let blob_back: ExportBlobWire = serde_json::from_slice(&blob_json).unwrap();
        prop_assert_eq!(blob_back, blob);
    }

    #[test]
    fn invalid_page_limits_cursors_and_blob_hashes_fail_before_http(
        over_limit in (MAX_EXPORT_PAGE + 1)..=(MAX_EXPORT_PAGE + 1024),
        bad_cursor in prop_oneof![
            Just(String::new()),
            Just("not-a-cursor".to_owned()),
            "[0-9a-f]{63}:1",
            "[0-9A-F]{64}:1".prop_filter("must contain uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
            "[0-9a-f]{64}:",
            "[0-9a-f]{64}:12a",
        ],
        bad_hash in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,80}",
            "[A-F0-9]{64}".prop_filter("must contain uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
        ],
    ) {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let client = test_client();

        rt.block_on(async {
            let mut http = CountingFailHttp::default();
            prop_assert!(client.export_page(&mut http, None, 0).await.is_err());
            prop_assert!(client.export_page(&mut http, None, over_limit).await.is_err());
            prop_assert!(client.export_page(&mut http, Some(&bad_cursor), 1).await.is_err());
            prop_assert!(client.export_blob(&mut http, &bad_hash).await.is_err());
            prop_assert_eq!(http.calls, 0);
            Ok(())
        })?;
    }

    #[test]
    fn export_paged_sorts_objects_deduplicates_blobs_and_handles_drift(
        obj_count in 0usize..=12usize,
        page_limit in 1usize..=8usize,
        blob_payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 1..=3),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let client = test_client();

        let blobs: Vec<(String, Vec<u8>)> = blob_payloads
            .into_iter()
            .map(|b| (sha256_hex(&b), b))
            .collect();
        let mut unique_blobs: Vec<(String, Vec<u8>)> = Vec::new();
        for (h, b) in blobs {
            if !unique_blobs.iter().any(|(eh, _)| eh == &h) {
                unique_blobs.push((h, b));
            }
        }

        let mut objects = Vec::with_capacity(obj_count);
        let mut expected_cited = BTreeSet::new();
        for i in 0..obj_count {
            let author = author_hex(((i % 4) + 1) as u8);
            let seq = (i / 4) as u64;
            let bytes = format!("payload-{i}-{seq}").into_bytes();
            let blob_ref = unique_blobs[i % unique_blobs.len()].0.clone();
            expected_cited.insert(blob_ref.clone());
            let wire = ExportObjectWire {
                hash: sha256_hex(&bytes),
                signer: author.clone(),
                signature: "00".repeat(64),
                blob_refs: vec![blob_ref],
                bytes,
            };
            objects.push((author, seq, wire));
        }
        objects.sort_by(|x, y| (x.0.as_str(), x.1).cmp(&(y.0.as_str(), y.1)));

        rt.block_on(async {
            let mut http = MockPagedStore {
                objects: objects.clone(),
                blobs: unique_blobs.clone(),
                grow_after_pages: None,
                always_move: false,
                pages_served: 0,
                blob_requests: 0,
            };
            let mut blob_http = MockPagedStore {
                objects: Vec::new(),
                blobs: unique_blobs.clone(),
                grow_after_pages: None,
                always_move: false,
                pages_served: 0,
                blob_requests: 0,
            };

            let out = export_paged(&client, &mut http, &mut blob_http, page_limit)
                .await
                .unwrap();
            prop_assert_eq!(out.objects.len(), obj_count);
            prop_assert_eq!(out.watermark, obj_count as u64);
            prop_assert_eq!(out.restarts, 0);
            prop_assert!(out.objects.windows(2).all(|w| w[0].hash < w[1].hash));
            prop_assert_eq!(out.blobs.len(), expected_cited.len());
            prop_assert_eq!(blob_http.blob_requests, expected_cited.len());
            prop_assert!(out.blobs.windows(2).all(|w| w[0].hash < w[1].hash));

            // Persistent watermark drift beyond EXPORT_RESTARTS fails cleanly.
            if obj_count > page_limit {
                let mut drifting = MockPagedStore {
                    objects,
                    blobs: unique_blobs.clone(),
                    grow_after_pages: None,
                    always_move: true,
                    pages_served: 0,
                    blob_requests: 0,
                };
                let mut blob_http2 = MockPagedStore {
                    objects: Vec::new(),
                    blobs: unique_blobs,
                    grow_after_pages: None,
                    always_move: false,
                    pages_served: 0,
                    blob_requests: 0,
                };
                let err = export_paged(&client, &mut drifting, &mut blob_http2, page_limit)
                    .await
                    .unwrap_err();
                let msg = format!("{err:#}");
                prop_assert!(msg.contains("kept changing"));
                let attempts_msg = format!("{} attempts", EXPORT_RESTARTS + 1);
                prop_assert!(msg.contains(&attempts_msg));
            }
            Ok(())
        })?;
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::bridge_export` (Run 149).
//!
//! Covers `export_page_limit` clamping and byte-budget invariants, wire record
//! serde round-trip and `deny_unknown_fields`, local cursor/limit/hash
//! validation before network I/O, paged export completeness and blob
//! deduplication, watermark-shift restart bounds, and digest verification.

use std::collections::BTreeSet;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use futures_lite::future::block_on;
use id_core::hex::hex_encode;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
    export_paged,
};
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, DEFAULT_MAX_RESPONSE_BYTES, HttpRequest, HttpResponse,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

const BASE: &str = "https://hosted.example";
const BINDING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn make_client() -> BridgeHttpClient {
    BridgeHttpClient::new(BINDING, SigningKey::from_bytes(&[9; 32]), BASE)
}

fn make_object(author: u8, seq: u64, blob_refs: Vec<String>) -> (String, u64, ExportObjectWire) {
    let author_hex = hex_encode(&[author; 32]);
    let bytes = format!("env:{author}:{seq}:{}", blob_refs.len()).into_bytes();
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

struct MockExportServer {
    objects: Vec<(String, u64, ExportObjectWire)>,
    blobs: Vec<(String, Vec<u8>)>,
    remaining_shifts: usize,
    shift_every_pages: usize,
    pages_served: usize,
    tamper_first_object: bool,
    tamper_first_blob: bool,
    seen: Vec<String>,
}

impl MockExportServer {
    fn json(status: u16, value: &serde_json::Value) -> HttpResponse {
        HttpResponse {
            status,
            headers: Vec::new(),
            body: serde_json::to_vec(value).unwrap(),
        }
    }
}

impl BridgeHttp for MockExportServer {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let path = request
            .url
            .strip_prefix(BASE)
            .unwrap_or_default()
            .to_owned();
        self.seen.push(path.clone());
        if path == "/v1/bridge/challenge" {
            return Ok(Self::json(
                200,
                &serde_json::json!({
                    "nonce": "11".repeat(32),
                    "expires_at": "1970-01-01T00:05:00.000Z"
                }),
            ));
        }
        if let Some(hash) = path.strip_prefix("/v1/bridge/export/blob/") {
            return Ok(match self.blobs.iter().find(|(h, _)| h == hash) {
                Some((_, bytes)) => {
                    let mut out = bytes.clone();
                    if self.tamper_first_blob {
                        self.tamper_first_blob = false;
                        out.push(0xAA);
                    }
                    HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: out,
                    }
                }
                None => Self::json(
                    404,
                    &serde_json::json!({ "error": "blob_not_found", "message": "missing" }),
                ),
            });
        }

        let query = path.strip_prefix("/v1/bridge/export/objects?").unwrap();
        let mut limit: usize = 0;
        let mut after: Option<(String, u64)> = None;
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=').unwrap();
            match k {
                "limit" => limit = v.parse().unwrap(),
                "after" => {
                    let (a, s) = v.split_once(':').unwrap();
                    after = Some((a.to_owned(), s.parse().unwrap()));
                }
                _ => {}
            }
        }

        if self.remaining_shifts > 0
            && self.pages_served > 0
            && self
                .pages_served
                .is_multiple_of(self.shift_every_pages.max(1))
        {
            let shift_seq = u64::try_from(self.objects.len() + 100).unwrap();
            self.objects.push(make_object(0xfe, shift_seq, Vec::new()));
            self.objects
                .sort_by(|a, b| (a.0.clone(), a.1).cmp(&(b.0.clone(), b.1)));
            self.remaining_shifts -= 1;
        }
        self.pages_served += 1;

        let rest: Vec<_> = self
            .objects
            .iter()
            .filter(|(a, s, _)| after.as_ref().is_none_or(|(aa, ss)| (a, s) > (aa, ss)))
            .collect();
        let mut page_objs: Vec<ExportObjectWire> = rest
            .iter()
            .take(limit)
            .map(|(_, _, obj)| obj.clone())
            .collect();
        if self.tamper_first_object
            && let Some(first) = page_objs.first_mut()
        {
            self.tamper_first_object = false;
            first.bytes.push(0x55);
        }
        let next = (rest.len() > page_objs.len())
            .then(|| {
                rest.get(page_objs.len() - 1)
                    .map(|(a, s, _)| format!("{a}:{s}"))
            })
            .flatten();
        Ok(Self::json(
            200,
            &serde_json::json!({
                "objects": page_objs,
                "next": next,
                "watermarks": { "events": { "watermark": self.objects.len() } },
            }),
        ))
    }
}

proptest! {
    #[test]
    fn export_page_limit_clamps_to_bounds_and_respects_budget(
        max_event_bytes in any::<usize>(),
        max_response_bytes in any::<usize>(),
    ) {
        let mut limits = BridgeLimits::default();
        limits.max_event_bytes = max_event_bytes;

        let limit = export_page_limit(&limits, max_response_bytes);
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit));

        let per_object = max_event_bytes
            .saturating_mul(4)
            .saturating_add(1024)
            .max(1);
        if limit > 1 {
            prop_assert!(
                limit
                    .saturating_mul(per_object)
                    .saturating_add(4096)
                    <= max_response_bytes
            );
        }
    }

    #[test]
    fn export_wire_types_roundtrip_and_reject_unknown_fields(
        obj_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        blob_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        ref_count in 0usize..=4usize,
        unknown_key in "[a-z]{3,12}",
    ) {
        let blob = ExportBlobWire {
            hash: sha256_hex(&blob_bytes),
            bytes: blob_bytes,
        };
        let blob_json = serde_json::to_vec(&blob).unwrap();
        let blob_back: ExportBlobWire = serde_json::from_slice(&blob_json).unwrap();
        prop_assert_eq!(&blob_back, &blob);

        let mut blob_val = serde_json::to_value(&blob).unwrap();
        if !matches!(unknown_key.as_str(), "hash" | "bytes") {
            blob_val
                .as_object_mut()
                .unwrap()
                .insert(unknown_key.clone(), serde_json::json!(true));
            prop_assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());
        }

        let obj = ExportObjectWire {
            hash: sha256_hex(&obj_bytes),
            signer: "11".repeat(32),
            signature: "22".repeat(64),
            blob_refs: (0..ref_count).map(|_| blob.hash.clone()).collect(),
            bytes: obj_bytes,
        };
        let obj_json = serde_json::to_vec(&obj).unwrap();
        let obj_back: ExportObjectWire = serde_json::from_slice(&obj_json).unwrap();
        prop_assert_eq!(&obj_back, &obj);

        let mut obj_val = serde_json::to_value(&obj).unwrap();
        if !matches!(
            unknown_key.as_str(),
            "hash" | "signer" | "signature" | "blob_refs" | "bytes"
        ) {
            obj_val
                .as_object_mut()
                .unwrap()
                .insert(unknown_key, serde_json::json!(1));
            prop_assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());
        }
    }

    #[test]
    fn export_page_and_blob_reject_invalid_inputs_before_network(
        bad_limit_over in (MAX_EXPORT_PAGE + 1)..=(MAX_EXPORT_PAGE + 512),
        bad_cursor in "[A-Z!@#]{1,20}",
        bad_hash in "[A-F0-9]{1,63}",
    ) {
        let client = make_client();
        let mut server = MockExportServer {
            objects: Vec::new(),
            blobs: Vec::new(),
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: false,
            seen: Vec::new(),
        };

        prop_assert!(block_on(client.export_page(&mut server, None, 0)).is_err());
        prop_assert!(block_on(client.export_page(&mut server, None, bad_limit_over)).is_err());
        prop_assert!(block_on(client.export_page(&mut server, Some(&bad_cursor), 1)).is_err());
        prop_assert!(block_on(client.export_blob(&mut server, &bad_hash)).is_err());
        prop_assert!(server.seen.is_empty());
    }

    #[test]
    fn export_paged_collects_sorted_objects_and_deduplicates_cited_blobs(
        blob_payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 1..=4),
        object_specs in prop::collection::vec((1u8..=6u8, 0u64..=10u64, 0usize..=4usize), 0..=10),
        page_limit in 1usize..=5usize,
    ) {
        let mut blobs: Vec<(String, Vec<u8>)> = blob_payloads
            .into_iter()
            .map(|b| (sha256_hex(&b), b))
            .collect();
        blobs.sort_by(|a, b| a.0.cmp(&b.0));
        blobs.dedup_by(|a, b| a.0 == b.0);

        let mut unique_keys = BTreeSet::new();
        let mut objects = Vec::new();
        for (author, seq, blob_pick) in object_specs {
            if !unique_keys.insert((author, seq)) {
                continue;
            }
            let refs = if blob_pick < blobs.len() {
                vec![blobs[blob_pick].0.clone()]
            } else {
                Vec::new()
            };
            objects.push(make_object(author, seq, refs));
        }
        objects.sort_by(|a, b| (a.0.clone(), a.1).cmp(&(b.0.clone(), b.1)));

        let expected_obj_count = objects.len();
        let expected_cited: BTreeSet<String> = objects
            .iter()
            .flat_map(|(_, _, o)| o.blob_refs.iter().cloned())
            .collect();

        let mut http = MockExportServer {
            objects: objects.clone(),
            blobs: blobs.clone(),
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: false,
            seen: Vec::new(),
        };
        let mut blob_http = MockExportServer {
            objects,
            blobs,
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: false,
            seen: Vec::new(),
        };

        let export = block_on(export_paged(&make_client(), &mut http, &mut blob_http, page_limit)).unwrap();
        prop_assert_eq!(export.objects.len(), expected_obj_count);
        prop_assert_eq!(export.watermark, u64::try_from(expected_obj_count).unwrap());
        prop_assert_eq!(export.pages, expected_obj_count.max(1).div_ceil(page_limit));
        prop_assert_eq!(export.restarts, 0);
        prop_assert!(export.objects.windows(2).all(|w| w[0].hash < w[1].hash));

        prop_assert_eq!(export.blobs.len(), expected_cited.len());
        prop_assert!(export.blobs.windows(2).all(|w| w[0].hash < w[1].hash));
        for blob in &export.blobs {
            prop_assert_eq!(sha256_hex(&blob.bytes), blob.hash.clone());
        }
        let blob_requests = blob_http
            .seen
            .iter()
            .filter(|p| p.starts_with("/v1/bridge/export/blob/"))
            .count();
        prop_assert_eq!(blob_requests, expected_cited.len());
    }

    #[test]
    fn export_paged_handles_watermark_restarts_within_and_beyond_limit(
        shifts in 1usize..=(2 * EXPORT_RESTARTS + 2),
    ) {
        let objects = vec![
            make_object(1, 0, Vec::new()),
            make_object(1, 1, Vec::new()),
            make_object(2, 0, Vec::new()),
            make_object(2, 1, Vec::new()),
        ];
        let mut http = MockExportServer {
            objects: objects.clone(),
            blobs: Vec::new(),
            remaining_shifts: shifts,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: false,
            seen: Vec::new(),
        };
        let mut blob_http = MockExportServer {
            objects,
            blobs: Vec::new(),
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: false,
            seen: Vec::new(),
        };

        let result = block_on(export_paged(&make_client(), &mut http, &mut blob_http, 2));
        // Production compares each page's watermark against the attempt's
        // first page and restarts only when a later page moves
        // (bridge_export::export_paged). The mock shifts on every objects
        // request after the first, so a shift landing on an attempt's first
        // page becomes that attempt's baseline and only the next shift
        // forces a restart: restarts == ceil(shifts / 2), and the export
        // is abandoned only once restarts exceed EXPORT_RESTARTS.
        let expected_restarts = shifts.div_ceil(2);
        if expected_restarts <= EXPORT_RESTARTS {
            let export = result.unwrap();
            prop_assert_eq!(export.restarts, expected_restarts);
            prop_assert_eq!(export.objects.len(), 4 + shifts);
            prop_assert_eq!(export.watermark, u64::try_from(4 + shifts).unwrap());
        } else {
            let err = result.unwrap_err();
            prop_assert!(format!("{err:#}").contains("kept changing"), "expected the asserted condition to hold");
        }
    }

    #[test]
    fn export_paged_rejects_tampered_object_or_blob_bytes(
        tamper_object in any::<bool>(),
    ) {
        let blob_bytes = b"verified-blob-body".to_vec();
        let blob_hash = sha256_hex(&blob_bytes);
        let objects = vec![make_object(1, 0, vec![blob_hash.clone()])];
        let blobs = vec![(blob_hash, blob_bytes)];

        let mut http = MockExportServer {
            objects: objects.clone(),
            blobs: blobs.clone(),
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: tamper_object,
            tamper_first_blob: false,
            seen: Vec::new(),
        };
        let mut blob_http = MockExportServer {
            objects,
            blobs,
            remaining_shifts: 0,
            shift_every_pages: 1,
            pages_served: 0,
            tamper_first_object: false,
            tamper_first_blob: !tamper_object,
            seen: Vec::new(),
        };

        let err = block_on(export_paged(&make_client(), &mut http, &mut blob_http, 2)).unwrap_err();
        let msg = format!("{err:#}");
        if tamper_object {
            prop_assert!(msg.contains("do not hash to its name"));
        } else {
            prop_assert!(msg.contains("does not hash to it"));
        }
    }
}

#[test]
fn default_limits_page_limit_fits_default_response_bound() {
    let limits = BridgeLimits::default();
    let limit = export_page_limit(&limits, DEFAULT_MAX_RESPONSE_BYTES);
    assert!((1..=MAX_EXPORT_PAGE).contains(&limit));
    assert_eq!(export_page_limit(&limits, usize::MAX), MAX_EXPORT_PAGE);
}

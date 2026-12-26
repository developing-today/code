//! A paged export of a hosted store (#29830 slice 3): the native half
//! of `GET /v1/bridge/export/objects` and `GET /v1/bridge/export/blob/{sha256}`.
//!
//! The one-shot `GET /v1/bridge/export` answers with every object and
//! every cited blob in one body, which a large store cannot produce.
//! The paged routes return the same objects a bounded page at a time,
//! in `(author, seq)` order, each listing the SHA-256 of the blobs it
//! cites, and serve each blob apart. [`export_paged`] walks the pages,
//! starts again if the store's event watermark moves between pages
//! (applied events are append-only, so the watermark names the
//! snapshot), then reads each cited blob once and checks its hash.
//! The result is the object and blob sets in the wire shape of
//! `ExportObject` and `ExportBlob` (`pkgs/id/src/hosted_export.rs`),
//! sorted by hash, for `build_export` to assemble.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::bridge::BridgeLimits;
use crate::bridge_http::{BridgeHttp, BridgeHttpClient, ensure_success};
use crate::hex::hex_encode;

/// The most objects the server puts in one page.
pub const MAX_EXPORT_PAGE: usize = 1024;

/// How many times [`export_paged`] starts again when the store moves
/// under it before it gives up.
pub const EXPORT_RESTARTS: usize = 3;

/// One exported object, in the serde shape of `ExportObject`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportObjectWire {
    /// SHA-256 of `bytes`, hex.
    pub hash: String,
    /// The envelope's author key, hex.
    pub signer: String,
    /// The envelope's own signature, hex.
    pub signature: String,
    /// SHA-256 of each blob the object cites, hex.
    pub blob_refs: Vec<String>,
    /// The stored envelope, verbatim.
    pub bytes: Vec<u8>,
}

/// One exported blob, in the serde shape of `ExportBlob`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportBlobWire {
    /// SHA-256 of `bytes`, hex.
    pub hash: String,
    /// The blob's bytes.
    pub bytes: Vec<u8>,
}

/// One page of a paged export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportPage {
    /// The page's objects, in `(author, seq)` order.
    pub objects: Vec<ExportObjectWire>,
    /// The cursor for the next page, or `None` on the last.
    pub next: Option<String>,
    /// The store's event watermark when it served the page.
    pub watermark: u64,
}

/// A whole export, read a page at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagedExport {
    /// Every object, sorted by hash.
    pub objects: Vec<ExportObjectWire>,
    /// Every cited blob, once, sorted by hash.
    pub blobs: Vec<ExportBlobWire>,
    /// The event watermark the export was read at.
    pub watermark: u64,
    /// Pages read in the final pass.
    pub pages: usize,
    /// Times the export started again because the store moved.
    pub restarts: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageBody {
    objects: Vec<ExportObjectWire>,
    next: Option<String>,
    watermarks: PageWatermarks,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageWatermarks {
    events: EventWatermark,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventWatermark {
    watermark: u64,
}

/// How many objects one page may ask for so that a page of the
/// largest events fits `max_response_bytes`: each byte of an object
/// is up to four characters in the JSON number array, plus its other
/// fields.
#[must_use]
pub fn export_page_limit(limits: &BridgeLimits, max_response_bytes: usize) -> usize {
    let per_object = limits
        .max_event_bytes
        .saturating_mul(4)
        .saturating_add(1024)
        .max(1);
    (max_response_bytes.saturating_sub(4096) / per_object).clamp(1, MAX_EXPORT_PAGE)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn is_hash(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl BridgeHttpClient {
    /// One page of the paged export, after `after` (the previous
    /// page's `next`), of at most `limit` objects.
    pub async fn export_page<H: BridgeHttp>(
        &self,
        http: &mut H,
        after: Option<&str>,
        limit: usize,
    ) -> Result<ExportPage> {
        ensure!(
            (1..=MAX_EXPORT_PAGE).contains(&limit),
            "an export page holds 1 to {MAX_EXPORT_PAGE} objects (asked for {limit})"
        );
        let mut path = format!("/v1/bridge/export/objects?limit={limit}");
        if let Some(cursor) = after {
            ensure!(
                cursor
                    .split_once(':')
                    .is_some_and(|(author, seq)| is_hash(author)
                        && !seq.is_empty()
                        && seq.bytes().all(|b| b.is_ascii_digit())),
                "an export cursor is author:seq as the previous page gave it"
            );
            path.push_str("&after=");
            path.push_str(cursor);
        }
        let response = self
            .signed_leg(http, "GET", &path, "export", Vec::new())
            .await?;
        ensure_success(&response)?;
        let body: PageBody =
            serde_json::from_slice(&response.body).context("the export page is not its JSON")?;
        ensure!(
            body.objects.len() <= limit,
            "the export page holds {} objects, more than the {limit} asked for",
            body.objects.len()
        );
        for object in &body.objects {
            ensure!(
                sha256_hex(&object.bytes) == object.hash,
                "an exported object's bytes do not hash to its name {}",
                object.hash
            );
        }
        Ok(ExportPage {
            objects: body.objects,
            next: body.next,
            watermark: body.watermarks.events.watermark,
        })
    }

    /// One blob the store references, checked against its SHA-256.
    pub async fn export_blob<H: BridgeHttp>(&self, http: &mut H, hash: &str) -> Result<Vec<u8>> {
        ensure!(
            is_hash(hash),
            "a blob is named by its SHA-256 hex (got {hash})"
        );
        let response = self
            .signed_leg(
                http,
                "GET",
                &format!("/v1/bridge/export/blob/{hash}"),
                "export",
                Vec::new(),
            )
            .await?;
        ensure_success(&response)?;
        ensure!(
            sha256_hex(&response.body) == hash,
            "the blob served as {hash} does not hash to it"
        );
        Ok(response.body)
    }
}

/// Reads a whole export a page at a time.
///
/// Pages of `page_limit` objects come over `http`, and each cited blob
/// over `blob_http` (a transport whose response bound fits the largest
/// blob). Starts again, up to [`EXPORT_RESTARTS`] times, if the store's
/// watermark moves between pages or the pages do not add up to it.
pub async fn export_paged<H: BridgeHttp, B: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    blob_http: &mut B,
    page_limit: usize,
) -> Result<PagedExport> {
    let mut restarts = 0;
    let (mut objects, watermark, pages) = loop {
        let mut objects: Vec<ExportObjectWire> = Vec::new();
        let mut watermark = None;
        let mut after: Option<String> = None;
        let mut pages = 0;
        let mut moved = false;
        loop {
            let page = client
                .export_page(http, after.as_deref(), page_limit)
                .await
                .with_context(|| format!("read export page {}", pages + 1))?;
            pages += 1;
            if *watermark.get_or_insert(page.watermark) != page.watermark {
                moved = true;
                break;
            }
            objects.extend(page.objects);
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        let watermark = watermark.unwrap_or(0);
        if !moved && u64::try_from(objects.len()).is_ok_and(|n| n == watermark) {
            break (objects, watermark, pages);
        }
        restarts += 1;
        if restarts > EXPORT_RESTARTS {
            bail!("the hosted store kept changing during the export ({restarts} attempts)");
        }
    };
    objects.sort_by(|a, b| a.hash.cmp(&b.hash));
    objects.dedup_by(|a, b| a.hash == b.hash);
    let cited: BTreeSet<String> = objects
        .iter()
        .flat_map(|object| object.blob_refs.iter().cloned())
        .collect();
    let mut blobs = Vec::with_capacity(cited.len());
    for hash in cited {
        let bytes = client
            .export_blob(blob_http, &hash)
            .await
            .with_context(|| format!("read exported blob {hash}"))?;
        blobs.push(ExportBlobWire { hash, bytes });
    }
    Ok(PagedExport {
        objects,
        blobs,
        watermark,
        pages,
        restarts,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::bridge_http::{HttpRequest, HttpResponse};
    use ed25519_dalek::SigningKey;

    const BASE: &str = "https://hosted.example";
    const BINDING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// A store of objects in `(author, seq)` order and blobs by hash.
    /// It does not check proofs (the bridge leg tests do); it serves
    /// pages and blobs, and can grow between pages.
    struct MockExport {
        objects: Vec<(String, u64, ExportObjectWire)>,
        blobs: Vec<(String, Vec<u8>)>,
        grow_after_pages: Option<usize>,
        pages_served: usize,
        seen: Vec<String>,
    }

    fn object(author: u8, seq: u64, blob: Option<&str>) -> (String, u64, ExportObjectWire) {
        let bytes = format!("envelope {author} {seq}").into_bytes();
        (
            hex_encode(&[author; 32]),
            seq,
            ExportObjectWire {
                hash: sha256_hex(&bytes),
                signer: hex_encode(&[author; 32]),
                signature: "00".repeat(64),
                blob_refs: blob.map(str::to_owned).into_iter().collect(),
                bytes,
            },
        )
    }

    impl MockExport {
        fn json(status: u16, value: &serde_json::Value) -> HttpResponse {
            HttpResponse {
                status,
                headers: Vec::new(),
                body: serde_json::to_vec(value).unwrap(),
            }
        }
    }

    impl BridgeHttp for MockExport {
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
                    &serde_json::json!({ "nonce": "11".repeat(32), "expires_at": "1970-01-01T00:05:00.000Z" }),
                ));
            }
            if let Some(hash) = path.strip_prefix("/v1/bridge/export/blob/") {
                return Ok(match self.blobs.iter().find(|(h, _)| h == hash) {
                    Some((_, bytes)) => HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: bytes.clone(),
                    },
                    None => Self::json(
                        404,
                        &serde_json::json!({ "error": "blob_not_found", "message": "no" }),
                    ),
                });
            }
            let query = path.strip_prefix("/v1/bridge/export/objects?").unwrap();
            let mut limit = 0;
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
            if self.grow_after_pages == Some(self.pages_served) {
                self.objects.push(object(0xee, 0, None));
                self.objects
                    .sort_by(|a, b| (a.0.clone(), a.1).cmp(&(b.0.clone(), b.1)));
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
            Ok(Self::json(
                200,
                &serde_json::json!({
                    "objects": page.iter().map(|(_, _, o)| o).collect::<Vec<_>>(),
                    "next": next,
                    "watermarks": { "events": { "residency": "do", "watermark": self.objects.len() } },
                }),
            ))
        }
    }

    fn store(grow_after_pages: Option<usize>) -> MockExport {
        let blob = b"cited blob".to_vec();
        let other = b"another cited blob".to_vec();
        let (bh, oh) = (sha256_hex(&blob), sha256_hex(&other));
        MockExport {
            objects: vec![
                object(1, 0, None),
                object(1, 1, Some(&bh)),
                object(2, 0, Some(&bh)),
                object(2, 1, Some(&oh)),
                object(3, 0, None),
            ],
            blobs: vec![(bh, blob), (oh, other)],
            grow_after_pages,
            pages_served: 0,
            seen: Vec::new(),
        }
    }

    fn client() -> BridgeHttpClient {
        BridgeHttpClient::new(BINDING, SigningKey::from_bytes(&[7; 32]), BASE)
    }

    #[tokio::test]
    async fn a_paged_export_reads_every_object_and_each_cited_blob_once() {
        for limit in [1, 2, 5, 100] {
            let mut http = store(None);
            let mut blobs = store(None);
            let export = export_paged(&client(), &mut http, &mut blobs, limit)
                .await
                .unwrap();
            assert_eq!(export.objects.len(), 5, "limit {limit}");
            assert_eq!(export.watermark, 5);
            assert_eq!(export.pages, 5_usize.div_ceil(limit));
            assert_eq!(export.restarts, 0);
            assert!(
                export.objects.windows(2).all(|w| w[0].hash < w[1].hash),
                "sorted by hash"
            );
            assert_eq!(export.blobs.len(), 2, "each cited blob once");
            let blob_reads = blobs
                .seen
                .iter()
                .filter(|p| p.starts_with("/v1/bridge/export/blob/"))
                .count();
            assert_eq!(blob_reads, 2);
        }
    }

    #[tokio::test]
    async fn a_store_that_moves_between_pages_is_read_again() {
        let mut http = store(Some(1));
        let mut blobs = store(None);
        let export = export_paged(&client(), &mut http, &mut blobs, 2)
            .await
            .unwrap();
        assert_eq!(export.restarts, 1);
        assert_eq!(export.objects.len(), 6);
        assert_eq!(export.watermark, 6);
    }

    #[tokio::test]
    async fn a_blob_that_does_not_hash_to_its_name_fails_the_export() {
        let mut http = store(None);
        let mut blobs = store(None);
        blobs.blobs[0].1 = b"tampered".to_vec();
        let err = export_paged(&client(), &mut http, &mut blobs, 5)
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("does not hash to it"),
            "{err:#}"
        );
    }

    #[test]
    fn a_page_of_the_largest_events_fits_the_response_bound() {
        let limits = BridgeLimits::default();
        let limit = export_page_limit(&limits, crate::bridge_http::DEFAULT_MAX_RESPONSE_BYTES);
        assert!(limit >= 1);
        assert!(
            limit * (limits.max_event_bytes * 4 + 1024) + 4096
                <= crate::bridge_http::DEFAULT_MAX_RESPONSE_BYTES
        );
        assert_eq!(export_page_limit(&limits, usize::MAX), MAX_EXPORT_PAGE);
    }

    #[test]
    fn serde_rejects_unknown_fields_on_bridge_export_wire_records() {
        let obj = ExportObjectWire {
            hash: "00".repeat(32),
            signer: "11".repeat(32),
            signature: "22".repeat(64),
            blob_refs: vec![],
            bytes: vec![1, 2, 3],
        };
        let mut obj_val = serde_json::to_value(&obj).unwrap();
        obj_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ExportObjectWire>(obj_val).is_err());

        let blob = ExportBlobWire {
            hash: "aa".repeat(32),
            bytes: vec![4, 5],
        };
        let mut blob_val = serde_json::to_value(&blob).unwrap();
        blob_val
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<ExportBlobWire>(blob_val).is_err());

        assert!(
            serde_json::from_value::<PageBody>(serde_json::json!({
                "objects": [],
                "next": null,
                "watermarks": { "events": { "watermark": 0 } },
                "unexpected": true
            }))
            .is_err()
        );

        assert!(
            serde_json::from_value::<PageWatermarks>(serde_json::json!({
                "events": { "watermark": 0 },
                "extra_stream": { "watermark": 1 }
            }))
            .is_err()
        );

        assert!(
            serde_json::from_value::<EventWatermark>(serde_json::json!({
                "watermark": 0,
                "override": 99
            }))
            .is_err()
        );
    }
}

//! Integration, PBT, corruption-oracle, and real-TCP streaming tests for
//! `POST /api/blobs/upload` and `GET`/`HEAD /blob/{hash}`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{path::PathBuf, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
};
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh_blobs::{
    Hash,
    api::Store,
    store::{fs::FsStore, mem::MemStore},
};
use iroh_docs::protocol::Docs;
use iroh_gossip::net::Gossip;
use proptest::prelude::*;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt as _;

use id_store::tags::TagStore;
use id_web::{AppState, WebSecurity, create_router};

const BOUNDARY: &str = "----id-blob-streaming-boundary";
static RSS_ISOLATION_GATE: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

struct Harness {
    router: Router,
    state: AppState,
    _dir: tempfile::TempDir,
    endpoint: Endpoint,
    _docs: Docs,
    fs_store: Option<FsStore>,
}

impl Harness {
    async fn mem() -> Self {
        Self::build(false, WebSecurity::default()).await
    }
    async fn mem_with_security(security: WebSecurity) -> Self {
        Self::build(false, security).await
    }
    async fn fs() -> Self {
        Self::build(true, WebSecurity::default()).await
    }

    async fn build(persistent: bool, security: WebSecurity) -> Self {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (store, fs_store): (Store, Option<FsStore>) = if persistent {
            let fs = FsStore::load(dir.path().join("blobs")).await.unwrap();
            (fs.clone().into(), Some(fs))
        } else {
            (MemStore::new().into(), None)
        };
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = if persistent {
            let docs_dir = dir.path().join("docs");
            std::fs::create_dir_all(&docs_dir).unwrap();
            Docs::persistent(docs_dir)
                .spawn(endpoint.clone(), store.clone(), gossip)
                .await
                .unwrap()
        } else {
            Docs::memory()
                .spawn(endpoint.clone(), store.clone(), gossip)
                .await
                .unwrap()
        };
        let tags = Arc::new(
            TagStore::init_in(&docs, "blob-stream", dir.path().join("meta"))
                .await
                .unwrap(),
        );
        let state = AppState::new(
            store,
            None,
            "blob-stream".to_owned(),
            tags,
            [7; 32],
            dir.path().join(".identity.redb"),
        )
        .await
        .unwrap();
        let router = create_router(state.clone(), security);
        Self {
            router,
            state,
            _dir: dir,
            endpoint,
            _docs: docs,
            fs_store,
        }
    }
}

async fn post_multipart(
    router: &Router,
    uri: &str,
    filename: &str,
    ct: &str,
    data: &[u8],
) -> (StatusCode, Vec<u8>) {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {ct}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        resp.status(),
        to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
}

async fn send_req(
    router: &Router,
    method: &str,
    uri: &str,
    hdrs: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut b = Request::builder().method(method).uri(uri);
    for (k, v) in hdrs {
        b = b.header(*k, *v);
    }
    let resp = router
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    (
        resp.status(),
        resp.headers().clone(),
        to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
}

fn deterministic_bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i.wrapping_mul(131) ^ (i >> 5)) as u8))
        .collect()
}

fn parse_multipart_byteranges(content_type: &str, body: &[u8]) -> Vec<(String, String, Vec<u8>)> {
    let boundary = content_type
        .split("boundary=")
        .nth(1)
        .unwrap()
        .trim()
        .trim_matches('"');
    let delim = format!("--{boundary}").into_bytes();
    let (mut parts, mut pos) = (Vec::new(), 0);
    while let Some(idx) = body[pos..]
        .windows(delim.len())
        .position(|w| w == delim.as_slice())
    {
        let after = pos + idx + delim.len();
        if body[after..].starts_with(b"--") {
            break;
        }
        let hs = if body[after..].starts_with(b"\r\n") {
            after + 2
        } else {
            after
        };
        let hdr_end = body[hs..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap();
        let hdr_text = std::str::from_utf8(&body[hs..hs + hdr_end]).unwrap();
        let (mut ct, mut cr) = (String::new(), String::new());
        for line in hdr_text.split("\r\n") {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("content-type") {
                    ct = v.trim().to_owned();
                } else if k.trim().eq_ignore_ascii_case("content-range") {
                    cr = v.trim().to_owned();
                }
            }
        }
        let ps = hs + hdr_end + 4;
        let next_rel = body[ps..]
            .windows(delim.len())
            .position(|w| w == delim.as_slice())
            .unwrap();
        let mut pe = ps + next_rel;
        if pe >= ps + 2 && &body[pe - 2..pe] == b"\r\n" {
            pe -= 2;
        }
        parts.push((ct, cr, body[ps..pe].to_vec()));
        pos = ps + next_rel;
    }
    parts
}

fn read_proc_status_kib(field: &str) -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix(field))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn read_vm_rss_kib() -> Option<u64> {
    read_proc_status_kib("VmRSS:")
}
fn read_vm_hwm_kib() -> Option<u64> {
    read_proc_status_kib("VmHWM:")
}

fn find_files_recursive(root: &std::path::Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(root) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                find_files_recursive(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

#[tokio::test]
async fn blob_upload_streams_multipart_and_raw_with_exact_contract() {
    // Oracle: BLAKE3 `Hash::new` + JSON schema (`hash`, `contentId`, `size`, `baoRoot`, `name`, `url`).
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let h = Harness::mem().await;
    let large = deterministic_bytes(11 * 1024 * 1024 + 321, 17);
    let hex = Hash::new(&large).to_hex();

    let (st, raw) = post_multipart(
        &h.router,
        "/api/blobs/upload",
        "archive.tar.zst",
        "application/zstd",
        &large,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&raw));
    let json: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(json["hash"], hex);
    assert_eq!(json["contentId"], format!("content/raw-blake3-256.{hex}"));
    assert_eq!(json["size"], large.len() as u64);
    assert_eq!(json["baoRoot"], hex);
    assert_eq!(json["name"], "archive.tar.zst");
    assert_eq!(json["url"], format!("/blob/{hex}?filename=archive.tar.zst"));

    let raw_bytes = b"streaming raw octet payload for M1b".to_vec();
    let raw_hex = Hash::new(&raw_bytes).to_hex();
    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(header::CONTENT_TYPE, "text/plain")
                .header(
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"notes-v1.txt\"",
                )
                .body(Body::from(raw_bytes))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let rj: serde_json::Value =
        serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(rj["hash"], raw_hex);
    assert_eq!(rj["name"], "notes-v1.txt");

    // Name collision uniquifies; empty blob works; invalid filenames reject 400; legacy /api/upload stays image-only.
    let resp2 = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=notes-v1.txt")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::from(b"other".as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    let j2: serde_json::Value =
        serde_json::from_slice(&to_bytes(resp2.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(j2["name"], "notes-v1-1.txt");

    let empty_r = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=empty.bin")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(empty_r.status(), StatusCode::OK);
    let ej: serde_json::Value =
        serde_json::from_slice(&to_bytes(empty_r.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(ej["hash"], Hash::EMPTY.to_hex());

    let (st_e, hdrs_e, b_e) =
        send_req(&h.router, "GET", &format!("/blob/{}", Hash::EMPTY), &[]).await;
    assert_eq!(
        (
            st_e,
            hdrs_e[header::CONTENT_LENGTH].to_str().unwrap(),
            b_e.is_empty()
        ),
        (StatusCode::OK, "0", true)
    );
    let (st_er, hdrs_er, _) = send_req(
        &h.router,
        "GET",
        &format!("/blob/{}", Hash::EMPTY),
        &[("range", "bytes=0-0")],
    )
    .await;
    assert_eq!(
        (st_er, hdrs_er[header::CONTENT_RANGE].to_str().unwrap()),
        (StatusCode::RANGE_NOT_SATISFIABLE, "bytes */0")
    );

    for bad in ["..", ".", "bad.archive.123"] {
        let r = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/blobs/upload?filename={bad}"))
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .body(Body::from(b"nope".as_slice()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert!(h.state.store.tags().get(bad).await.unwrap().is_none());
    }
    let (legacy_st, _) = post_multipart(
        &h.router,
        "/api/upload",
        "plain.txt",
        "text/plain",
        b"not-image",
    )
    .await;
    assert_eq!(legacy_st, StatusCode::BAD_REQUEST);
    h.endpoint.close().await;
}

#[tokio::test]
async fn blob_range_downloads_headers_and_security_over_mem_and_fs_stores() {
    // Oracle: `&payload[s..=e]` byte slices + RFC 9110 Range/If-Range/If-None-Match/HEAD + #908 passive CSP/attachment.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    for is_fs in [false, true] {
        let h = if is_fs {
            Harness::fs().await
        } else {
            Harness::mem().await
        };
        let payload = deterministic_bytes(50_000, 42);
        let hex = Hash::new(&payload).to_hex();
        let etag = format!("\"{hex}\"");
        let (st, _) = post_multipart(
            &h.router,
            "/api/blobs/upload",
            "video.mp4",
            "video/mp4",
            &payload,
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (gst, ghdrs, gbody) = send_req(&h.router, "GET", &format!("/blob/{hex}"), &[]).await;
        assert_eq!(
            (
                gst,
                ghdrs[header::ACCEPT_RANGES].to_str().unwrap(),
                ghdrs[header::ETAG].to_str().unwrap(),
                ghdrs[header::CONTENT_LENGTH].to_str().unwrap()
            ),
            (StatusCode::OK, "bytes", etag.as_str(), "50000")
        );
        assert_eq!(gbody, payload);
        let (hst, hhdrs, hbody) = send_req(&h.router, "HEAD", &format!("/blob/{hex}"), &[]).await;
        assert_eq!(
            (
                hst,
                hhdrs[header::CONTENT_LENGTH].to_str().unwrap(),
                hbody.is_empty()
            ),
            (StatusCode::OK, "50000", true)
        );

        for (rng, s, e) in [
            ("bytes=0-0", 0, 0),
            ("bytes=16380-16395", 16380, 16395),
            ("bytes=49990-", 49990, 49999),
            ("bytes=-17", 49983, 49999),
            ("bytes=49900-999999", 49900, 49999),
        ] {
            let (pst, phdrs, pbody) =
                send_req(&h.router, "GET", &format!("/blob/{hex}"), &[("range", rng)]).await;
            assert_eq!(pst, StatusCode::PARTIAL_CONTENT, "fs={is_fs} {rng}");
            assert_eq!(phdrs[header::CONTENT_RANGE], format!("bytes {s}-{e}/50000"));
            assert_eq!(phdrs[header::CONTENT_LENGTH], (e - s + 1).to_string());
            assert_eq!(pbody, payload[s..=e]);
            let (hpst, hphdrs, hpbody) = send_req(
                &h.router,
                "HEAD",
                &format!("/blob/{hex}"),
                &[("range", rng)],
            )
            .await;
            assert_eq!(
                (
                    hpst,
                    hphdrs[header::CONTENT_RANGE].to_str().unwrap(),
                    hpbody.is_empty()
                ),
                (
                    StatusCode::PARTIAL_CONTENT,
                    format!("bytes {s}-{e}/50000").as_str(),
                    true
                )
            );
        }

        let (mst, mhdrs, mbody) = send_req(
            &h.router,
            "GET",
            &format!("/blob/{hex}"),
            &[("range", "bytes=0-9, 16380-16390, -5")],
        )
        .await;
        assert_eq!(mst, StatusCode::PARTIAL_CONTENT);
        let mct = mhdrs[header::CONTENT_TYPE].to_str().unwrap();
        let boundary = mct
            .split("boundary=")
            .nth(1)
            .unwrap()
            .trim()
            .trim_matches('"');
        assert!(
            boundary.len() <= 70,
            "RFC 2046 boundary exceeds 70 chars: {} ({})",
            boundary.len(),
            boundary
        );
        let parts = parse_multipart_byteranges(mct, &mbody);
        assert_eq!(
            parts,
            vec![
                (
                    "video/mp4".to_owned(),
                    "bytes 0-9/50000".to_owned(),
                    payload[0..=9].to_vec()
                ),
                (
                    "video/mp4".to_owned(),
                    "bytes 16380-16390/50000".to_owned(),
                    payload[16380..=16390].to_vec()
                ),
                (
                    "video/mp4".to_owned(),
                    "bytes 49995-49999/50000".to_owned(),
                    payload[49995..=49999].to_vec()
                ),
            ]
        );

        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("range", "bytes=0-9"), ("if-range", &etag)]
            )
            .await
            .0,
            StatusCode::PARTIAL_CONTENT
        );
        for bad_ir in ["\"deadbeef\"", &format!("W/{etag}")] {
            let (ir_st, _, ir_b) = send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("range", "bytes=0-9"), ("if-range", bad_ir)],
            )
            .await;
            assert_eq!((ir_st, ir_b.len()), (StatusCode::OK, 50_000));
        }
        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("if-none-match", &etag)]
            )
            .await
            .0,
            StatusCode::NOT_MODIFIED
        );
        // RFC 9110 §13.2.2: If-None-Match takes precedence over Range/If-Range.
        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("if-none-match", &etag), ("range", "bytes=0-1")]
            )
            .await
            .0,
            StatusCode::NOT_MODIFIED
        );
        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("if-none-match", &etag), ("range", "bytes=999999-")]
            )
            .await
            .0,
            StatusCode::NOT_MODIFIED
        );
        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("if-none-match", "*"), ("range", "bytes=0-1")]
            )
            .await
            .0,
            StatusCode::NOT_MODIFIED
        );
        for bad_r in ["bytes=50000-", "bytes=20-10", "bytes=-0", "bytes=nope"] {
            let (bst, bhdrs, _) = send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("range", bad_r)],
            )
            .await;
            assert_eq!(
                (bst, bhdrs[header::CONTENT_RANGE].to_str().unwrap()),
                (StatusCode::RANGE_NOT_SATISFIABLE, "bytes */50000")
            );
        }
        assert_eq!(
            send_req(
                &h.router,
                "GET",
                &format!("/blob/{hex}"),
                &[("range", "items=0-5")]
            )
            .await
            .2
            .len(),
            50_000
        );

        // #908 passive-only downgrade on active filename even on 206 partial responses.
        let (s908, h908, _) = send_req(
            &h.router,
            "GET",
            &format!("/blob/{hex}?filename=evil.html"),
            &[("range", "bytes=0-31")],
        )
        .await;
        assert_eq!(s908, StatusCode::PARTIAL_CONTENT);
        assert_eq!(h908[header::CONTENT_TYPE], "application/octet-stream");
        assert_eq!(h908[header::CONTENT_DISPOSITION], "attachment");
        assert_eq!(h908[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(
            h908[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        h.endpoint.close().await;
    }
}

#[tokio::test]
async fn blob_streaming_routes_enforce_web_security_policy() {
    // Oracle: `WebSecurity` denies unauth (401) and cross-origin (403), permits bearer token.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let security = WebSecurity {
        token: Some("blob-stream-secret".to_owned()),
        allowed_hosts: vec!["localhost".to_owned()],
        cookie_secure: false,
    };
    let h = Harness::mem_with_security(security).await;

    let unauth = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=g.bin")
                .header(header::HOST, "localhost:3000")
                .body(Body::from(b"secret".as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    let xorig = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=g.bin")
                .header(header::HOST, "localhost:3000")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::AUTHORIZATION, "Bearer blob-stream-secret")
                .body(Body::from(b"secret".as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(xorig.status(), StatusCode::FORBIDDEN);
    let ok = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=g.bin")
                .header(header::HOST, "localhost:3000")
                .header(header::AUTHORIZATION, "Bearer blob-stream-secret")
                .body(Body::from(b"secret".as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let j: serde_json::Value =
        serde_json::from_slice(&to_bytes(ok.into_body(), usize::MAX).await.unwrap()).unwrap();
    let hash = j["hash"].as_str().unwrap();

    assert_eq!(
        send_req(
            &h.router,
            "GET",
            &format!("/blob/{hash}"),
            &[("host", "localhost:3000")]
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (gst, _, gb) = send_req(
        &h.router,
        "GET",
        &format!("/blob/{hash}"),
        &[
            ("host", "localhost:3000"),
            ("authorization", "Bearer blob-stream-secret"),
            ("range", "bytes=1-4"),
        ],
    )
    .await;
    assert_eq!(
        (gst, gb.as_slice()),
        (StatusCode::PARTIAL_CONTENT, b"ecre".as_slice())
    );
    h.endpoint.close().await;
}

#[tokio::test]
async fn fs_store_bao_range_detects_on_disk_corruption() {
    // Oracle: corrupting a stored data byte aborts the Bao stream rather than serving bad bytes.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let h = Harness::fs().await;
    let payload = deterministic_bytes(64 * 1024, 99);
    let hex = Hash::new(&payload).to_hex();
    assert_eq!(
        post_multipart(
            &h.router,
            "/api/blobs/upload",
            "c.bin",
            "application/octet-stream",
            &payload
        )
        .await
        .0,
        StatusCode::OK
    );
    h.fs_store.as_ref().unwrap().sync_db().await.unwrap();

    let mut files = Vec::new();
    find_files_recursive(&h._dir.path().join("blobs"), &mut files);
    let data_file = files
        .into_iter()
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(&hex) && n.ends_with(".data"))
        })
        .unwrap();
    let mut disk = std::fs::read(&data_file).unwrap();
    disk[20_000] ^= 0xff;
    std::fs::write(&data_file, &disk).unwrap();

    let resp = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/blob/{hex}"))
                .header(header::RANGE, "bytes=19000-21000")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
    assert!(to_bytes(resp.into_body(), usize::MAX).await.is_err());
    h.endpoint.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_tcp_fs_store_streaming_upload_and_range_bounded_rss() {
    // Oracle: real HTTP/1.1 TCP >= 1 GiB streaming upload + tail byte-range GET with bounded RSS delta.
    let _rss_exclusive = RSS_ISOLATION_GATE.write().await;
    let h = Harness::fs().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let router = h.router.clone();
        async move {
            axum::serve(listener, router).await.unwrap();
        }
    });

    const TOTAL: usize = 1024 * 1024 * 1024 + 64 * 1024;
    const CHUNK: usize = 64 * 1024;
    let chunk: Vec<u8> = (0..CHUNK)
        .map(|i| ((i.wrapping_mul(73) ^ (i >> 3)) & 0xff) as u8)
        .collect();
    let mut hasher = id_core::hash_profile::COMPILED_VERIFIERS
        .iter()
        .find(|v| v.profile() == id_core::id_shape::HashProfile::RawBlake3_256)
        .unwrap()
        .start();
    for _ in 0..(TOTAL / CHUNK) {
        hasher.update(&chunk).unwrap();
    }
    let hex = Hash::from_bytes(hasher.finish().unwrap()).to_hex();
    let rss_before = read_vm_rss_kib();

    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(format!("POST /api/blobs/upload?filename=big.bin HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: {TOTAL}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    for _ in 0..(TOTAL / CHUNK) {
        stream.write_all(&chunk).await.unwrap();
    }
    stream.flush().await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let (hdrs, body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(hdrs.starts_with("HTTP/1.1 200 OK"), "{hdrs}");
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(
        (json["hash"].as_str(), json["size"].as_u64()),
        (Some(hex.as_str()), Some(TOTAL as u64))
    );
    if let (Some(b), Some(a)) = (rss_before, read_vm_rss_kib()) {
        let delta_kib = a.saturating_sub(b);
        let hwm_kib = read_vm_hwm_kib().unwrap_or(0);
        eprintln!(
            "[m1b-rss] total_bytes={TOTAL} rss_before_kib={b} rss_after_kib={a} rss_delta_kib={delta_kib} rss_delta_mib={:.2} vm_hwm_kib={hwm_kib} vm_hwm_mib={:.2}",
            delta_kib as f64 / 1024.0,
            hwm_kib as f64 / 1024.0
        );
        assert!(
            delta_kib < 64 * 1024,
            "RSS delta too large: {:.2} MiB",
            delta_kib as f64 / 1024.0
        );
    }

    let mut gs = TcpStream::connect(addr).await.unwrap();
    gs.write_all(format!("GET /blob/{hex} HTTP/1.1\r\nHost: {addr}\r\nRange: bytes={}-{}\r\nConnection: close\r\n\r\n", TOTAL - 1024, TOTAL - 1).as_bytes()).await.unwrap();
    gs.flush().await.unwrap();
    let mut reader = BufReader::new(gs);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    assert!(line.starts_with("HTTP/1.1 206"), "{line}");
    loop {
        line.clear();
        if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
            break;
        }
    }
    let mut tail = Vec::new();
    reader.read_to_end(&mut tail).await.unwrap();
    assert_eq!(tail, &chunk[CHUNK - 1024..]);
    server.abort();
    h.endpoint.close().await;
}

#[test]
fn prop_http_blob_range_matches_slice_oracle() {
    // Oracle: HTTP `Range` returns exact `&payload[start..=end]` or 416 when out-of-bounds.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (h, payload, hash) = rt.block_on(async {
        let _rss_guard = RSS_ISOLATION_GATE.read().await;
        let h = Harness::mem().await;
        let payload = deterministic_bytes(32_768, 5);
        let hash = Hash::new(&payload).to_hex();
        assert_eq!(
            post_multipart(
                &h.router,
                "/api/blobs/upload",
                "pbt.bin",
                "application/octet-stream",
                &payload
            )
            .await
            .0,
            StatusCode::OK
        );
        (h, payload, hash)
    });
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::with_cases(64)
    });
    runner
        .run(&(0usize..35_000, 1usize..10_000), |(start, len)| {
            rt.block_on(async {
                let end = start + len - 1;
                let (st, hdrs, body) = send_req(
                    &h.router,
                    "GET",
                    &format!("/blob/{hash}"),
                    &[("range", &format!("bytes={start}-{end}"))],
                )
                .await;
                if start < payload.len() {
                    let c_end = end.min(payload.len() - 1);
                    prop_assert_eq!(st, StatusCode::PARTIAL_CONTENT);
                    prop_assert_eq!(
                        hdrs[header::CONTENT_RANGE].to_str().unwrap(),
                        format!("bytes {start}-{c_end}/{}", payload.len())
                    );
                    prop_assert_eq!(body.as_slice(), &payload[start..=c_end]);
                } else {
                    prop_assert_eq!(st, StatusCode::RANGE_NOT_SATISFIABLE);
                    prop_assert_eq!(
                        hdrs[header::CONTENT_RANGE].to_str().unwrap(),
                        format!("bytes */{}", payload.len())
                    );
                }
                Ok(())
            })
        })
        .unwrap();
    rt.block_on(h.endpoint.close());
}

fn count_stage_files_for_pid() -> usize {
    let prefix = format!(".id-upload-stage.{}.", std::process::id());
    std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .count()
}

#[tokio::test]
async fn multipart_bounds_metadata_skip_and_backend_500() {
    // Oracle: oversized preamble/unterminated header reject 400 immediately; non-file field skipped; shut-down store yields 500 (not 400).
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let h = Harness::mem().await;

    // F1: 4 MiB preamble without boundary rejected 400.
    let mut pre = Vec::with_capacity(4 * 1024 * 1024);
    pre.resize(4 * 1024 * 1024, b'A');
    let r_pre = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=NEVERFOUND",
                )
                .body(Body::from(pre))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_pre.status(), StatusCode::BAD_REQUEST);

    // F1: 4 MiB unterminated header rejected 400.
    let mut hdr = b"--BND\r\nContent-Disposition: form-data; name=\"a".to_vec();
    hdr.resize(hdr.len() + 4 * 1024 * 1024, b'B');
    let r_hdr = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=BND")
                .body(Body::from(hdr))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_hdr.status(), StatusCode::BAD_REQUEST);

    // L3: non-file metadata field before file field selects the file field.
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"description\"\r\n\r\nNOT_A_FILE\r\n").as_bytes());
    body.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"real.bin\"\r\nContent-Type: application/octet-stream; charset=binary\r\n\r\nREAL_PAYLOAD\r\n--{BOUNDARY}--\r\n").as_bytes());
    let r_skip = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_skip.status(), StatusCode::OK);
    let sj: serde_json::Value =
        serde_json::from_slice(&to_bytes(r_skip.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(sj["hash"], Hash::new(b"REAL_PAYLOAD").to_hex());
    assert_eq!(sj["name"], "real.bin");

    // F3: shut-down backing store fails with 500 Internal Server Error, never masked as 400.
    let h_down = Harness::fs().await;
    h_down.fs_store.as_ref().unwrap().shutdown().await.unwrap();
    let r_down = h_down
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=fail.bin")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::from(b"backend-error-payload".as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_down.status(), StatusCode::INTERNAL_SERVER_ERROR);

    h_down.endpoint.close().await;
    h.endpoint.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aborted_raw_and_multipart_uploads_leak_zero_temp_files() {
    // Oracle: 5 raw + 2 multipart 1 MiB aborted uploads leave 0 files in <blobs>/temp/ and 0 stage files.
    let _rss_exclusive = RSS_ISOLATION_GATE.write().await;
    let h = Harness::fs().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let router = h.router.clone();
        async move {
            axum::serve(listener, router).await.unwrap();
        }
    });

    let stage_before = count_stage_files_for_pid();
    let chunk = vec![0x5a_u8; 64 * 1024];

    for _ in 0..5 {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(format!("POST /api/blobs/upload?filename=abort.bin HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: 10485760\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        for _ in 0..16 {
            s.write_all(&chunk).await.unwrap();
        }
        s.flush().await.unwrap();
        drop(s);
    }
    for _ in 0..2 {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let prefix = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"abort.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        s.write_all(format!("POST /api/blobs/upload HTTP/1.1\r\nHost: {addr}\r\nContent-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: 10485760\r\nConnection: close\r\n\r\n{prefix}").as_bytes()).await.unwrap();
        for _ in 0..16 {
            s.write_all(&chunk).await.unwrap();
        }
        s.flush().await.unwrap();
        drop(s);
    }

    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let mut temp_files = Vec::new();
    find_files_recursive(&h._dir.path().join("blobs").join("temp"), &mut temp_files);
    assert_eq!(
        temp_files.len(),
        0,
        "leaked files in <blobs>/temp/: {temp_files:?}"
    );
    assert_eq!(
        count_stage_files_for_pid(),
        stage_before,
        "leaked .id-upload-stage files in temp_dir"
    );
    if let Some(stage_dir) = h.state.upload_stage_dir.as_deref() {
        let mut stage_files = Vec::new();
        find_files_recursive(stage_dir, &mut stage_files);
        assert_eq!(
            stage_files.len(),
            0,
            "leaked files in upload_stage_dir: {stage_files:?}"
        );
    }

    server.abort();
    h.endpoint.close().await;
}

async fn post_counted_multipart(
    router: &Router,
    content_type: &str,
    prefix: &[u8],
    fill_byte: u8,
    total_fill: usize,
) -> (StatusCode, usize) {
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut chunks: Vec<axum::body::Bytes> = Vec::new();
    if !prefix.is_empty() {
        chunks.push(axum::body::Bytes::copy_from_slice(prefix));
    }
    let mut rem = total_fill;
    while rem > 0 {
        let take = rem.min(4096);
        chunks.push(axum::body::Bytes::from(vec![fill_byte; take]));
        rem -= take;
    }
    let counter = Arc::clone(&sent);
    let stream =
        futures_lite::stream::unfold(std::collections::VecDeque::from(chunks), move |mut q| {
            let counter = Arc::clone(&counter);
            async move {
                let chunk = q.pop_front()?;
                counter.fetch_add(chunk.len(), std::sync::atomic::Ordering::Relaxed);
                Some((Ok::<_, std::io::Error>(chunk), q))
            }
        });
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from_stream(stream))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let _ = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, sent.load(std::sync::atomic::Ordering::Relaxed))
}

#[tokio::test]
async fn multipart_r2_security_and_compatibility_regressions() {
    // Oracle: R2-F1 stops non-CRLF_CRLF floods at <= ~72 KiB, R2-F2 matches multer::parse_boundary,
    // R2-F3 accepts 100 KiB payloads containing bare "\n--BND", reviewer_r2_1 #1 caps padded preamble.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let h = Harness::mem().await;

    // R2-F1: header terminator bypass attempts stop early with 400.
    for prefix in [
        b"--BND\r\nContent-Disposition: form-data; name=\"a\"\n\n".as_slice(),
        b"--BND\r\n\n".as_slice(),
        b"--BND\r\n\r\r\n".as_slice(),
        b"--BND\r\n\r\n".as_slice(),
        b"--BND\r\nContent-Disposition: form-data; name=\"desc\"\r\n\r\nhi\r\n--BND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.bin\"\n\n".as_slice(),
    ] {
        let (st, sent) = post_counted_multipart(&h.router, "multipart/form-data; boundary=BND", prefix, b'B', 256 * 1024).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "prefix={prefix:?}");
        assert!(sent <= 72 * 1024, "prefix={prefix:?} pulled {sent} bytes");
    }

    // Empty headers: 2-CRLF short form fails cleanly; 3-CRLF form reaches multer cleanly (no bypass).
    let (st_eh2, _) = post_counted_multipart(
        &h.router,
        "multipart/form-data; boundary=BND",
        b"--BND\r\n\r\nhello\r\n--BND--\r\n",
        b' ',
        0,
    )
    .await;
    assert_eq!(st_eh2, StatusCode::BAD_REQUEST);
    let (st_eh3, _) = post_counted_multipart(
        &h.router,
        "multipart/form-data; boundary=BND",
        b"--BND\r\n\r\n\r\nhello\r\n--BND--\r\n",
        b' ',
        0,
    )
    .await;
    assert_eq!(st_eh3, StatusCode::BAD_REQUEST);

    // R2-F2: quoted boundaries with leading/trailing spaces and raw backslashes match multer::parse_boundary.
    let valid_data = deterministic_bytes(100_000, 77);
    let valid_hex = Hash::new(&valid_data).to_hex();
    for (ct_param, wire_bnd, mismatch_bnd) in [
        ("\"BND \"", "BND ", "BND"),
        ("\" BND\"", " BND", "BND"),
        ("\"a\\\\b\"", "a\\\\b", "a\\b"),
    ] {
        let ct = format!("multipart/form-data; boundary={ct_param}");
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{wire_bnd}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"q.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        body.extend_from_slice(&valid_data);
        body.extend_from_slice(format!("\r\n--{wire_bnd}--\r\n").as_bytes());
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/blobs/upload")
                    .header(header::CONTENT_TYPE, &ct)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "ct={ct}");
        let json: serde_json::Value =
            serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(json["hash"], valid_hex, "ct={ct}");

        let attack_prefix = format!("--{mismatch_bnd}\r\n\r\n");
        let (ast, asent) =
            post_counted_multipart(&h.router, &ct, attack_prefix.as_bytes(), b'B', 256 * 1024)
                .await;
        assert_eq!(ast, StatusCode::BAD_REQUEST, "mismatch ct={ct}");
        assert!(asent <= 72 * 1024, "mismatch ct={ct} pulled {asent} bytes");
    }

    // R2-F3: valid 100 KiB uploads containing bare LF lookalikes return 200 with exact bytes.
    for (needle, fill) in [
        (b"hello\n--BND--\n".as_slice(), b'Q'),
        (b"hello\n--BND\r\n".as_slice(), b'R'),
    ] {
        let mut payload = needle.to_vec();
        payload.resize(needle.len() + 100_000, fill);
        let expected_hex = Hash::new(&payload).to_hex();
        let mut body = Vec::new();
        body.extend_from_slice(b"--BND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"lf.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&payload);
        body.extend_from_slice(b"\r\n--BND--\r\n");
        let resp = h
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/blobs/upload")
                    .header(header::CONTENT_TYPE, "multipart/form-data; boundary=BND")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "needle={needle:?}");
        let json: serde_json::Value =
            serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
        assert_eq!(json["hash"], expected_hex, "needle={needle:?}");
    }

    // reviewer_r2_1 #1: repeated "\n--B" + 256 spaces + "\rX" rejected within <= 64 KiB.
    let mut padded = Vec::new();
    while padded.len() < 128 * 1024 {
        padded.extend_from_slice(b"\n--B");
        padded.extend(std::iter::repeat_n(b' ', 256));
        padded.extend_from_slice(b"\rX");
    }
    let (pst, psent) = post_counted_multipart(
        &h.router,
        "multipart/form-data; boundary=B",
        &padded[..4096],
        b' ',
        0,
    )
    .await;
    assert_eq!(pst, StatusCode::BAD_REQUEST);
    assert!(psent <= 64 * 1024, "padded preamble pulled {psent} bytes");
    let sent_pad = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut q = std::collections::VecDeque::new();
    for chunk in padded.chunks(2048) {
        q.push_back(axum::body::Bytes::copy_from_slice(chunk));
    }
    let c_pad = Arc::clone(&sent_pad);
    let pad_stream = futures_lite::stream::unfold(q, move |mut dq| {
        let c_pad = Arc::clone(&c_pad);
        async move {
            let chunk = dq.pop_front()?;
            c_pad.fetch_add(chunk.len(), std::sync::atomic::Ordering::Relaxed);
            Some((Ok::<_, std::io::Error>(chunk), dq))
        }
    });
    let r_pad = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload")
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=B")
                .body(Body::from_stream(pad_stream))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r_pad.status(), StatusCode::BAD_REQUEST);
    assert!(sent_pad.load(std::sync::atomic::Ordering::Relaxed) <= 64 * 1024);

    h.endpoint.close().await;
}

#[tokio::test]
async fn blob_upload_enforces_configurable_max_bytes_raw_chunked_and_multipart() {
    // Oracle (#27932): exact-cap upload returns 200; 1-byte-over raw (Content-Length &
    // chunked) and multipart return 413 Payload Too Large with 0 leaked stage files.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let mut h = Harness::fs().await;
    let cap: u64 = 128 * 1024; // >64 KiB so it spills to disk before hitting the cap
    h.state
        .set_blob_upload_limiter(id_web::BlobUploadLimiter::new(
            Some(cap),
            16,
            120,
            std::time::Duration::from_secs(60),
        ));
    let router = create_router(h.state.clone(), WebSecurity::default());

    // Exact cap succeeds (raw).
    let exact = deterministic_bytes(cap as usize, 11);
    let exact_hex = Hash::new(&exact).to_hex();
    let ok_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=exact.bin")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, exact.len().to_string())
                .body(Body::from(exact))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let ok_json: serde_json::Value =
        serde_json::from_slice(&to_bytes(ok_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(ok_json["hash"], exact_hex);

    // 1 byte over with Content-Length header rejected 413 fast-path.
    let over = deterministic_bytes(cap as usize + 1, 12);
    let cl_over = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=over-cl.bin")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, over.len().to_string())
                .body(Body::from(over.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cl_over.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let cl_json: serde_json::Value =
        serde_json::from_slice(&to_bytes(cl_over.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(cl_json["reason"], "payload_too_large");
    assert_eq!(cl_json["max_upload_bytes"], cap);

    // 1 byte over streamed without Content-Length rejected 413 mid-stream, cleaning stage file.
    let chunks: Vec<axum::body::Bytes> = over
        .chunks(32 * 1024)
        .map(axum::body::Bytes::copy_from_slice)
        .collect();
    let stream = futures_lite::stream::iter(chunks.into_iter().map(Ok::<_, std::io::Error>));
    let stream_over = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/blobs/upload?filename=over-stream.bin")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::from_stream(stream))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stream_over.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 1 byte over multipart payload rejected 413, leaving 0 stage files.
    let (mp_st, mp_body) = post_multipart(
        &router,
        "/api/blobs/upload",
        "over-mp.bin",
        "application/octet-stream",
        &over,
    )
    .await;
    assert_eq!(
        mp_st,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        String::from_utf8_lossy(&mp_body)
    );

    let stage_dir = h
        .state
        .upload_stage_dir
        .as_deref()
        .expect("persistent state sets upload_stage_dir");
    let mut stage_files = Vec::new();
    find_files_recursive(stage_dir, &mut stage_files);
    assert_eq!(
        stage_files.len(),
        0,
        "413 rejections leaked stage files: {stage_files:?}"
    );

    h.endpoint.close().await;
}

#[tokio::test]
async fn blob_upload_enforces_in_flight_concurrency_and_per_source_rate_limit() {
    // Oracle (#27932): max_in_flight=1 rejects overlapping upload with 429 concurrency_limited
    // and releases the slot on completion; per-source rate limit rejects 3rd upload from same IP
    // with 429 rate_limited + Retry-After while another IP succeeds.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let mut h = Harness::mem().await;
    h.state
        .set_blob_upload_limiter(id_web::BlobUploadLimiter::new(
            Some(1024 * 1024),
            1,
            2,
            std::time::Duration::from_secs(60),
        ));
    let router = create_router(h.state.clone(), WebSecurity::default());

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(4);
    let body_stream = futures_lite::stream::unfold(rx, |mut rx| async move {
        let item = rx.recv().await?;
        Some((item, rx))
    });
    let ip_a: std::net::SocketAddr = "203.0.113.10:40001".parse().unwrap();
    let ip_b: std::net::SocketAddr = "203.0.113.20:40002".parse().unwrap();

    let mut req1 = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=one.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from_stream(body_stream))
        .unwrap();
    req1.extensions_mut()
        .insert(axum::extract::ConnectInfo(ip_a));
    let first_task = tokio::spawn({
        let router = router.clone();
        async move { router.oneshot(req1).await.unwrap() }
    });
    tx.send(Ok(axum::body::Bytes::from_static(b"part1")))
        .await
        .unwrap();
    // Wait briefly until first_task has acquired its concurrency slot.
    for _ in 0..50 {
        if h.state.blob_upload_limiter.in_flight_count() == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(h.state.blob_upload_limiter.in_flight_count(), 1);

    // Second concurrent upload is refused with 429 concurrency_limited.
    let mut req_conc = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=two.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(b"concurrent".as_slice()))
        .unwrap();
    req_conc
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(ip_b));
    let conc_resp = router.clone().oneshot(req_conc).await.unwrap();
    assert_eq!(conc_resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(conc_resp.headers().contains_key(header::RETRY_AFTER));
    let conc_json: serde_json::Value =
        serde_json::from_slice(&to_bytes(conc_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(conc_json["reason"], "concurrency_limited");

    // Finish first upload; concurrency slot must drop back to 0.
    drop(tx);
    let resp1 = first_task.await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    assert_eq!(h.state.blob_upload_limiter.in_flight_count(), 0);

    // Second upload from ip_a succeeds (uses 2/2 rate budget); 3rd from ip_a is 429 rate_limited.
    let mut req2 = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=second.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(b"second".as_slice()))
        .unwrap();
    req2.extensions_mut()
        .insert(axum::extract::ConnectInfo(ip_a));
    assert_eq!(
        router.clone().oneshot(req2).await.unwrap().status(),
        StatusCode::OK
    );

    let mut req3 = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=third.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(b"third".as_slice()))
        .unwrap();
    req3.extensions_mut()
        .insert(axum::extract::ConnectInfo(ip_a));
    let resp3 = router.clone().oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(resp3.headers().contains_key(header::RETRY_AFTER));
    let rate_json: serde_json::Value =
        serde_json::from_slice(&to_bytes(resp3.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(rate_json["reason"], "rate_limited");

    // Independent source ip_b was never penalized by the earlier concurrency refusal and still succeeds.
    let mut req_b = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=other-ip.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(b"other-source".as_slice()))
        .unwrap();
    req_b
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(ip_b));
    assert_eq!(
        router.clone().oneshot(req_b).await.unwrap().status(),
        StatusCode::OK
    );

    h.endpoint.close().await;
}

#[tokio::test]
async fn blob_upload_spills_stage_file_into_store_volume_dir_not_env_temp_dir() {
    // Oracle (#27932): a >64 KiB upload in progress spills its .id-upload-stage file inside
    // AppState.upload_stage_dir (beside the store), never std::env::temp_dir(), and deletes it on finish.
    let _rss_guard = RSS_ISOLATION_GATE.read().await;
    let h = Harness::fs().await;
    let stage_dir = h
        .state
        .upload_stage_dir
        .clone()
        .expect("persistent AppState sets upload_stage_dir");
    assert_eq!(stage_dir, h._dir.path().join(id_web::UPLOAD_STAGE_DIR_NAME));

    let temp_before = count_stage_files_for_pid();
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(4);
    let body_stream = futures_lite::stream::unfold(rx, |mut rx| async move {
        let item = rx.recv().await?;
        Some((item, rx))
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/blobs/upload?filename=spilled.bin")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from_stream(body_stream))
        .unwrap();
    let task = tokio::spawn({
        let router = h.router.clone();
        async move { router.oneshot(req).await.unwrap() }
    });

    // Send 96 KiB (> 64 KiB in-memory cap) so staging spills to disk while request stays open.
    tx.send(Ok(axum::body::Bytes::from(vec![0x42_u8; 96 * 1024])))
        .await
        .unwrap();
    let mut found_in_stage_dir = false;
    for _ in 0..50 {
        let mut files = Vec::new();
        find_files_recursive(&stage_dir, &mut files);
        if files.iter().any(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(".id-upload-stage."))
        }) {
            found_in_stage_dir = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(
        found_in_stage_dir,
        "expected spilled stage file inside {}",
        stage_dir.display()
    );
    assert_eq!(
        count_stage_files_for_pid(),
        temp_before,
        "spilled stage file must not be created in std::env::temp_dir()"
    );

    drop(tx);
    let resp = task.await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut after_files = Vec::new();
    find_files_recursive(&stage_dir, &mut after_files);
    assert_eq!(
        after_files.len(),
        0,
        "stage file not cleaned up after upload completed: {after_files:?}"
    );

    h.endpoint.close().await;
}

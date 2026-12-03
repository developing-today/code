//! Comprehensive HTTP integration tests for `id-web`'s unified multi-app,
//! viewers, media, IDBUNDLE v1, layout/caps, social, knowledge, talk-page, and
//! collab HTTP surface.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use ed25519_dalek::{Signer as _, SigningKey};
use id_web::default_home::DefaultHomeState;
use id_web::{AppState, WebSecurity, create_router};
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tower::ServiceExt as _;

const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

// Minimal valid 1x1 PNG (67 bytes, valid IHDR + IDAT + IEND)
const SAMPLE_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
    0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
    0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
    0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn spki_pem(sk: &SigningKey) -> String {
    let mut der = Vec::with_capacity(44);
    der.extend_from_slice(&ED25519_SPKI_PREFIX);
    der.extend_from_slice(sk.verifying_key().as_bytes());
    let b64 = BASE64_STD.encode(&der);
    format!("-----BEGIN PUBLIC KEY-----\n{b64}\n-----END PUBLIC KEY-----\n")
}

fn canonical_json(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap(),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", serde_json::to_string(k).unwrap(), canonical_json(&map[k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

fn sign_canonical_b64(sk: &SigningKey, v: &Value) -> String {
    let sig = sk.sign(canonical_json(v).as_bytes());
    BASE64_STD.encode(sig.to_bytes())
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let dig = h.finalize();
    let mut s = String::with_capacity(64);
    for b in dig {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

async fn make_router() -> (Router, tempfile::TempDir) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "routes-integ-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [7u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    (create_router(state, WebSecurity::default()), dir)
}

async fn make_router_with_scoped_fs(scoped_root: std::path::PathBuf) -> (Router, tempfile::TempDir) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "routes-scoped-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let mut state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [7u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    state.set_default_home(Arc::new(
        DefaultHomeState::new().with_scoped_fs_root(scoped_root),
    ));
    (create_router(state, WebSecurity::default()), dir)
}

async fn send(router: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

async fn get_req(router: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    send(router, Request::builder().uri(uri).body(Body::empty()).unwrap()).await
}

async fn post_json(router: &Router, uri: &str, body: Value) -> (StatusCode, Value, String) {
    let (status, _, bytes) = send(
        router,
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
    )
    .await;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let val = serde_json::from_str(&text).unwrap_or(Value::Null);
    (status, val, text)
}

#[tokio::test]
async fn viewers_pdf_decks_image_media_stream_html_and_wasm_routes_work() {
    let (router, _dir) = make_router().await;

    // 1. Docs viewer HTML + deterministic PDF 1.4 + EPUB/PDF parse
    let (s, _, b) = get_req(&router, "/apps/docs-viewer").await;
    assert_eq!(s, StatusCode::OK);
    let html = String::from_utf8(b).unwrap();
    assert!(html.contains("Table of Contents"));
    assert!(!html.contains("<script"));

    let pdf_req = json!({ "title": "Spec Guide", "blocks": ["Line 1", "Line (2)"] });
    let (s1, _, b1) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&pdf_req).unwrap()))
            .unwrap(),
    )
    .await;
    let (s2, _, b2) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&pdf_req).unwrap()))
            .unwrap(),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(b1, b2);
    assert!(b1.starts_with(b"%PDF-1.4\n"));
    assert!(b1.ends_with(b"%%EOF\n"));
    assert!(String::from_utf8_lossy(&b1).contains("/WinAnsiEncoding"));

    let (s, j, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(b"%PDF-CORRUPT") }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(j["error"], "corrupt_pdf");

    // 2. Decks clamp
    let (s, _, b) = get_req(&router, "/api/decks/slide?index=-5").await;
    assert_eq!(s, StatusCode::OK);
    let neg: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(neg["clampedIndex"], 0);
    let (s, _, b) = get_req(&router, "/api/decks/slide?index=999").await;
    assert_eq!(s, StatusCode::OK);
    let over: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(over["clampedIndex"], 2);

    // 3. Image inspect valid + MIME spoof 415 + pixel ceiling 413
    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(SAMPLE_1X1_PNG),
            "width": 1,
            "height": 1
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["ok"], true);

    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(b"<html>bad</html>"),
            "width": 10,
            "height": 10
        }),
    )
    .await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(j["error"], "mime_magic_mismatch");

    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(SAMPLE_1X1_PNG),
            "width": 20000,
            "height": 20000
        }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "pixel_ceiling_exceeded");

    // 4. MediaStream 256 MiB ceiling + FrameTooLarge + Oversize + Abort leaves 0 artifacts
    let (s, open, _) = post_json(
        &router,
        "/api/media/stream/open",
        json!({ "ceilingBytes": 268_435_456u64, "initialCredit": 5000 }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let sid = open["streamId"].as_str().unwrap().to_owned();

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 65_537 }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "FrameTooLarge");
    assert_eq!(j["credit"], 5000);

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 65_536, "repeat": 4096 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["bufferedBytes"], 268_435_456u64);

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "Oversize");
    assert_eq!(j["bufferedBytes"], 268_435_456u64);

    let (s, j, _) = post_json(&router, "/api/media/stream/abort", json!({ "streamId": sid })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["discarded"], true);

    // 5. Terminal ladder strips ESC/OSC/Kitty APC cleanly
    let (s, j, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({ "guest_caption": "hello \x1b[31mred\x1b[0m \x1b_Gf=24;AAAA\x1b\\ world" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(!j["rendered_text"].as_str().unwrap().contains('\x1b'));

    // 6. HTML viewer XSS neutralization + Web ABI v1 WASM delivery
    let (s, _, b) = get_req(&router, "/apps/html-viewer?doc=xss").await;
    assert_eq!(s, StatusCode::OK);
    let xss_html = String::from_utf8(b).unwrap().to_ascii_lowercase();
    assert!(!xss_html.contains("javascript:"));
    assert!(!xss_html.contains("vbscript:"));
    assert!(!xss_html.contains("<script"));
    assert!(xss_html.contains("id=\"bad-btn\""));

    // Hermetic WASM fixture (#18697): the real `<app>-web.wasm` modules are
    // Roc build artifacts (gitignored — see `apps/<app>/web/build.sh`), so a
    // fresh checkout has none on disk and the disk-delivery route below
    // correctly answers 404. Point `ID_APPS_DIR` at a fixture tree holding
    // synthetic valid modules (magic + version header, >10_000 bytes) so the
    // route's oracle — 200, `application/wasm`, magic header, size floor,
    // 404 for unknown apps, 400 for traversal slugs — is exercised
    // identically on any machine, with or without a Roc toolchain build.
    // Oracle: `find_disk_web_wasm`'s `ID_APPS_DIR` scoped search accepts
    // `<dir>/<app>-web.wasm` confined to the canonicalized fixture dir.
    let apps_fixture = tempfile::tempdir().unwrap();
    for app in ["chess", "html-viewer"] {
        let mut bytes = b"\0asm\x01\x00\x00\x00".to_vec();
        bytes.resize(10_001, 0);
        std::fs::write(apps_fixture.path().join(format!("{app}-web.wasm")), bytes).unwrap();
    }
    // SAFETY: this test is the only one in this binary that requests
    // `*-web.wasm` routes, and the variable is removed again before the
    // test ends, so no concurrently running test can observe the scoped
    // directory through `find_disk_web_wasm`.
    unsafe { std::env::set_var("ID_APPS_DIR", apps_fixture.path()) };

    let (s, h, wasm_bytes) = get_req(&router, "/static/chess-web.wasm").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "application/wasm");
    assert!(wasm_bytes.len() > 10_000);
    assert_eq!(&wasm_bytes[0..8], b"\0asm\x01\x00\x00\x00");

    let (s, h, hv_bytes) = get_req(&router, "/apps/html-viewer-web.wasm").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "application/wasm");
    assert!(hv_bytes.len() > 10_000);
    assert_eq!(&hv_bytes[0..8], b"\0asm\x01\x00\x00\x00");

    let (s, _, b) = get_req(&router, "/static/nonexistent-fake-web.wasm").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let nf: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(nf["error"], "wasm_not_found");

    let (s, _, b) = get_req(&router, "/static/..%2F..%2Fetc%2Fpasswd-web.wasm").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let bad_slug: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(bad_slug["error"], "invalid_wasm_slug");

    let (s, _, b) = get_req(&router, "/apps/..%2F..%2Fchess-web.wasm").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let bad_slug2: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(bad_slug2["error"], "invalid_wasm_slug");

    // SAFETY: see the `set_var` above — restores the pre-test environment
    // so the scoped fixture cannot leak into other tests.
    unsafe { std::env::remove_var("ID_APPS_DIR") };
}

#[tokio::test]
async fn idbundle_v1_verify_before_merge_and_transport_revocation_work() {
    let (router, _dir) = make_router().await;

    let (s, packed, _) = post_json(
        &router,
        "/api/idbundle/pack",
        json!({
            "creator_identity": "did:id:alice",
            "objects": [
                { "kind": 1, "payload_json": { "title": "Note 1" } },
                { "kind": 2, "payload_json": { "verb": "mention", "target": "raw-blake3-256.ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff" } }
            ],
            "extra_tlvs": [{ "tag": 0x82, "value_utf8": "noncrit" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let b64 = packed["bundle_b64"].as_str().unwrap();
    let raw = BASE64_STD.decode(b64).unwrap();
    assert_eq!(&raw[0..8], b"IDBUNDLE");

    // Clean import into peer store
    let (s, imp, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": b64, "peer_store_id": "peer-clean" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(imp["imported_count"], 2);
    assert_eq!(imp["dangling_mentions"].as_array().unwrap().len(), 1);
    assert_eq!(imp["ignored_noncritical_tags"], json!([0x82]));

    // 1-byte payload tamper, 1-byte sig tamper, trailing byte -> ALL import 0
    let mut bad_payload = raw.clone();
    *bad_payload.last_mut().unwrap() ^= 0x01;
    let (s, r1, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&bad_payload), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r1["error"], "digest_mismatch");
    assert_eq!(r1["imported_count"], 0);

    let mlen = u32::from_be_bytes([raw[10], raw[11], raw[12], raw[13]]) as usize;
    let mut bad_sig = raw.clone();
    bad_sig[15 + mlen] ^= 0x80;
    let (s, r2, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&bad_sig), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r2["error"], "bad_signature");

    let mut trail = raw.clone();
    trail.push(0x00);
    let (s, r3, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&trail), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r3["error"], "trailing_bytes");

    let (s, _, b) = get_req(&router, "/api/idbundle/peer-store?peer_store_id=peer-bad").await;
    assert_eq!(s, StatusCode::OK);
    let ps: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(ps["count"], 0);

    // Store-and-forward transport dispatch -> revoke -> receive 403
    let (s, env, _) = post_json(
        &router,
        "/api/transport/dispatch",
        json!({
            "send_adapter": "gemini-tls",
            "recv_adapter": "ssh-stream",
            "reply_route": "ssh://127.0.0.1/test",
            "action": "read",
            "authenticated_sender": "alice",
            "cap_token": "cap-integ-rev-1"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let env_id = env["envelope"]["id"].as_str().unwrap().to_owned();
    let (s, _, _) = post_json(
        &router,
        "/api/transport/revoke",
        json!({ "cap_token": "cap-integ-rev-1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, r, _) = post_json(
        &router,
        "/api/transport/receive",
        json!({ "envelope_id": env_id }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(r["error"], "capability_revoked_at_receipt");
}

#[tokio::test]
async fn layout_caps_d1_qr_and_drafts_routes_work() {
    let (router, _dir) = make_router().await;

    // 1. Layout responsive & workspace pages
    let (s, _, b) = get_req(&router, "/layout/workspace").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8(b).unwrap().contains("window.__layoutPool"));

    // 2. Layout solve depth > 16 rejection
    let mut deep = json!({ "kind": "Leaf", "slot_id": "d", "app_id": "obsidian" });
    for _ in 0..18 {
        deep = json!({ "kind": "Split", "dir": "v", "weights": [1], "children": [deep] });
    }
    let (s, j, _) = post_json(
        &router,
        "/api/layout/solve",
        json!({ "tree": deep, "viewport": { "x": 0, "y": 0, "w": 1440, "h": 900 } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "depth_limit_exceeded");

    // 3. Layout introspect Tier 0..3
    let (s, _, _) = post_json(&router, "/api/layout/introspect", json!({ "tier": 0, "grants": [] })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(&router, "/api/layout/introspect", json!({ "tier": 3, "grants": ["*"] })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, j, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 3, "grants": ["layout.inspect.background"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["background_sessions"].as_array().unwrap().len(), 2);

    // 4. Real id-caps endpoints
    let (s, j, _) = post_json(
        &router,
        "/api/caps/compose",
        json!({
            "mode": "embed",
            "parent": { "capabilities": ["layout.self", "embed.slot"] },
            "child": { "capabilities": ["layout.self", "http.fetch"] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["parent_effective"]["is_pure"], true);
    assert_eq!(j["child_effective"]["is_pure"], false);
    assert_eq!(j["allow_direct_ipc"], false);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/notice",
        json!({
            "baseline": ["layout.self", "time.tick"],
            "requested": ["layout.self", "time.tick", "http.fetch", "client.file.read"],
            "policy": "grant-on-use"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["delta_count"], 2);
    assert_eq!(j["default_choice"], Value::Null);
    assert_eq!(j["client_side"].as_array().unwrap().len(), 1);
    assert_eq!(j["server_side"].as_array().unwrap().len(), 1);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/classify",
        json!({ "capability": "rogue.exfil.v9" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["class_id"], "unknown");
    assert_eq!(j["purity"], "Impure(Unknown)");
    assert_eq!(j["subsumed_by_wildcard"], false);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/library-gate",
        json!({
            "platform_surface": ["layout.self", "time.tick", "http.fetch"],
            "world_requested": ["layout.self"],
            "transitive_reqs": ["time.tick", "exec.python", "rogue.exfil.v9"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["code"], "import_requirement_unmet");
    assert_eq!(j["excess"].as_array().unwrap().len(), 3);

    // 5. QR encode/decode with 10-bit corruption -> ReedSolomonError
    let uri = format!("id://any/graph/v2/obj/raw-blake3-256.{}", "a".repeat(64));
    let (s, enc, _) = post_json(&router, "/api/qr/encode", json!({ "uri": uri })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(enc["qrForm"], uri.to_ascii_uppercase());
    assert!(enc["svg"].as_str().unwrap().contains("<path"));

    let mut mat = enc["matrix"].as_array().unwrap().clone();
    let mut row15 = mat[15].as_array().unwrap().clone();
    for cell in row15.iter_mut().take(20).skip(10) {
        *cell = json!(i32::from(!cell.as_bool().unwrap()));
    }
    mat[15] = Value::Array(row15);
    let (s, bad_dec, _) = post_json(&router, "/api/qr/decode", json!({ "matrix": mat })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(bad_dec["error"], "ReedSolomonError");
}

#[tokio::test]
async fn games_social_knowledge_d2_interchange_talk_and_collab_routes_work() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[1u8; 32]);
    let bob = SigningKey::from_bytes(&[2u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);

    // 1. Playable board game signed post + turn + wrong signer 403
    let gp_payload = json!({
        "id": "gp-test-1",
        "author": "alice",
        "package": { "hash": "pkg-h1", "version": "1.0.0" },
        "participants": [
            { "author": "alice", "role": "white", "pubkey": alice_pem },
            { "author": "bob", "role": "black", "pubkey": bob_pem }
        ]
    });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({
            "post": gp_payload,
            "signature": sign_canonical_b64(&alice, &gp_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let turn0 = json!({ "game_post": "gp-test-1", "turn_index": 0, "author": "alice", "role": "white", "move": "e2e4" });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/turn",
        json!({ "turn": turn0, "signature": sign_canonical_b64(&alice, &turn0), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let wrong_turn = json!({ "game_post": "gp-test-1", "turn_index": 1, "author": "alice", "role": "white", "move": "d2d4" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/turn",
        json!({ "turn": wrong_turn, "signature": sign_canonical_b64(&alice, &wrong_turn), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "wrong_turn_signer");

    // 2. AppResult Stream PEM+b64 witness verification -> badge: "verified"
    let sig_payload = json!({ "app_id": "chess", "result_kind": "match", "outcome": "1-0", "score": 100 });
    let (s, j, _) = post_json(
        &router,
        "/api/stream",
        json!({
            "id": "ar-custom-1",
            "kind": "app_result",
            "author": "alice",
            "app_result": {
                "app_id": "chess",
                "result_kind": "match",
                "outcome": "1-0",
                "score": 100,
                "witnesses": [{ "pubkey": alice_pem, "signature": sign_canonical_b64(&alice, &sig_payload) }]
            }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["badge"], "verified");
    assert_eq!(j["item"]["id"], "ar-custom-1");

    // 3. Obsidian #1369 verbatim + MisplacedNode + #17070 XSS escaping
    let md = "---\ntitle: Café / 東京\n\nauthor: alice\n---\n\nSee [[TargetNote]]\n";
    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/z1",
        json!({ "content": md, "owner": "alice", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["content"], md);
    assert_eq!(j["ast"]["content"][0]["type"], "front_matter");

    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/mis",
        json!({ "ast": { "type": "doc", "content": [{ "type": "paragraph" }, { "type": "front_matter", "raw": "a: 1" }] } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "MisplacedNode");

    let (s, _, b) = get_req(&router, "/obsidian/editor?doc=%3C/script%3E%3Cimg%20src=x%3E").await;
    assert_eq!(s, StatusCode::OK);
    let ed_html = String::from_utf8(b).unwrap();
    assert!(!ed_html.contains("</script><img"));

    // 4. Core Graph D2 A10 byte-for-byte identity & zero secret leak
    let now = 1_700_000_000i64;
    let (s1, _, raw_no_grant) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": false,
            "now": now,
            "embeds": [{ "link_id": "l10", "target_id": "priv-doc", "kind": "snapshot" }]
        }),
    )
    .await;
    let (s2, _, raw_with_grant) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": false,
            "now": now,
            "embeds": [{
                "link_id": "l10",
                "target_id": "priv-doc",
                "kind": "snapshot",
                "grant": { "grant_id": "g1", "issuer": "bob", "link": "l10", "covers": { "object": "priv-doc" }, "not_before": now - 10, "not_after": now + 3600 }
            }]
        }),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(raw_no_grant, raw_with_grant);
    assert!(!raw_with_grant.contains("SECRET-PROJECT-OMEGA"));

    // 5. Interchange R11 fail-closed writes 0 files
    let nat_dir = tempfile::tempdir().unwrap();
    let (s, _, txt) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({ "actor": "alice", "out_dir": nat_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!txt.contains("PRIVATE-P4-SECRET"));
    assert_eq!(std::fs::read_dir(nat_dir.path()).unwrap().count(), 0);

    // 6. Talk Page (both dialects) + Collab cycle checks + D5 coalescence
    let (s, tp, _) = post_json(
        &router,
        "/api/talk/post",
        json!({ "object_id": "doc-x", "pinned_version": "v1", "author": "alice", "body": "Initial review" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tid = tp["post"]["id"].as_str().unwrap().to_owned();
    let (s, red, _) = post_json(&router, "/api/talk/redact", json!({ "post_id": tid })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(red["entry"]["body"], Value::Null);
    let (s, ver_ok, _) = post_json(&router, "/api/talk/verify-chain", json!({ "object_id": "doc-x" })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_ok["ok"], true);
    let mut tampered = red["entry"].clone();
    tampered["author"] = Value::String("mallory".to_owned());
    let (s, ver_bad, _) = post_json(&router, "/api/talk/verify-chain", json!({ "entries": [tampered] })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_bad["ok"], false);
    assert_eq!(ver_bad["error"], "chain_tamper_detected");

    let (s, cyc, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "JIRA-3", "to": "JIRA-1" })).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(cyc["error"], "dag_cycle_detected");

    let (s1, _, t1) = post_json(&router, "/api/d5/graph/query", json!({ "focus": "jira-priv-42", "viewer": "outsider" })).await;
    let (s2, _, t2) = post_json(&router, "/api/d5/graph/query", json!({ "focus": "nonexistent-999", "viewer": "outsider" })).await;
    assert_eq!(s1, StatusCode::NOT_FOUND);
    assert_eq!(s1, s2);
    assert_eq!(t1, t2);
}

#[tokio::test]
async fn irc_phpbb_twitter_instagram_didit_proxy_notion_and_interchange_work() {
    let (router, _dir) = make_router().await;
    let key = SigningKey::from_bytes(&[5u8; 32]);
    let pem = spki_pem(&key);

    // 1. IRC join + cap_denied + supersede refused + unknown verb omitted from view
    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "text": "/join #dev" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["roster"], json!(["alice"]));

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": false, "text": "nope" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "cap_denied");

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": true, "verb": "supersede", "text": "nope" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "verb_not_allowed_in_chat");

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": true, "verb": "future_verb_99", "text": "stored only" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["view_count"], 0);
    assert_eq!(j["store_count"], 1);

    // 2. phpBB HTML + topic + post + moderate + FreshnessToken (nothing-new -> delta -> forged resync)
    let (s, _, b) = get_req(&router, "/phpbb/board/general").await;
    assert_eq!(s, StatusCode::OK);
    let pb_html = String::from_utf8(b).unwrap();
    assert!(!pb_html.contains("<script"));
    assert!(pb_html.contains("General Discussion"));

    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/topic",
        json!({ "object_id": "t-1", "board": "general", "author": "alice", "title": "Spec", "body": "Body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/post",
        json!({ "topic_id": "t-1", "object_id": "p-1", "author": "bob", "body": "Reply 1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/phpbb/view?topic_id=t-1").await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let tok = view["freshness_token"].clone();
    let (s, p1, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p1["status"], "nothing-new");

    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/post",
        json!({ "topic_id": "t-1", "object_id": "p-2", "author": "carol", "body": "Reply 2" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, p2, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p2["status"], "delta");

    let (s, p_bad, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": { "view_id": "phpbb:t-1", "token_cbor_b64": "AAAA" } })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p_bad["status"], "resync");

    // 3. Twitter petname override + ATProto CAR verification preserving unknown lexicon
    let (s, _, _) = post_json(
        &router,
        "/api/twitter/petname",
        json!({ "viewer": "bob", "target_did": "did:plc:alice", "petname": "Alice Peer" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/twitter/profile?viewer=bob&did=did:plc:alice").await;
    assert_eq!(s, StatusCode::OK);
    let prof: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(prof["rendered_name"], "Alice Peer");
    assert_eq!(prof["is_petname"], true);

    let custom_rec = json!({ "$type": "app.custom.v1", "hello": "world" });
    let rec_bytes = serde_json::to_vec(&custom_rec).unwrap();
    let commit = json!({ "did": "did:plc:alice123", "rev": 2, "data": sha256_hex(&rec_bytes) });
    let (s, atp, _) = post_json(
        &router,
        "/api/twitter/atproto/verify",
        json!({
            "did": "did:plc:alice123",
            "pubkey": pem,
            "audit_log": [{ "op": "create" }],
            "commit": commit,
            "commit_sig": sign_canonical_b64(&key, &commit),
            "car_blocks": [{ "cid_sha256": sha256_hex(&rec_bytes), "bytes_b64": BASE64_STD.encode(&rec_bytes) }],
            "mst_valid": true,
            "prev_rev": 1
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(atp["verified"], true);
    assert_eq!(atp["records"][0], custom_rec);

    // 4. Instagram media + nosniff + Did-It WriterSet + Proxy default write-off
    let png_sha = sha256_hex(SAMPLE_1X1_PNG);
    let (s, up, _) = post_json(
        &router,
        "/api/instagram/media",
        json!({ "id": "ig-1", "media_type": "image/png", "bytes_b64": BASE64_STD.encode(SAMPLE_1X1_PNG), "expected_hash": png_sha }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(up["media_ref"]["sort"], "image");
    let (s, h, b) = get_req(&router, "/api/instagram/media/ig-1").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
    assert_eq!(b, SAMPLE_1X1_PNG);

    let (s, _, _) = post_json(&router, "/api/sticky-didit/expectation", json!({ "id": "e1", "target_count": 2 })).await;
    assert_eq!(s, StatusCode::OK);
    let rec_payload = json!({ "id": "r1", "expectation_id": "e1", "author": "A", "raw_cbor_b64": BASE64_STD.encode(b"cbor") });
    let (s, _, _) = post_json(
        &router,
        "/api/sticky-didit/record",
        json!({
            "id": "r1",
            "expectation_id": "e1",
            "author": "A",
            "raw_cbor_b64": BASE64_STD.encode(b"cbor"),
            "pubkey": pem,
            "signature": sign_canonical_b64(&key, &rec_payload)
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, ev, _) = post_json(
        &router,
        "/api/sticky-didit/evaluate",
        json!({ "expectation_id": "e1", "trusted_writers": ["A"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ev["counts_for_me"], 1);
    assert_eq!(ev["verdict"], "due");

    let (s, _, _) = post_json(
        &router,
        "/api/proxy/adapters",
        json!({
            "name": "zulip-1",
            "shape": "proxy",
            "identity_binding": "mapped",
            "custody": "op",
            "translation_boundary": "tb",
            "platform_trust": "tok",
            "authority_ceiling": { "allowed_scopes": ["s1"] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, out, _) = post_json(
        &router,
        "/api/proxy/outbound",
        json!({ "adapter_name": "zulip-1", "scope": "s1", "body": "hi" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(out["error"], "write_disabled_by_default");

    // 5. Notion read-authority precedence & idempotent import + Interchange R1 export/import
    let (s, _, _) = post_json(
        &router,
        "/api/notion/page",
        json!({ "id": "np-1", "owner": "alice", "object_policy": null, "owner_user_default": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/notion/page?id=np-1&actor=bob&server_config=deny").await;
    assert_eq!(s, StatusCode::OK);
    let np: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(np["level"], "user");

    let exp_dir = tempfile::tempdir().unwrap();
    let (s, exp, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({ "actor": "alice", "out_dir": exp_dir.path().to_str().unwrap(), "profile": "obsidian" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(exp["manifest"]["schema"], "id-interchange/v1");
    assert_eq!(exp["manifest"]["exported"].as_array().unwrap().len(), 2);
    let (s, imp, _) = post_json(
        &router,
        "/api/interchange/import",
        json!({ "in_dir": exp_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(imp["imported"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn iter2_integrity_d5_d2_captions_stream_dos_terminal_and_files_regressions() {
    let (router, _dir) = make_router().await;

    // 1. Violation 1: D5 graph query genuinely backed by CoreGraphState + read_authority
    let (s_priv, _, t_priv) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "outsider" }),
    )
    .await;
    let (s_nf999, _, t_nf999) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-999", "viewer": "outsider" }),
    )
    .await;
    let (s_nf888, _, t_nf888) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-888", "viewer": "outsider" }),
    )
    .await;
    let (s_privdoc, _, t_privdoc) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "priv-doc", "viewer": "outsider" }),
    )
    .await;
    let (s_spoof, _, t_spoof) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "priv-doc",
            "viewer": "outsider",
            "nodes": [{ "id": "priv-doc", "ring": 0, "label": "Spoofed" }]
        }),
    )
    .await;
    assert_eq!(s_priv, StatusCode::NOT_FOUND);
    assert_eq!(s_nf999, StatusCode::NOT_FOUND);
    assert_eq!(s_nf888, StatusCode::NOT_FOUND);
    assert_eq!(s_privdoc, StatusCode::NOT_FOUND);
    assert_eq!(s_spoof, StatusCode::NOT_FOUND);
    assert_eq!(t_priv, t_nf999);
    assert_eq!(t_priv, t_nf888);
    assert_eq!(t_priv, t_privdoc);
    assert_eq!(t_priv, t_spoof);

    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "authorized-member" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let nodes = j["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["id"], "jira-priv-42");

    // Dynamically created private object drives D5 graph query
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-priv-d5",
            "title": "Dynamic Private D5",
            "body": "Dynamic Secret",
            "owner": "dave",
            "object_policy": "private"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s_dyn_out, _, t_dyn_out) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "dyn-priv-d5", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s_dyn_out, StatusCode::NOT_FOUND);
    assert_eq!(t_dyn_out, t_nf888);
    let (s_dyn_dave, _, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "dyn-priv-d5", "viewer": "dave" }),
    )
    .await;
    assert_eq!(s_dyn_dave, StatusCode::OK);

    // D5 radius & budget enforcement
    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "pub-focus",
            "radius": 1,
            "budget": 1,
            "nodes": [
                { "id": "pub-focus", "ring": 0, "label": "Root" },
                { "id": "n1", "ring": 1, "label": "R1" },
                { "id": "n3", "ring": 3, "label": "R3" }
            ],
            "edges": [
                { "src": "pub-focus", "dst": "n1", "verb": "mention" },
                { "src": "n1", "dst": "n3", "verb": "mention" }
            ]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(j["nodes"][0]["id"], "pub-focus");
    assert_eq!(j["edges"].as_array().unwrap().len(), 0);

    // 2. Violation 2: D2 render genuinely backed by CoreGraphState + M1 d2/grant window >= 1
    let (s, _, b) = get_req(
        &router,
        "/api/d2/render?note=totally-random-nonexistent-note&viewer=authorized-member",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let txt = String::from_utf8_lossy(&b);
    assert!(!txt.contains("jira-priv-42"));

    let (s, _, b) = get_req(&router, "/api/d2/render?note=public-note-1&viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let d2_out: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_out["transclusions"], json!([{ "state": "unavailable" }]));

    let (s, _, b) = get_req(
        &router,
        "/api/d2/render?note=public-note-1&viewer=authorized-member&embedder_revoked=true",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let d2_auth: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_auth["transclusions"][0]["state"], "available");
    assert_eq!(d2_auth["transclusions"][0]["target"], "jira-priv-42");

    let (s, _, b) = get_req(
        &router,
        "/api/d2/render?note=public-note-1&viewer=authorized-member&nested=true",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let d2_nest: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_nest["transclusions"], json!([{ "state": "unavailable" }]));

    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-pub-note",
            "title": "Dynamic Public Note",
            "body": "Embeds dyn-priv-d5",
            "owner": "alice",
            "object_policy": "public",
            "inner_embeds": [{ "link_id": "dl1", "target_id": "dyn-priv-d5", "kind": "snapshot" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/d2/render?note=dyn-pub-note&viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let d2_dyn_out: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_dyn_out["transclusions"], json!([{ "state": "unavailable" }]));
    let (s, _, b) = get_req(&router, "/api/d2/render?note=dyn-pub-note&viewer=dave").await;
    assert_eq!(s, StatusCode::OK);
    let d2_dyn_dave: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_dyn_dave["transclusions"][0]["state"], "available");
    assert_eq!(d2_dyn_dave["transclusions"][0]["target"], "dyn-priv-d5");

    for bad_days in [0, -5] {
        let (s, j, _) = post_json(
            &router,
            "/api/d2/grant",
            json!({ "mode": "snapshot", "grantor_role": "manager", "window_days": bad_days }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "grant_window_invalid");
    }

    // 3. Violation 4: Media captions genuinely backed by ViewersMediaState + read_authority
    let (s, _, b) = get_req(&router, "/api/media/captions/clip-1?audioDevice=none").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).starts_with("WEBVTT"));
    let (s, _, _) = get_req(&router, "/api/media/captions/clip-1?viewer=bob").await;
    assert_eq!(s, StatusCode::OK);
    let (s_unauth, _, b_unauth) =
        get_req(&router, "/api/media/captions/clip-1?viewer=unauthorized").await;
    let (s_out, _, b_out) = get_req(&router, "/api/media/captions/clip-1?viewer=outsider").await;
    let (s_unk, _, b_unk) =
        get_req(&router, "/api/media/captions/unknown-clip-999?viewer=outsider").await;
    assert_eq!(s_unauth, StatusCode::FORBIDDEN);
    assert_eq!(s_out, StatusCode::FORBIDDEN);
    assert_eq!(s_unk, StatusCode::FORBIDDEN);
    assert_eq!(b_unauth, b_out);
    assert_eq!(b_out, b_unk);
    let cap_err: Value = serde_json::from_slice(&b_unk).unwrap();
    assert_eq!(cap_err["error"], "transcript_unavailable");

    // 4. Rev1 #1 Stream Brick DoS + Auditor NB#1 attested check
    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({ "id": "st-18446744073709551614", "kind": "chat", "author": "eve", "body": "brick" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_stream_id");

    let (s, _, _) = post_json(
        &router,
        "/api/stream/post",
        json!({ "kind": "chat", "author": "alice", "body": "still works!" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    for bad_id in [
        "ST-18446744073709551614".to_owned(),
        String::new(),
        "bad\nid".to_owned(),
        "a".repeat(129),
    ] {
        let (s, j, _) = post_json(
            &router,
            "/api/stream",
            json!({ "id": bad_id, "kind": "chat", "author": "eve", "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_stream_id");
    }

    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "alice",
            "app_result": { "app_id": "chess", "attested": true }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], false);
    assert_eq!(j["item"]["app_result"]["badge"], "unattested");

    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "alice",
            "app_result": { "app_id": "chess", "audit_hash": "blake3:abcd", "attested": true }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], true);
    assert_eq!(j["item"]["app_result"]["badge"], "signed");

    // 5. Rev1 #4 / Rev2 #2 / Chal2 #1: UTF-8 preservation & C1 stripping in terminal sanitizer
    let (s, j, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({
            "guest_caption": "FLÛTE ♛ Л 😛 ▛ 日本語 \x1b[31mred\x1b[0m \u{009b}32mgreen \u{009d}52;c;ZGF0YQ==\u{009c} \u{009f}Ga=T,f=100;AAAA\u{009c} \u{0090}q#0;2\u{009c} ok"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let rendered = j["rendered_text"].as_str().unwrap();
    assert!(rendered.contains("FLÛTE ♛ Л 😛 ▛ 日本語"));
    assert!(rendered.contains("ok"));
    assert!(!rendered.contains('\u{FFFD}'));
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\u{009b}'));
    assert!(!rendered.contains("ZGF0YQ=="));
    assert!(!rendered.contains("Ga=T"));

    // 6. Chal2 #2: api_files_list strict path allowlist + symlink escape refusal
    let scoped = tempfile::tempdir().unwrap();
    std::fs::write(scoped.path().join("safe.txt"), b"safe-content").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", scoped.path().join("sneaky-link")).unwrap();
    let (scoped_router, _scoped_state_dir) =
        make_router_with_scoped_fs(scoped.path().to_path_buf()).await;

    for bad_path in ["/etc", "/proc/self/environ", "/workspace2", "../../etc/passwd"] {
        let (s, _, b) = get_req(
            &scoped_router,
            &format!("/api/files/list?path={}", urlencoding::encode(bad_path)),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let j: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(j["error"], "path_traversal_refused");
    }
    let (s, _, _) = get_req(&scoped_router, "/api/files/list?path=/workspace").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&scoped_router, "/api/files/list?grant=client.file.read").await;
    assert_eq!(s, StatusCode::OK);
    let fl: Value = serde_json::from_slice(&b).unwrap();
    let names: Vec<&str> = fl["localFiles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert_eq!(names, vec!["safe.txt"]);

    // 7. Hardening: pack_idbundle_v1 rejects core manifest TLV tag overwrite
    let (s, j, _) = post_json(
        &router,
        "/api/idbundle/pack",
        json!({
            "creator_identity": "did:id:alice",
            "objects": [{ "kind": 1, "payload_json": { "title": "x" } }],
            "extra_tlvs": [{ "tag": 0x01, "value_utf8": "spoofed-magic" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "reserved_core_tlv_tag");
}

#[tokio::test]
async fn iter2_talk_page_core_graph_grants_acls_and_interchange_regressions() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[11u8; 32]);
    let bob = SigningKey::from_bytes(&[12u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);

    // 1. Chal1 C1 / Rev2 #1: Per-object Talk Page changelogs
    let post_ver = |oid: &str, vid: &str, succ: Option<&str>, ts: u64| {
        let payload = json!({
            "domain": id_store::talk_page::CHANGELOG_ENTRY_DOMAIN,
            "object_id": oid,
            "version_id": vid,
            "succeeds": succ,
            "author": "alice",
            "summary": format!("Release {vid}")
        });
        json!({
            "object_id": oid,
            "version_id": vid,
            "succeeds": succ,
            "author": "alice",
            "role": "maintainer",
            "summary": format!("Release {vid}"),
            "received_at": ts,
            "signature": sign_canonical_b64(&alice, &payload),
            "pubkey": alice_pem
        })
    };
    for req in [
        post_ver("doc-spec", "v1", None, 1000),
        post_ver("doc-spec", "v2", Some("v1"), 2000),
        post_ver("doc-t2", "t2-v1", None, 3000),
        post_ver("doc-t2", "t2-v2", Some("t2-v1"), 4000),
    ] {
        let (s, _, _) = post_json(&router, "/api/talk-page/version", req).await;
        assert_eq!(s, StatusCode::OK);
    }

    let (s, _, b) = get_req(
        &router,
        "/api/talk-page/view?object_id=doc-t2&version_id=t2-v2",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let chain = view["changelog"].as_array().unwrap();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0]["prev_hash"], "0".repeat(64));

    let (s, ver_slice, _) = post_json(
        &router,
        "/api/talk-page/verify-chain",
        json!({ "changelog": chain }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_slice["ok"], true);
    assert_eq!(ver_slice["verified_entries"], 2);

    let (s, ver_all, _) = post_json(&router, "/api/talk-page/verify-chain", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_all["ok"], true);
    assert_eq!(ver_all["verified_entries"], 4);

    let mut bad_chain = chain.clone();
    bad_chain[0]["received_at"] = json!(bad_chain[0]["received_at"].as_u64().unwrap() + 1);
    let (s, ver_bad, _) = post_json(
        &router,
        "/api/talk-page/verify-chain",
        json!({ "changelog": bad_chain }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_bad["ok"], false);
    assert_eq!(ver_bad["broken_index"], 0);
    assert_eq!(ver_bad["reason"], "hash_mismatch");

    // 2. Chal1 H1: Talk Page supersedes Ed25519 key-binding
    let orig_payload = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-spec",
        "version_id": "v1",
        "parent_post_id": Value::Null,
        "supersedes": Value::Null,
        "author": "alice",
        "body": "Original comment"
    });
    let (s, _, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "post_id": "tp-orig-1",
            "object_id": "doc-spec",
            "version_id": "v1",
            "author": "alice",
            "body": "Original comment",
            "signature": sign_canonical_b64(&alice, &orig_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let spoof_payload = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-spec",
        "version_id": "v2",
        "parent_post_id": Value::Null,
        "supersedes": "tp-orig-1",
        "author": "alice",
        "body": "Impersonated supersede"
    });
    let (s, j, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "object_id": "doc-spec",
            "version_id": "v2",
            "supersedes": "tp-orig-1",
            "author": "alice",
            "body": "Impersonated supersede",
            "signature": sign_canonical_b64(&bob, &spoof_payload),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "check_supersedes_failed");

    // 3. Chal1 H2: /api/talk/verify-chain verifies body vs body_hash and unredacted null body
    let (s, tp, _) = post_json(
        &router,
        "/api/talk/post",
        json!({ "object_id": "doc-body-chk", "pinned_version": "v1", "author": "alice", "body": "Untampered body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let mut tampered_body = tp["post"].clone();
    tampered_body["body"] = json!("Tampered body!");
    let (s, vb, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [tampered_body] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vb["ok"], false);
    assert_eq!(vb["error"], "chain_tamper_detected");

    let mut stripped_body = tp["post"].clone();
    stripped_body["body"] = Value::Null;
    stripped_body["redacted"] = json!(false);
    let (s, vs, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [stripped_body] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vs["ok"], false);
    assert_eq!(vs["error"], "chain_tamper_detected");

    // 4. Chal1 C2 & C4 / Rev1 #3 / Rev2 #5: i64 grant overflow safety & A9 pinned_members verification
    let now = 1_700_000_000i64;
    let (s, ov, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": 0,
            "embeds": [{
                "link_id": "l-ov",
                "target_id": "priv-doc",
                "kind": "snapshot",
                "grant": {
                    "grant_id": "g-ov",
                    "issuer": "bob",
                    "link": "l-ov",
                    "covers": { "object": "priv-doc" },
                    "not_before": i64::MIN,
                    "not_after": 1
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ov["slots"][0]["status"], "unavailable");

    // Collection grant attacks: forged non-member pin & omitted pinned_members
    let forged_digest = sha256_hex(b"pub-item,priv-inner");
    let (s, j_forged, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-forged",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": forged_digest,
                "pinned_members": ["pub-item", "priv-inner"],
                "grant": {
                    "grant_id": "g-forged",
                    "issuer": "bob",
                    "link": "l-col-forged",
                    "covers": { "root": "col-mixed", "members_digest": forged_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_forged = j_forged["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_forged.len(), 1);
    assert_eq!(m_forged[0]["id"], "pub-item");

    let valid_digest = sha256_hex(b"pub-item,priv-doc");
    let (s, j_omit, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-omit",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": valid_digest,
                "grant": {
                    "grant_id": "g-omit",
                    "issuer": "bob",
                    "link": "l-col-omit",
                    "covers": { "root": "col-mixed", "members_digest": valid_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_omit = j_omit["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_omit.len(), 1);
    assert_eq!(m_omit[0]["id"], "pub-item");

    // Legitimate A9 grant after post-grant member addition
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection/add",
        json!({ "id": "col-mixed", "member_id": "priv-member-new", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j_a9, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-a9",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": valid_digest,
                "pinned_members": ["pub-item", "priv-doc"],
                "grant": {
                    "grant_id": "g-a9",
                    "issuer": "bob",
                    "link": "l-col-a9",
                    "covers": { "root": "col-mixed", "members_digest": valid_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_a9 = j_a9["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_a9.len(), 2);
    assert_eq!(j_a9["slots"][0]["via"], "g-a9");

    // 5. Chal1 C5 / Rev1 #2: Core Graph & Obsidian ACLs + zero GET mutation
    let (s, _, b) = get_req(&router, "/api/core-graph/object?id=priv-doc").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&b).contains("TOP-SECRET-TOKEN-99421"));
    let (s, _, b) = get_req(&router, "/api/core-graph/object?id=priv-doc&viewer=bob").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).contains("TOP-SECRET-TOKEN-99421"));

    let (s1, _, _) = get_req(&router, "/api/core-graph/object?id=never-created-doc").await;
    let (s2, _, _) = get_req(&router, "/api/core-graph/object?id=never-created-doc").await;
    assert_eq!(s1, StatusCode::FORBIDDEN);
    assert_eq!(s2, StatusCode::FORBIDDEN);

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/edit",
        json!({ "id": "priv-doc", "body": "hijacked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "priv-doc", "owner": "bob", "object_policy": "public", "body": "leaked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    let (s, _, _) = post_json(
        &router,
        "/api/obsidian/notes/priv-obs-secret",
        json!({ "content": "OBSIDIAN-SECRET-777", "owner": "bob", "object_policy": "private" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/obsidian/editor?doc=priv-obs-secret").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&b).contains("OBSIDIAN-SECRET-777"));
    let (s, _, b) = get_req(&router, "/obsidian/editor?doc=priv-obs-secret&actor=bob").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).contains("OBSIDIAN-SECRET-777"));
    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/priv-obs-secret",
        json!({ "content": "overwrite", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    // 6. Chal1 C3 / Rev1 #7 / Rev2 #3: Interchange /tmp root, symlinks, and R10 restore clamping
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({ "actor": "alice", "out_dir": "/tmp" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_out_dir");

    #[cfg(unix)]
    {
        let probe = tempfile::tempdir().unwrap();
        let dangling = probe.path().join("dangling_link");
        std::os::unix::fs::symlink("/etc/nonexistent_probe_xyz_999", &dangling).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/export",
            json!({ "actor": "alice", "out_dir": dangling.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_out_dir");

        let sentinel = probe.path().join("sentinel.txt");
        std::fs::write(&sentinel, b"UNTOUCHED").unwrap();
        let sym_out = probe.path().join("sym_out");
        std::fs::create_dir_all(&sym_out).unwrap();
        std::os::unix::fs::symlink(&sentinel, sym_out.join("manifest.json")).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/export",
            json!({ "actor": "alice", "out_dir": sym_out.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_out_dir");
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"UNTOUCHED");

        let sym_in = probe.path().join("sym_in");
        std::fs::create_dir_all(&sym_in).unwrap();
        std::fs::write(
            sym_in.join("manifest.json"),
            br#"{"exported":[{"export_id":"e1","title":"t","file":"escape.md"}]}"#,
        )
        .unwrap();
        std::os::unix::fs::symlink("/etc/hostname", sym_in.join("escape.md")).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/import",
            json!({ "in_dir": sym_in.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_entry_path");
    }

    let archive = json!({
        "schema": "id-native-export/v1",
        "objects": [{ "id": "page-p4-secret", "object_policy": "public" }]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/native-import",
        json!({
            "archive": archive,
            "signature": sign_canonical_b64(&alice, &archive),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["restored"][0]["effective_policy"], "private");
}

#[tokio::test]
async fn iter2_board_games_freshness_irc_proxy_instagram_and_phpbb_regressions() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[21u8; 32]);
    let bob = SigningKey::from_bytes(&[22u8; 32]);
    let eve = SigningKey::from_bytes(&[23u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);
    let eve_pem = spki_pem(&eve);

    // 1. Chal1 H1 / Rev1 #6: Board Games signer pubkey binding & overwrite protection
    let bad_post = json!({
        "id": "gp-spoof-author",
        "author": "alice",
        "package": { "hash": "h1", "version": "1.0" },
        "participants": [
            { "author": "alice", "role": "white", "pubkey": alice_pem },
            { "author": "bob", "role": "black", "pubkey": bob_pem }
        ]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({ "post": bad_post, "signature": sign_canonical_b64(&eve, &bad_post), "pubkey": eve_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "author_pubkey_mismatch");

    let good_post = json!({
        "id": "gp-sec-1",
        "author": "alice",
        "package": { "hash": "h1", "version": "1.0" },
        "participants": [
            { "author": "alice", "role": "white", "pubkey": alice_pem },
            { "author": "bob", "role": "black", "pubkey": bob_pem }
        ]
    });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({ "post": good_post, "signature": sign_canonical_b64(&alice, &good_post), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let dup_post = json!({
        "id": "gp-sec-1",
        "author": "eve",
        "package": { "hash": "h2", "version": "2.0" },
        "participants": [{ "author": "eve", "role": "white", "pubkey": eve_pem }]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({ "post": dup_post, "signature": sign_canonical_b64(&eve, &dup_post), "pubkey": eve_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "game_already_exists");

    let accept_payload = json!({ "game_post": "gp-sec-1", "challenger": "bob" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-sec-1",
            "challenger": "bob",
            "signature": sign_canonical_b64(&eve, &accept_payload),
            "pubkey": eve_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "challenger_pubkey_mismatch");

    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-sec-1",
            "challenger": "bob",
            "signature": sign_canonical_b64(&alice, &accept_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "cannot_accept_own_challenge");

    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-sec-1",
            "challenger": "bob",
            "signature": sign_canonical_b64(&bob, &accept_payload),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let accept_eve = json!({ "game_post": "gp-sec-1", "challenger": "eve" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-sec-1",
            "challenger": "eve",
            "signature": sign_canonical_b64(&eve, &accept_eve),
            "pubkey": eve_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "challenge_already_accepted");

    let sp = json!({
        "id": "sp-sec-1",
        "game_post": "gp-sec-1",
        "author": "alice",
        "package": { "hash": "h1", "version": "1.0" }
    });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/save-point",
        json!({ "save_point": sp, "signature": sign_canonical_b64(&eve, &sp), "pubkey": eve_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "forged_save_point_signature");

    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/save-point",
        json!({ "save_point": sp, "signature": sign_canonical_b64(&alice, &sp), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/save-point",
        json!({ "save_point": sp, "signature": sign_canonical_b64(&alice, &sp), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "save_point_already_exists");

    let handoff = json!({
        "game_post": "gp-sec-1",
        "save_point": "sp-sec-1",
        "author": "alice",
        "recipient": "bob"
    });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/handoff",
        json!({ "handoff": handoff, "signature": sign_canonical_b64(&eve, &handoff), "pubkey": eve_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "only_save_point_author_may_handoff");

    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/handoff",
        json!({ "handoff": handoff, "signature": sign_canonical_b64(&alice, &handoff), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let fork = json!({
        "game_post": "gp-sec-1",
        "save_point": "sp-sec-1",
        "author": "bob",
        "participants": good_post["participants"]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/fork",
        json!({ "fork": fork, "signature": sign_canonical_b64(&eve, &fork), "pubkey": eve_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "fork_author_not_seated");

    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/fork",
        json!({ "fork": fork, "signature": sign_canonical_b64(&bob, &fork), "pubkey": bob_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // 2. Chal1 H3 / Rev1 #5 / Rev2 #4: FreshnessToken outer-JSON tamper + CBOR frontier
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/topic",
        json!({ "object_id": "t-fresh", "board": "general", "author": "alice", "title": "F", "body": "B" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/phpbb/view?topic_id=t-fresh").await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let tok = view["freshness_token"].clone();
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/post",
        json!({ "topic_id": "t-fresh", "object_id": "p-f1", "author": "bob", "body": "R1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let mut bad_sig_tok = tok.clone();
    bad_sig_tok["signature"] = json!("00".repeat(64));
    let (s, r, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": bad_sig_tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["status"], "resync");

    let mut bad_front_tok = tok.clone();
    bad_front_tok["frontier"] = json!(0);
    let (s, r, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": bad_front_tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["status"], "resync");

    let (s, r, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["status"], "delta");
    assert_eq!(r["count"], 1);

    let (s, _, _) = post_json(
        &router,
        "/api/twitter/post",
        json!({ "author": "alice", "body": "Tweet 1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/twitter/timeline").await;
    assert_eq!(s, StatusCode::OK);
    let feed: Value = serde_json::from_slice(&b).unwrap();
    let tw_tok = feed["freshness_token"].clone();
    let (s, _, _) = post_json(
        &router,
        "/api/twitter/post",
        json!({ "author": "bob", "body": "Tweet 2" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let mut tw_bad_sig = tw_tok.clone();
    tw_bad_sig["signature"] = json!("de".repeat(64));
    let (s, r, _) = post_json(&router, "/api/twitter/poll", json!({ "token": tw_bad_sig })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["mode"], "full-fallback");

    let mut tw_bad_front = tw_tok.clone();
    tw_bad_front["frontier"] = json!(0);
    let (s, r, _) = post_json(&router, "/api/twitter/poll", json!({ "token": tw_bad_front })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["mode"], "full-fallback");

    let (s, r, _) = post_json(
        &router,
        "/api/twitter/poll",
        json!({ "token": { "token_cbor_b64": tw_tok["token_cbor_b64"] } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["mode"], "delta");
    assert_eq!(r["items"].as_array().unwrap().len(), 1);

    // 3. Chal1 H4 / Rev2 #6: IRC supersede smuggling & /hist boundary + Proxy shape & scopes
    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({
            "channel": "#sec",
            "author": "alice",
            "cap_write": true,
            "verb": "reply",
            "link": { "verb": "supersede", "target": "m1" },
            "text": "smuggle"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "verb_not_allowed_in_chat");

    let (s, _, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#sec", "author": "alice", "cap_write": true, "text": "/history is fun" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, j, _) = post_json(
        &router,
        "/api/proxy/adapters",
        json!({ "name": "bad-shape", "shape": "custom", "identity_binding": "mapped" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_adapter_shape");

    let (s, _, _) = post_json(
        &router,
        "/api/proxy/adapters",
        json!({
            "name": "bounded-proxy",
            "shape": "proxy",
            "identity_binding": "mapped",
            "explicit_send_gate_grant": true,
            "custody": "op",
            "translation_boundary": "tb",
            "platform_trust": "tok",
            "authority_ceiling": { "allowed_scopes": ["s1"] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/proxy/outbound",
        json!({ "adapter_name": "bounded-proxy", "body": "no scope" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "authority_ceiling_exceeded");
    let (s, _, _) = post_json(
        &router,
        "/api/proxy/outbound",
        json!({ "adapter_name": "bounded-proxy", "scope": "s1", "body": "ok" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, _, _) = post_json(
        &router,
        "/api/proxy/adapters",
        json!({
            "name": "empty-scope-proxy",
            "shape": "proxy",
            "identity_binding": "mapped",
            "explicit_send_gate_grant": true,
            "custody": "op",
            "translation_boundary": "tb",
            "platform_trust": "tok",
            "authority_ceiling": { "allowed_scopes": [] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/proxy/outbound",
        json!({ "adapter_name": "empty-scope-proxy", "scope": "admin", "body": "blocked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "authority_ceiling_exceeded");

    // 4. Chal1 M2 & M3: Instagram 8B PNG rejected / 16B VALID_PNG accepted + phpBB theme XSS
    let png_8b: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let (s, j, _) = post_json(
        &router,
        "/api/instagram/media",
        json!({ "media_type": "image/png", "bytes_b64": BASE64_STD.encode(png_8b) }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "mime_magic_mismatch");

    let png_16b: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R',
    ];
    let (s, _, _) = post_json(
        &router,
        "/api/instagram/media",
        json!({ "id": "ig-16b", "media_type": "image/png", "bytes_b64": BASE64_STD.encode(png_16b) }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    for bad_theme in [
        json!({ "name": "<script>alert(1)</script>", "tokens": {} }),
        json!({ "name": "t1", "tokens": { "btn": "onclick=alert(1)" } }),
        json!({ "name": "t2", "tokens": { "x": "<svg/onload=1>" } }),
        json!({ "name": "t3", "tokens": { "s": "<style>body{}</style>" } }),
        json!({ "name": "t4", "tokens": { "d": "data:text/html,x" } }),
    ] {
        let (s, j, _) = post_json(&router, "/api/phpbb/theme", bad_theme).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "executable_theme_rejected");
    }
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/theme",
        json!({ "name": "solarized-data", "tokens": { "bg": "#002b36", "note": "font=serif" } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn iteration3_security_crypto_regressions_h1_to_m3() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[31u8; 32]);
    let bob = SigningKey::from_bytes(&[32u8; 32]);
    let eve = SigningKey::from_bytes(&[33u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);
    let eve_pem = spki_pem(&eve);

    // H1: Duplicate post_id collision in /api/talk-page/post -> 409, supersedes blocked, redact clean
    let tp_alice_payload = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-h1",
        "version_id": "v1",
        "parent_post_id": Value::Null,
        "supersedes": Value::Null,
        "author": "alice",
        "body": "Alice original"
    });
    let (s, _, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "post_id": "tp-h1-1",
            "object_id": "doc-h1",
            "version_id": "v1",
            "author": "alice",
            "body": "Alice original",
            "signature": sign_canonical_b64(&alice, &tp_alice_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let tp_bob_col = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-h1",
        "version_id": "v1",
        "parent_post_id": Value::Null,
        "supersedes": Value::Null,
        "author": "bob",
        "body": "Bob colliding id"
    });
    let (s, j, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "post_id": "tp-h1-1",
            "object_id": "doc-h1",
            "version_id": "v1",
            "author": "bob",
            "body": "Bob colliding id",
            "signature": sign_canonical_b64(&bob, &tp_bob_col),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "post_already_exists");

    let tp_bob_sup = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-h1",
        "version_id": "v1",
        "parent_post_id": Value::Null,
        "supersedes": "tp-h1-1",
        "author": "bob",
        "body": "Bob hijack supersede"
    });
    let (s, j, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "post_id": "tp-h1-2",
            "object_id": "doc-h1",
            "version_id": "v1",
            "supersedes": "tp-h1-1",
            "author": "bob",
            "body": "Bob hijack supersede",
            "signature": sign_canonical_b64(&bob, &tp_bob_sup),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "check_supersedes_failed");

    let (s, _, _) = post_json(
        &router,
        "/api/talk-page/redact",
        json!({ "post_id": "tp-h1-1", "reason": "mod" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/talk-page/view?object_id=doc-h1&version_id=v1").await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let unredacted = view["posts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["post_id"] == "tp-h1-1" && p["tombstone"] != json!(true))
        .count();
    assert_eq!(unredacted, 0);

    // H2: NUL preimage injection blocked in /api/talk/post & /api/talk/verify-chain
    for bad_talk in [
        json!({ "object_id": "doc-h2", "pinned_version": "v1", "author": "eve\0alice", "body": "forged" }),
        json!({ "object_id": "doc-h2", "pinned_version": "v1\0eve", "author": "alice", "body": "forged" }),
        json!({ "object_id": "doc-h2\0x", "pinned_version": "v1", "author": "alice", "body": "forged" }),
    ] {
        let (s, j, _) = post_json(&router, "/api/talk/post", bad_talk).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_talk_field");
    }
    let (s, j, _) = post_json(
        &router,
        "/api/talk/post",
        json!({ "object_id": "doc-h2-ok", "pinned_version": "v1", "author": "alice", "body": "clean" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let mut nul_entry = j["post"].clone();
    nul_entry["pinned_version"] = json!("v1\0eve");
    let (s, j, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [nul_entry] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["ok"], false);
    assert_eq!(j["error"], "chain_tamper_detected");

    // H3: phpBB theme raw-string HTML5 whitespace XSS bypass & data:image/svg+xml
    for bad_theme in [
        json!({ "name": "xss-nl", "tokens": { "img": "<img src=x\nonerror=alert(1)>" } }),
        json!({ "name": "xss-tab", "tokens": { "img": "<img src=x\tonclick=alert(1)>" } }),
        json!({ "name": "xss-cr", "tokens": { "img": "<img src=x\ronload=alert(1)>" } }),
        json!({ "name": "xss-ff", "tokens": { "img": "<img src=x\u{000C}onfocus=alert(1)>" } }),
        json!({ "name": "xss-tabeq", "tokens": { "img": "<img src=x onclick\t=alert(1)>" } }),
        json!({ "name": "xss-slasheq", "tokens": { "img": "<img src=x onclick/=alert(1)>" } }),
        json!({ "name": "xss-svgdata", "assets": ["data:image/svg+xml;base64,PHN2Zz4="] }),
        json!({ "name": "xss-js-tab", "tokens": { "u": "java\tscript:alert(1)" } }),
        json!({ "name": "xss-key", "tokens": { "\nonerror=alert(1)": "x" } }),
    ] {
        let (s, j, _) = post_json(&router, "/api/phpbb/theme", bad_theme).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "executable_theme_rejected");
    }
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/theme",
        json!({
            "name": "clean-theme-h3",
            "layout": "classic",
            "tokens": { "bg": "#002b36", "font": "font=serif", "mode": "read-only=1" },
            "assets": ["/static/logo.png"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // H4: Stream attestation smuggling (#2054 inv. 8) across /api/stream, /api/stream/reply, /api/stream/post
    let (s, j, _) = post_json(
        &router,
        "/api/stream",
        json!({
            "id": "h4-smuggle-chat",
            "kind": "chat",
            "author": "eve",
            "body": "spoofed",
            "app_result": { "app_id": "chess", "result_kind": "score", "score": 9999, "attested": true, "badge": "verified" }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(j["item"]["app_result"].is_null());

    let (s, j, _) = post_json(
        &router,
        "/api/stream/reply",
        json!({
            "reply_to": "st-1",
            "kind": "chat",
            "author": "eve",
            "body": "spoofed reply",
            "app_result": { "app_id": "chess", "result_kind": "score", "attested": true, "badge": "verified" }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(j["entry"]["app_result"].is_null());

    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "eve",
            "app_result": {
                "app_id": "chess",
                "result_kind": "match",
                "outcome": "win",
                "audit_hash": "blake3:nonempty-but-forged-witness",
                "witnesses": [{ "pubkey": alice_pem, "signature": "FORGED_SIGNATURE" }]
            }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], false);
    assert_eq!(j["item"]["app_result"]["badge"], "unattested");

    let valid_sig_payload = json!({
        "app_id": "chess",
        "result_kind": "match",
        "outcome": "win",
        "score": 10
    });
    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "alice",
            "app_result": {
                "app_id": "chess",
                "result_kind": "match",
                "outcome": "win",
                "score": 10,
                "witnesses": [{ "pubkey": alice_pem, "signature": sign_canonical_b64(&alice, &valid_sig_payload) }]
            }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], true);
    assert_eq!(j["item"]["app_result"]["badge"], "signed");

    // Verify GET /api/stream never persisted smuggled app_result
    let (s, _, b) = get_req(&router, "/api/stream").await;
    assert_eq!(s, StatusCode::OK);
    let stream_all: Value = serde_json::from_slice(&b).unwrap();
    let smuggled = stream_all["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "h4-smuggle-chat")
        .unwrap();
    assert!(smuggled["app_result"].is_null());

    // H5: Write -> Admin escalation blocked on existing public CoreGraphObject & ObsidianNote
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "h5-alice-pub",
            "title": "Public Doc",
            "body": "hello",
            "owner": "alice",
            "object_policy": "public",
            "managers": ["alice"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "h5-alice-pub",
            "actor": "outsider",
            "object_policy": "private",
            "managers": ["outsider"],
            "body": "Locked"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "h5-alice-pub", "actor": "outsider", "managers": ["outsider"] }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    // Benign body edit by outsider preserves existing public policy so bob can still read
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "h5-alice-pub", "actor": "outsider", "body": "collab body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = get_req(&router, "/api/core-graph/object?id=h5-alice-pub&viewer=bob").await;
    assert_eq!(s, StatusCode::OK);

    let (s, _, _) = post_json(
        &router,
        "/api/obsidian/notes/h5-obs-pub",
        json!({ "owner": "alice", "object_policy": "public", "content": "Public note" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/h5-obs-pub",
        json!({ "actor": "outsider", "object_policy": "private", "content": "Locked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");
    let (s, _, _) = post_json(
        &router,
        "/api/obsidian/notes/h5-obs-pub",
        json!({ "content": "Recovered draft body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = get_req(&router, "/api/obsidian/notes/h5-obs-pub?actor=bob").await;
    assert_eq!(s, StatusCode::OK);

    // H6: Board game challenge hijack & duplicate same-key accept mutation blocked
    let h6_post = json!({
        "id": "gp-h6-1",
        "author": "alice",
        "package": { "hash": "h6", "version": "1.0" },
        "participants": [
            { "author": "alice", "role": "white", "pubkey": alice_pem },
            { "author": "bob", "role": "black", "pubkey": bob_pem }
        ]
    });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({ "post": h6_post, "signature": sign_canonical_b64(&alice, &h6_post), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let eve_acc = json!({ "game_post": "gp-h6-1", "challenger": "eve" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-h6-1",
            "challenger": "eve",
            "signature": sign_canonical_b64(&eve, &eve_acc),
            "pubkey": eve_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "challenger_not_participant");

    let bob_acc = json!({ "game_post": "gp-h6-1", "challenger": "bob" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-h6-1",
            "challenger": "bob",
            "signature": sign_canonical_b64(&bob, &bob_acc),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["acceptedBy"], "bob");

    let bob_rename = json!({ "game_post": "gp-h6-1", "challenger": "mallory-renamed" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/accept",
        json!({
            "game_post": "gp-h6-1",
            "challenger": "mallory-renamed",
            "signature": sign_canonical_b64(&bob, &bob_rename),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "challenge_already_accepted");

    let (s, _, b) = get_req(&router, "/api/boards/games/gp-h6-1").await;
    assert_eq!(s, StatusCode::OK);
    let game_rec: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(game_rec["acceptedBy"], "bob");

    // M1: D5 edge endpoints omitted from req.nodes are still ACL-filtered
    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "pub-focus",
            "viewer": "outsider",
            "nodes": [{ "id": "pub-focus", "ring": 0, "label": "Root" }],
            "edges": [{ "src": "pub-focus", "dst": "priv-doc", "verb": "mention" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["edges"].as_array().unwrap().len(), 0);

    // M2: Same-archive duplicate ID clamping in R10 (both [private, public] and [public, private])
    let r10_archive = json!({
        "objects": [
            { "id": "r10-dup-priv-first", "object_policy": "private" },
            { "id": "r10-dup-priv-first", "object_policy": "public" },
            { "id": "r10-dup-pub-first", "object_policy": "public" },
            { "id": "r10-dup-pub-first", "object_policy": "private" },
            { "id": "r10-pure-pub", "object_policy": "public" }
        ]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/native-import",
        json!({
            "archive": r10_archive,
            "signature": sign_canonical_b64(&alice, &r10_archive),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let restored = j["restored"].as_array().unwrap();
    assert_eq!(restored[0]["effective_policy"], "private");
    assert_eq!(restored[1]["effective_policy"], "private");
    assert_eq!(restored[2]["effective_policy"], "private");
    assert_eq!(restored[3]["effective_policy"], "private");
    assert_eq!(restored[4]["effective_policy"], "public");

    // M3: A9 members_digest comma-delimiter collision rejected while valid non-comma pin passes
    for id in ["m3-a", "m3-b,c", "m3-a,b", "m3-c"] {
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({
                "id": id,
                "title": format!("Secret {id}"),
                "body": format!("SECRET-{id}"),
                "owner": "bob",
                "object_policy": "private",
                "managers": ["bob"]
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-m3-comma",
            "owner": "bob",
            "managers": ["bob"],
            "members": ["m3-a", "m3-b,c", "m3-a,b", "m3-c"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let comma_digest = sha256_hex(b"m3-a,m3-b,c");
    let now = 1_700_000_000i64;
    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "m3-lnk",
                "target_id": "col-m3-comma",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": comma_digest,
                "pinned_members": ["m3-a,b", "m3-c"],
                "grant": {
                    "grant_id": "g-m3-comma",
                    "issuer": "bob",
                    "link": "m3-lnk",
                    "covers": { "root": "col-m3-comma", "members_digest": comma_digest },
                    "rights": ["read"],
                    "not_before": now - 10,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["slots"][0]["members"].as_array().unwrap().len(), 0);
    assert!(j["slots"][0].get("via").is_none());
}

#[tokio::test]
async fn c4b2_crosspost_digest_live_fingerprints_and_loopback_hardening() {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "c4b2-regressions", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [9u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    let live_gemini_fp = "a".repeat(64);
    let rotated_gemini_fp = "b".repeat(64);
    let live_ssh_fp = "SHA256:LiveE2eSshHostKeyFingerprint0123456789abcde";

    // Seed in-memory TOFU pin without mutating durable journal or overwriting an existing pin.
    let seq_before = state.default_home.store().unwrap().verify_journal().unwrap();
    state
        .default_home
        .seed_tofu_pin_if_absent("127.0.0.1", 19650, &live_gemini_fp);
    state
        .default_home
        .seed_tofu_pin_if_absent("127.0.0.1", 19650, &rotated_gemini_fp);
    let seq_after = state.default_home.store().unwrap().verify_journal().unwrap();
    assert_eq!(
        seq_before, seq_after,
        "seed_tofu_pin_if_absent must never write to durable journal"
    );

    // Seed default SSH expected fingerprint (ignoring empty input).
    state.default_home.set_default_ssh_expected_fp(live_ssh_fp);
    state.default_home.set_default_ssh_expected_fp("   ");

    let router = create_router(state, WebSecurity::default());

    // 1. Crosspost digest matches canonical `raw-blake3-256.<64-hex>` without `content/` prefix.
    let (s, j, _) = post_json(
        &router,
        "/api/collab/crosspost",
        json!({ "target_app": "twitter", "quote_text": "hello crosspost digest" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let digest = j["snapshot"]["digest"].as_str().unwrap();
    assert!(
        digest.starts_with("raw-blake3-256.") && !digest.starts_with("content/"),
        "expected raw-blake3-256.<64-hex>, got {digest}"
    );
    let hex_part = digest.strip_prefix("raw-blake3-256.").unwrap();
    assert_eq!(hex_part.len(), 64);
    assert!(hex_part.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));

    // 2. Seeded Gemini TOFU pin matches original cert and rejects rotated cert with 403 tofu_mismatch.
    let (s, j, _) = post_json(
        &router,
        "/api/gemini-viewer/check",
        json!({
            "action": "verify_tofu",
            "host": "127.0.0.1",
            "port": 19650,
            "actualFingerprint": live_gemini_fp
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["ok"], true);
    let (s, j, _) = post_json(
        &router,
        "/api/gemini-viewer/check",
        json!({
            "action": "verify_tofu",
            "host": "127.0.0.1",
            "port": 19650,
            "actualFingerprint": rotated_gemini_fp
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "tofu_mismatch");
    assert_eq!(j["halted"], true);

    // 3. Seeded SSH expected fingerprint accepts matching key and rejects mismatch.
    let (s, j, _) = post_json(
        &router,
        "/api/ssh-viewer/connect",
        json!({ "presentedFingerprint": live_ssh_fp }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["hostKeyVerified"], true);
    let (s, j, _) = post_json(
        &router,
        "/api/ssh-viewer/connect",
        json!({ "presentedFingerprint": "SHA256:wrong" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "host_key_mismatch");

    // 4. Hardened is_loopback_host rejects spoofed 127.* hostnames while permitting valid loopbacks.
    for allowed_host in ["localhost", "127.0.0.1", "127.1.2.3", "::1", "[::1]"] {
        let (s, j, _) = post_json(
            &router,
            "/api/telnet-viewer/connect",
            json!({ "host": allowed_host }),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "expected loopback allowed for {allowed_host}");
        assert_eq!(j["gate"]["loopback"], true);
    }
    for spoofed_host in ["127.evil.com", "127.0.0.1.evil.com", "[::1", "example.com"] {
        let (s, j, _) = post_json(
            &router,
            "/api/telnet-viewer/connect",
            json!({ "host": spoofed_host }),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::FORBIDDEN,
            "expected plaintext_gate_refused for {spoofed_host}"
        );
        assert_eq!(j["error"], "plaintext_gate_refused");
        assert_eq!(j["gate"]["loopback"], false);
    }
}

#[tokio::test]
async fn c4b2_pdf_parse_content_roundtrip_and_escapes() {
    let (router, _dir) = make_router().await;

    // 1. Two distinct equal-length PDFs must roundtrip distinct title & text with exact byteLength.
    let req_a = json!({ "title": "EQUAL_LEN_AAA_1111", "blocks": ["Body AAA 1111"] });
    let req_b = json!({ "title": "EQUAL_LEN_BBB_2222", "blocks": ["Body BBB 2222"] });
    let (sa, _, bytes_a) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&req_a).unwrap()))
            .unwrap(),
    )
    .await;
    let (sb, _, bytes_b) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&req_b).unwrap()))
            .unwrap(),
    )
    .await;
    assert_eq!(sa, StatusCode::OK);
    assert_eq!(sb, StatusCode::OK);
    assert_eq!(bytes_a.len(), bytes_b.len());
    assert_ne!(bytes_a, bytes_b);

    let (pa_s, pa, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(&bytes_a) }),
    )
    .await;
    let (pb_s, pb, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(&bytes_b) }),
    )
    .await;
    assert_eq!(pa_s, StatusCode::OK);
    assert_eq!(pb_s, StatusCode::OK);
    assert_eq!(pa["ok"], true);
    assert_eq!(pa["kind"], "pdf");
    assert_eq!(pa["pages"], 1);
    assert_eq!(pa["byteLength"], bytes_a.len());
    assert_eq!(pa["title"], "EQUAL_LEN_AAA_1111");
    assert_eq!(pa["text"], "EQUAL_LEN_AAA_1111\nBody AAA 1111");
    assert_eq!(pb["byteLength"], bytes_b.len());
    assert_eq!(pb["title"], "EQUAL_LEN_BBB_2222");
    assert_eq!(pb["text"], "EQUAL_LEN_BBB_2222\nBody BBB 2222");
    assert_ne!(pa, pb);

    // 2. Escaped parentheses and backslashes roundtrip cleanly through /api/docs/pdf -> /api/docs/parse.
    let esc_req = json!({
        "title": "Report (escaped) a\\b",
        "blocks": ["Path C:\\tmp\\(demo)", "Q4 Revenue = 120"]
    });
    let (se, _, bytes_e) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&esc_req).unwrap()))
            .unwrap(),
    )
    .await;
    assert_eq!(se, StatusCode::OK);
    let (pe_s, pe, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(&bytes_e) }),
    )
    .await;
    assert_eq!(pe_s, StatusCode::OK);
    assert_eq!(pe["title"], "Report (escaped) a\\b");
    assert_eq!(
        pe["text"],
        "Report (escaped) a\\b\nPath C:\\tmp\\(demo)\nQ4 Revenue = 120"
    );

    // 3. Nested balanced parentheses and [...] TJ kerning arrays parse cleanly.
    let tj_pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 74 >>\nstream\nBT\n(Outer (nested) Title) Tj\n[(Kerning ) -20 (Array \\(ok\\) \\\\done)] TJ\nET\nendstream\nendobj\nxref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n130\n%%EOF\n";
    let (ptj_s, ptj, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(tj_pdf) }),
    )
    .await;
    assert_eq!(ptj_s, StatusCode::OK);
    assert_eq!(ptj["title"], "Outer (nested) Title");
    assert_eq!(ptj["text"], "Outer (nested) Title\nKerning Array (ok) \\done");

    // 4. Corrupt PDF still returns 422 corrupt_pdf.
    let (bad_s, bad_j, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(b"NOT_A_PDF_AT_ALL") }),
    )
    .await;
    assert_eq!(bad_s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_j["ok"], false);
    assert_eq!(bad_j["error"], "corrupt_pdf");
}

#[tokio::test]
async fn static_roc_web_wasm_allowlist_and_archive_list_symmetry() {
    let (router, _dir) = make_router().await;

    // 1. Allowlisted roc-web-wasm browser host assets return 200 with exact headers
    for (file, expected_ct, needle) in [
        ("embed.mjs", "text/javascript; charset=utf-8", "registerRocWasmApp"),
        ("runtime.mjs", "text/javascript; charset=utf-8", "WebWasmApp"),
        ("renderer.mjs", "text/javascript; charset=utf-8", "renderSurface"),
        ("styles.css", "text/css; charset=utf-8", ":root"),
    ] {
        let (status, headers, body) = get_req(&router, &format!("/static/roc-web-wasm/{file}")).await;
        assert_eq!(status, StatusCode::OK, "expected 200 for {file}");
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(expected_ct)
        );
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
        let text = String::from_utf8(body).unwrap();
        assert!(text.contains(needle), "expected {needle} in {file}");
        if file == "embed.mjs" {
            assert!(text.contains("data-app"));
            assert!(text.contains("data-mode"));
        }
    }

    // 2. Non-allowlisted / traversal paths return 404 with nosniff
    for rejected in ["does-not-exist.mjs", "app.mjs", "index.html", "..%2fCargo.toml"] {
        let (status, headers, _) = get_req(&router, &format!("/static/roc-web-wasm/{rejected}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "expected 404 for {rejected}");
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
    }

    // 3. /embed/tic-tac-toe references /static/roc-web-wasm/embed.mjs and /static/tic-tac-toe-web.wasm
    let (embed_s, _, embed_body) = get_req(&router, "/embed/tic-tac-toe").await;
    assert_eq!(embed_s, StatusCode::OK);
    let embed_html = String::from_utf8(embed_body).unwrap();
    assert!(embed_html.contains("src=\"/static/roc-web-wasm/embed.mjs\""));
    assert!(embed_html.contains("data-app=\"tic-tac-toe\""));
    assert!(embed_html.contains("data-slot=\"main\""));
    assert!(embed_html.contains("data-mode=\"embed\""));
    assert!(embed_html.contains("src=\"/static/tic-tac-toe-web.wasm\""));

    // 4. Scoped FS listing excludes .archive.N files symmetrically with /api/files/read 403
    let scoped = tempfile::tempdir().unwrap();
    std::fs::write(scoped.path().join("notes.md"), "visible note").unwrap();
    std::fs::write(scoped.path().join("notes.md.archive.1"), "archived secret").unwrap();
    let (scoped_router, _dir2) = make_router_with_scoped_fs(scoped.path().to_path_buf()).await;

    let (list_s, _, list_body) =
        get_req(&scoped_router, "/api/files/list?grant=client.file.read").await;
    assert_eq!(list_s, StatusCode::OK);
    let list_json: Value = serde_json::from_slice(&list_body).unwrap();
    let local_names: Vec<&str> = list_json["localFiles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert!(local_names.contains(&"notes.md"));
    assert!(!local_names.contains(&"notes.md.archive.1"));

    let (read_s, _, _) = get_req(
        &scoped_router,
        "/api/files/read?path=notes.md.archive.1&grant=client.file.read",
    )
    .await;
    assert_eq!(read_s, StatusCode::FORBIDDEN);
}




#[tokio::test]
async fn d5_labels_drop_line_separators_and_bidi_controls() {
    let (router, _dir) = make_router().await;
    let hostile = "Root\u{2028}fake line\u{2029}\u{202e}rtl\u{1b}[31m\u{85}";
    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "pub-focus",
            "viewer": "outsider",
            "nodes": [{ "id": "pub-focus", "ring": 0, "label": hostile }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let label = j["nodes"][0]["label"].as_str().unwrap();
    for bad in ['\u{2028}', '\u{2029}', '\u{202e}', '\u{1b}', '\u{85}'] {
        assert!(!label.contains(bad), "{bad:?} survived in {label:?}");
    }
    assert!(label.starts_with("Root\u{FFFD}fake line"), "{label:?}");
}

#[tokio::test]
async fn d5_frame_is_built_over_the_core_graph_and_respects_read_authority() {
    let (router, _dir) = make_router().await;

    // An outsider sees the public note but not the private object it embeds.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "public-note-1", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let ids: Vec<&str> = j["frame"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["public-note-1"]);
    assert_eq!(j["frame"]["edges"].as_array().unwrap().len(), 0);
    assert_eq!(j["floor"][0], "Public Note 1 [note]");

    // A member who may read it sees the embed drawn as a neighbour.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "public-note-1", "viewer": "authorized-member" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let node = j["frame"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "jira-priv-42")
        .expect("embedded object is a neighbour");
    assert_eq!(node["ring"], 1);
    assert_eq!(node["role"], "neighbour");
    assert_eq!(j["frame"]["edges"][0]["id"], "d2-embed-1");
    assert_eq!(j["frame"]["edges"][0]["verb"], "embed");

    // A private focus answers exactly like a missing one.
    let (s_priv, _, t_priv) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "jira-priv-42", "viewer": "outsider" }),
    )
    .await;
    let (s_none, _, t_none) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "nonexistent-d5", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s_priv, StatusCode::NOT_FOUND);
    assert_eq!(s_none, StatusCode::NOT_FOUND);
    assert_eq!(t_priv, t_none);

    // Bad bounds are refused with the frame builder's codes.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "public-note-1", "radius": 9 }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "radius_out_of_range");

    // Hostile titles never reach the frame or the floor.
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "d5-hostile",
            "title": "x\u{2028}y\u{1b}[2J\u{202e}z",
            "body": "b",
            "owner": "alice",
            "object_policy": "public"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, text) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "d5-hostile", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for bad in ['\u{2028}', '\u{1b}', '\u{202e}'] {
        assert!(!text.contains(bad), "{bad:?} in {text}");
    }
    assert_eq!(
        j["frame"]["nodes"][0]["label"],
        "x\u{FFFD}y\u{FFFD}[2J\u{FFFD}z"
    );
}

#[tokio::test]
async fn graph_app_page_serves_the_shared_renderer_under_a_strict_csp() {
    let (router, _dir) = make_router().await;

    let (s, headers, body) = get_req(
        &router,
        "/apps/graph?focus=%3C%2Fscript%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E&viewer=ana",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains("script-src 'self'"), "{csp}");
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains(r#"<script src="/apps/graph/renderer.js"></script>"#));
    assert!(html.contains(r#"<script src="/apps/graph/boot.js"></script>"#));
    // The focus is data: it never closes the JSON block or opens a script.
    assert!(!html.contains("<script>alert"));
    assert_eq!(html.matches("</script>").count(), 3);
    assert!(html.contains(r"</script>"));

    let (s, headers, body) = get_req(&router, "/apps/graph/renderer.js").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );
    let js = String::from_utf8(body).unwrap();
    assert!(js.contains("IdGraphRenderer") && js.contains("function mount(doc, data, load)"));

    let (s, _, body) = get_req(&router, "/apps/graph/boot.js").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("/api/d5/frame"));
}

#[tokio::test]
async fn core_graph_collections_are_organised_only_by_their_owner_or_managers() {
    let (router, _dir) = make_router().await;
    let forbidden = json!({ "ok": false, "error": "write_forbidden" });

    // Someone who is not bob's collection's owner or manager cannot add to it,
    // and neither can a caller who names no one.
    for body in [
        json!({ "id": "col-mixed", "member_id": "planted", "actor": "mallory" }),
        json!({ "id": "col-mixed", "member_id": "planted" }),
    ] {
        let (s, j, _) = post_json(&router, "/api/core-graph/collection/add", body).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j, forbidden);
    }

    // Nor can they replace the collection wholesale to take it over.
    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-mixed",
            "owner": "mallory",
            "managers": ["mallory"],
            "members": ["planted"],
            "actor": "mallory"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j, forbidden);

    // The owner still organises it, and adding a member twice changes nothing.
    let (s, before, _) = post_json(
        &router,
        "/api/core-graph/collection/add",
        json!({ "id": "col-mixed", "member_id": "pub-item", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let members = before["members"].as_array().unwrap();
    assert!(!members.iter().any(|m| m == "planted"));
    assert_eq!(members.iter().filter(|m| *m == "pub-item").count(), 1);

    // A new collection is anyone's to make, and its owner can replace it.
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({ "id": "col-mallory", "owner": "mallory", "members": ["a"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({ "id": "col-mallory", "owner": "mallory", "members": ["b"], "actor": "mallory" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["members"], json!(["b"]));
}

#[tokio::test]
async fn d5_frame_shows_collections_as_nests_without_leaking_members() {
    let (router, _dir) = make_router().await;

    let frame_ids = |j: &Value| -> Vec<String> {
        j["frame"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    };

    // An outsider sees the collection and only the member they may read.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "col-mixed", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(frame_ids(&j), ["col-mixed", "pub-item"]);
    assert_eq!(
        j["floor"],
        json!(["col-mixed [collection]", "  <- nest: Public Item [note]"])
    );

    // The private member's owner sees both members.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "col-mixed", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let mut ids = frame_ids(&j);
    ids.sort();
    assert_eq!(ids, ["col-mixed", "priv-doc", "pub-item"]);

    // A member added later appears, and `within` scopes to the collection.
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection/add",
        json!({ "id": "col-mixed", "member_id": "pub-focus", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "pub-focus", "viewer": "outsider", "within": "col-mixed" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(frame_ids(&j).contains(&"col-mixed".to_owned()));
    let (s, j, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "public-note-1", "viewer": "outsider", "within": "col-mixed" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "focus_outside_within");
}

#[tokio::test]
async fn core_graph_changes_show_what_changed_to_what_the_viewer_may_read() {
    let (router, _dir) = make_router().await;
    let changes = |viewer: &str, since: u64, limit: usize| {
        let uri = format!("/api/core-graph/changes?viewer={viewer}&since={since}&limit={limit}");
        let router = router.clone();
        async move {
            let (s, _, body) = get_req(&router, &uri).await;
            assert_eq!(s, StatusCode::OK);
            serde_json::from_slice::<Value>(&body).unwrap()
        }
    };
    let seen = |j: &Value| -> Vec<(String, String)> {
        j["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["id"].as_str().unwrap().to_owned(),
                    c["what"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };

    // Nothing has changed yet.
    let start = changes("outsider", 0, 50).await;
    assert_eq!(start["changes"], json!([]));
    assert_eq!(start["next"], 0);

    // Bob makes a public note, a private note, edits the public one, adds
    // the private one to his collection, and links the public one.
    for (id, policy) in [("ch-pub", "public"), ("ch-priv", "private")] {
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({ "id": id, "body": "one", "owner": "bob", "object_policy": policy, "managers": ["bob"] }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "ch-pub", "body": "two", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for _ in 0..2 {
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/collection/add",
            json!({ "id": "col-mixed", "member_id": "ch-priv", "actor": "bob" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/link",
        json!({ "id": "ch-l", "verb": "mention", "source": "ch-priv", "target": "ch-pub", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // The outsider sees the public note's changes and the collection's new
    // member, but not the private note, its link, or which member was added.
    let j = changes("outsider", 0, 50).await;
    assert_eq!(
        seen(&j),
        [
            ("ch-pub".to_owned(), "created".to_owned()),
            ("ch-pub".to_owned(), "edited".to_owned()),
            ("col-mixed".to_owned(), "member_added".to_owned()),
        ]
    );
    assert!(!j.to_string().contains("ch-priv"), "{j}");
    assert_eq!(j["next"], 5);
    assert_eq!(j["truncated"], false);

    // Bob sees everything, once (adding a member twice is one change).
    let j = changes("bob", 0, 50).await;
    assert_eq!(seen(&j).len(), 5, "{j}");
    assert!(seen(&j).contains(&("ch-l".to_owned(), "linked".to_owned())));

    // Paging: the cursor picks up after the last change returned.
    let first = changes("bob", 0, 2).await;
    assert_eq!(seen(&first).len(), 2);
    assert_eq!(first["next"], 2);
    let rest = changes("bob", 2, 50).await;
    assert_eq!(seen(&rest).len(), 3);
    assert_eq!(rest["next"], 5);
    assert_eq!(changes("bob", 5, 50).await["changes"], json!([]));
}

#[tokio::test]
async fn core_graph_typed_links_show_in_frames_backlinks_and_bundles() {
    let (router, _dir) = make_router().await;
    let backlinks = |viewer: &str| {
        let uri = format!("/api/core-graph/backlinks?id=pub-item&viewer={viewer}");
        let router = router.clone();
        async move {
            let (s, _, body) = get_req(&router, &uri).await;
            (s, serde_json::from_slice::<Value>(&body).unwrap())
        }
    };
    let link = |body: Value| post_json(&router, "/api/core-graph/link", body);

    // Bob replies to the public item from his public note, and quotes it
    // from his private document.
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "bob-reply",
            "title": "Reply",
            "body": "REPLY",
            "owner": "bob",
            "object_policy": "public",
            "managers": ["bob"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = link(json!({
        "id": "l-reply", "verb": "reply", "source": "bob-reply", "target": "pub-item", "actor": "bob"
    }))
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    let (s, j, _) = link(json!({
        "id": "l-quote", "verb": "quote", "source": "priv-doc", "target": "pub-item", "actor": "bob"
    }))
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");

    // Refusals: no actor, someone who can't change the source (bob's
    // private document; a public object is open to anyone's edits), a verb
    // the core graph does not keep here, a missing source, a taken id.
    for (body, status, code) in [
        (
            json!({ "id": "l-x", "verb": "reply", "source": "bob-reply", "target": "pub-item" }),
            StatusCode::BAD_REQUEST,
            "actor_required",
        ),
        (
            json!({ "id": "l-x", "verb": "reply", "source": "priv-doc", "target": "pub-item", "actor": "mallory" }),
            StatusCode::FORBIDDEN,
            "write_forbidden",
        ),
        (
            json!({ "id": "l-x", "verb": "nest", "source": "bob-reply", "target": "pub-item", "actor": "bob" }),
            StatusCode::BAD_REQUEST,
            "verb_not_kept",
        ),
        (
            json!({ "id": "l-x", "verb": "reply", "source": "no-such", "target": "pub-item", "actor": "bob" }),
            StatusCode::NOT_FOUND,
            "source_not_found",
        ),
        (
            json!({ "id": "l-reply", "verb": "mention", "source": "bob-reply", "target": "pub-item", "actor": "bob" }),
            StatusCode::CONFLICT,
            "id_taken",
        ),
    ] {
        let (s, j, _) = link(body).await;
        assert_eq!(s, status, "{j}");
        assert_eq!(j["error"], code);
    }

    // What links here: the outsider sees the public reply but not that a
    // private document quotes the item; bob sees both.
    let link_ids = |j: &Value| -> Vec<String> {
        j["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (s, j) = backlinks("outsider").await;
    assert_eq!(s, StatusCode::OK, "{j}");
    let ids = link_ids(&j);
    assert!(ids.contains(&"l-reply".to_owned()), "{j}");
    assert!(!ids.contains(&"l-quote".to_owned()), "{j}");
    assert!(!j.to_string().contains("priv-doc"), "{j}");
    let (_, j) = backlinks("bob").await;
    let ids = link_ids(&j);
    assert!(ids.contains(&"l-reply".to_owned()) && ids.contains(&"l-quote".to_owned()));

    // The reply is drawn in the outsider's frame as a conversation edge.
    let (s, f, _) = post_json(
        &router,
        "/api/d5/frame",
        json!({ "focus": "pub-item", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    let edges = f["frame"]["edges"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["verb"] == "reply" && e["source"] == "bob-reply"),
        "{f}"
    );
    assert!(!f.to_string().contains("priv-doc"), "{f}");

    // Carried in a bundle and taken in elsewhere, the reply stays a reply.
    let (s, export, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "bob-reply", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{export}");
    let (into, _into_dir) = make_router().await;
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": export["bundle_b64"], "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert!(
        j["links_kept"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l == "l-reply"),
        "{j}"
    );
    let (s, _, body) = get_req(&into, "/api/core-graph/backlinks?id=pub-item&viewer=carol").await;
    assert_eq!(s, StatusCode::OK);
    let j: Value = serde_json::from_slice(&body).unwrap();
    assert!(link_ids(&j).contains(&"l-reply".to_owned()), "{j}");
}

#[tokio::test]
async fn d5_import_takes_a_bundle_in_as_the_importers_private_copy() {
    let (from, _from_dir) = make_router().await;
    let (into, _into_dir) = make_router().await;

    let strings = |v: &Value| -> Vec<String> {
        let mut out: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect();
        out.sort();
        out
    };
    let direct = |router: &Router, viewer: &str| {
        let uri = format!("/api/core-graph/direct?id=trip-note&viewer={viewer}");
        let router = router.clone();
        async move { get_req(&router, &uri).await.0 }
    };

    // Bob shares a note that embeds a seed object, in a collection of his.
    let (s, _, _) = post_json(
        &from,
        "/api/core-graph/object",
        json!({
            "id": "trip-note",
            "title": "Trip",
            "body": "TRIP-BODY",
            "owner": "bob",
            "object_policy": "public",
            "managers": ["bob"],
            "inner_embeds": [{ "link_id": "trip-embed", "target_id": "pub-item", "kind": "live" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &from,
        "/api/core-graph/collection",
        json!({ "id": "trip-col", "owner": "bob", "members": ["trip-note", "pub-item"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, export, _) = post_json(
        &from,
        "/api/d5/export",
        json!({ "focus": "trip-col", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{export}");
    let bundle = export["bundle_b64"].as_str().unwrap().to_owned();

    // A tampered bundle, or one with no importer, changes nothing.
    let mut raw = BASE64_STD.decode(&bundle).unwrap();
    *raw.last_mut().unwrap() ^= 1;
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": BASE64_STD.encode(&raw), "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["ok"], false);
    let (s, j, _) = post_json(&into, "/api/d5/import", json!({ "bundle_b64": bundle })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "actor_required");
    assert_eq!(direct(&into, "carol").await, StatusCode::FORBIDDEN);

    // Carol takes it in: the new note and collection are hers, the seed
    // objects already here stay as they were.
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": bundle, "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(strings(&j["imported"]), ["trip-col", "trip-note"]);
    assert!(strings(&j["kept_existing"]).contains(&"pub-item".to_owned()));
    let kept = strings(&j["links_kept"]);
    for link in [
        "trip-col#member:pub-item",
        "trip-col#member:trip-note",
        "trip-embed",
    ] {
        assert!(kept.contains(&link.to_owned()), "{link} not kept: {j}");
    }
    assert_eq!(j["bundle_uri"], export["bundle_uri"]);

    // The copy is private to carol, whoever could read the original.
    assert_eq!(direct(&into, "carol").await, StatusCode::OK);
    assert_eq!(direct(&into, "bob").await, StatusCode::FORBIDDEN);
    assert_eq!(direct(&into, "outsider").await, StatusCode::FORBIDDEN);
    let frame_ids = |j: &Value| -> Vec<String> {
        j["frame"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (s, f, _) = post_json(
        &into,
        "/api/d5/frame",
        json!({ "focus": "trip-col", "viewer": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert!(frame_ids(&f).contains(&"trip-note".to_owned()));
    let (s, f, _) = post_json(
        &into,
        "/api/d5/frame",
        json!({ "focus": "trip-col", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert!(!frame_ids(&f).contains(&"trip-note".to_owned()));

    // Only carol may organise the imported collection.
    let (s, _, _) = post_json(
        &into,
        "/api/core-graph/collection/add",
        json!({ "id": "trip-col", "member_id": "x", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Importing again overwrites nothing.
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": bundle, "actor": "mallory" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(j["imported"], json!([]));
    assert_eq!(direct(&into, "carol").await, StatusCode::OK);
    assert_eq!(direct(&into, "mallory").await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn d5_export_carries_only_what_the_viewer_sees_as_a_d4_bundle() {
    let (router, _dir) = make_router().await;

    let ids = |j: &Value| -> Vec<String> {
        j["object_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };

    // An outsider carries the collection, the member they may read, and the
    // nest link between them; the private member is not in the bundle.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "outsider", "created_at": 1_700_000_000_000_u64 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(
        ids(&j),
        ["col-mixed", "col-mixed#member:pub-item", "pub-item"]
    );
    assert_eq!(j["object_count"], 3);
    let raw = BASE64_STD
        .decode(j["bundle_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&raw[0..8], b"IDBUNDLE");
    assert!(
        !raw.windows(b"priv-doc".len()).any(|w| w == b"priv-doc"),
        "a private member leaked into the outsider's bundle"
    );

    // The bundle passes D4's verify-before-merge reader as it stands.
    let (s, imp, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": j["bundle_b64"], "peer_store_id": "lane3-export" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{imp}");
    assert_eq!(imp["imported_count"], 3);

    // The same export is byte-for-byte stable at a fixed time.
    let (_, again, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "outsider", "created_at": 1_700_000_000_000_u64 }),
    )
    .await;
    assert_eq!(again["bundle_b64"], j["bundle_b64"]);

    // The private member's owner carries both members.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert!(ids(&j).contains(&"priv-doc".to_owned()));
    assert!(ids(&j).contains(&"col-mixed#member:priv-doc".to_owned()));

    // A focus the viewer can't read answers like a missing one.
    for focus in ["priv-doc", "no-such-object"] {
        let (s, j, _) = post_json(
            &router,
            "/api/d5/export",
            json!({ "focus": focus, "viewer": "outsider" }),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{focus}: {j}");
        assert_eq!(j["error"], "focus_unavailable");
        assert!(j.get("bundle_b64").is_none());
    }
}

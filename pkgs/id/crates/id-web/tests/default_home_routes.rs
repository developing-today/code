//! Comprehensive HTTP integration tests for `id-web`'s unified multi-app,
//! viewers, media, IDBUNDLE v1, layout/caps, social, knowledge, talk-page, and
//! collab HTTP surface.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

mod default_home_support;

use default_home_support::*;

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

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/abort",
        json!({ "streamId": sid }),
    )
    .await;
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

    // 1. Layout responsive, workspace, and default-home pages (real <roc-wasm-app> + defaultSessionPool)
    let (s, _, b) = get_req(&router, "/layout/workspace").await;
    assert_eq!(s, StatusCode::OK);
    let ws_html = String::from_utf8(b).unwrap();
    assert!(ws_html.contains("/static/roc-web-wasm/embed.mjs"));
    assert!(ws_html.contains("<roc-wasm-app"));
    assert!(ws_html.contains("defaultSessionPool"));
    assert!(ws_html.contains("window.__idWorkspace"));
    assert!(!ws_html.contains("window.__layoutPool"));

    let (s, _, b) = get_req(&router, "/").await;
    assert_eq!(s, StatusCode::OK);
    let home_html = String::from_utf8(b).unwrap();
    assert!(home_html.contains("/static/roc-web-wasm/embed.mjs"));
    assert!(home_html.contains("defaultSessionPool"));
    assert!(home_html.contains("window.__idWasmHost"));
    assert!(!home_html.contains("window.__idSessionPool"));
    assert!(!home_html.contains("window.__idBgSession"));
    assert!(!home_html.contains("window.__tickSessions"));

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
    let (s, _, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 0, "grants": [] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 3, "grants": ["*"] }),
    )
    .await;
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

    // 5. Genuine ISO/IEC 18004 QR encode/decode + format decoders + 48-module RS corruption
    let uri = format!("id://any/graph/v2/obj/raw-blake3-256.{}", "a".repeat(64));
    let (s, enc, _) = post_json(&router, "/api/qr/encode", json!({ "uri": uri })).await;
    assert_eq!(s, StatusCode::OK);
    let expected_upper = uri.to_ascii_uppercase();
    assert_eq!(enc["qrForm"], expected_upper);
    assert_eq!(enc["version"], 5);
    assert_eq!(enc["size"], 37);
    assert!(enc["svg"].as_str().unwrap().contains("<path"));
    assert_eq!(
        id_core::qr::decode_svg(enc["svg"].as_str().unwrap()).unwrap(),
        expected_upper
    );
    assert_eq!(
        id_core::qr::decode_halfblock(enc["halfblock"].as_str().unwrap()).unwrap(),
        expected_upper
    );
    assert_eq!(
        id_core::qr::decode_ascii(enc["ascii"].as_str().unwrap()).unwrap(),
        expected_upper
    );

    let mut mat = enc["matrix"].as_array().unwrap().clone();
    // Verify genuine ISO/IEC 18004 timing pattern on row 6 (cols 8..29) and dark module (8, 4*5+9=29)
    let timing_row = mat[6].as_array().unwrap();
    for (col, val) in timing_row.iter().enumerate().take(29).skip(8) {
        let cell = val.as_bool().unwrap();
        assert_eq!(cell, col % 2 == 0, "timing pattern mismatch at (6, {col})");
    }
    assert!(mat[29][8].as_bool().unwrap(), "ISO 18004 dark module (8, 29) must be dark");

    // Flip 3 rows x 16 cols (48 pure data/EC modules, exceeding GF(256) t=12 per block)
    for r in [15usize, 19, 23] {
        let mut row = mat[r].as_array().unwrap().clone();
        for cell in row.iter_mut().take(26).skip(10) {
            *cell = json!(i32::from(!cell.as_bool().unwrap()));
        }
        mat[r] = Value::Array(row);
    }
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
    let sig_payload =
        json!({ "app_id": "chess", "result_kind": "match", "outcome": "1-0", "score": 100 });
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

    let (s, _, b) = get_req(
        &router,
        "/obsidian/editor?doc=%3C/script%3E%3Cimg%20src=x%3E",
    )
    .await;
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
    let (s, ver_ok, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "object_id": "doc-x" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_ok["ok"], true);
    let mut tampered = red["entry"].clone();
    tampered["author"] = Value::String("mallory".to_owned());
    let (s, ver_bad, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [tampered] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_bad["ok"], false);
    assert_eq!(ver_bad["error"], "chain_tamper_detected");

    let (s, cyc, _) = post_json(
        &router,
        "/api/collab/jira/link",
        json!({ "from": "JIRA-3", "to": "JIRA-1" }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(cyc["error"], "dag_cycle_detected");

    let (s1, _, t1) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "outsider" }),
    )
    .await;
    let (s2, _, t2) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-999", "viewer": "outsider" }),
    )
    .await;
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

    let (s, p_bad, _) = post_json(
        &router,
        "/api/phpbb/poll",
        json!({ "token": { "view_id": "phpbb:t-1", "token_cbor_b64": "AAAA" } }),
    )
    .await;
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

    let (s, _, _) = post_json(
        &router,
        "/api/sticky-didit/expectation",
        json!({ "id": "e1", "target_count": 2 }),
    )
    .await;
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
    let (s, _, b) = get_req(
        &router,
        "/api/notion/page?id=np-1&actor=bob&server_config=deny",
    )
    .await;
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
    assert_eq!(
        d2_nest["transclusions"],
        json!([{ "state": "unavailable" }])
    );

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
    assert_eq!(
        d2_dyn_out["transclusions"],
        json!([{ "state": "unavailable" }])
    );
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
    let (s_unk, _, b_unk) = get_req(
        &router,
        "/api/media/captions/unknown-clip-999?viewer=outsider",
    )
    .await;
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

    for bad_path in [
        "/etc",
        "/proc/self/environ",
        "/workspace2",
        "../../etc/passwd",
    ] {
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

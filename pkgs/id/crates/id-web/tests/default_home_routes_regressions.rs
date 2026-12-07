//! HTTP integration regressions for `id-web`'s default home: board games,
//! proxies, the iteration-3 security fixes, crossposting, PDF, static WASM
//! and the D5 graph frames. Split from `default_home_routes.rs` (F11.10).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

mod default_home_support;

use default_home_support::*;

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
    let (s, r, _) = post_json(
        &router,
        "/api/phpbb/poll",
        json!({ "token": bad_front_tok }),
    )
    .await;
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
    let (s, r, _) = post_json(
        &router,
        "/api/twitter/poll",
        json!({ "token": tw_bad_front }),
    )
    .await;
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
    let (s, _, b) = get_req(
        &router,
        "/api/talk-page/view?object_id=doc-h1&version_id=v1",
    )
    .await;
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
    for obj in [
        json!({ "id": "pub-focus", "title": "Root Note", "body": "Public focus", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "pub-post", "title": "Public Post", "body": "Public source", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "priv-doc", "title": "Secret", "body": "Private body", "owner": "bob", "object_policy": "private", "managers": ["bob"] }),
    ] {
        let (s, _, _) = post_json(&router, "/api/core-graph/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }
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
            "actor": "bob",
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
    let seq_before = state
        .default_home
        .store()
        .unwrap()
        .verify_journal()
        .unwrap();
    state
        .default_home
        .seed_tofu_pin_if_absent("127.0.0.1", 19650, &live_gemini_fp);
    state
        .default_home
        .seed_tofu_pin_if_absent("127.0.0.1", 19650, &rotated_gemini_fp);
    let seq_after = state
        .default_home
        .store()
        .unwrap()
        .verify_journal()
        .unwrap();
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
        assert_eq!(
            s,
            StatusCode::OK,
            "expected loopback allowed for {allowed_host}"
        );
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
    assert_eq!(
        ptj["text"],
        "Outer (nested) Title\nKerning Array (ok) \\done"
    );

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
        (
            "embed.mjs",
            "text/javascript; charset=utf-8",
            "registerRocWasmApp",
        ),
        (
            "runtime.mjs",
            "text/javascript; charset=utf-8",
            "WebWasmApp",
        ),
        (
            "renderer.mjs",
            "text/javascript; charset=utf-8",
            "renderSurface",
        ),
        ("styles.css", "text/css; charset=utf-8", ":root"),
    ] {
        let (status, headers, body) =
            get_req(&router, &format!("/static/roc-web-wasm/{file}")).await;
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
    for rejected in [
        "does-not-exist.mjs",
        "app.mjs",
        "index.html",
        "..%2fCargo.toml",
    ] {
        let (status, headers, _) =
            get_req(&router, &format!("/static/roc-web-wasm/{rejected}")).await;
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
    provision_core_graph_fixture(&router).await;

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
    assert!(html.contains(r#"<script src="/apps/graph/organise.js"></script>"#));
    assert!(html.contains(r#"<script src="/apps/graph/boot.js"></script>"#));
    // The focus is data: it never closes the JSON block or opens a script.
    assert!(!html.contains("<script>alert"));
    assert_eq!(html.matches("</script>").count(), 4);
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
    let boot = String::from_utf8(body).unwrap();
    assert!(boot.contains("/api/d5/frame") && boot.contains("IdGraphOrganise.mount"));

    let (s, headers, body) = get_req(&router, "/apps/graph/organise.js").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let js = String::from_utf8(body).unwrap();
    assert!(js.contains("IdGraphOrganise") && js.contains("/api/core-graph/collection/add"));
}

#[tokio::test]
async fn home_apps_bar_launches_the_core_graph_beside_its_sibling_apps() {
    let (router, _dir) = make_router().await;

    for home in ["/", "/?mode=zero-js"] {
        let (s, _, body) = get_req(&router, home).await;
        assert_eq!(s, StatusCode::OK, "{home}");
        let html = String::from_utf8(body).unwrap();
        let start = html.find(r#"<nav id="apps-launcher""#).expect(home);
        let nav = &html[start..start + html[start..].find("</nav>").unwrap()];
        let hrefs: Vec<&str> = nav
            .split(r#"href=""#)
            .skip(1)
            .map(|rest| &rest[..rest.find('"').unwrap()])
            .collect();
        assert_eq!(hrefs.first(), Some(&"/apps/graph"), "{nav}");
        assert!(hrefs.len() >= 4, "{nav}");
        // Every app the bar offers opens.
        for href in hrefs {
            let (s, _, _) = get_req(&router, href).await;
            assert_eq!(s, StatusCode::OK, "{href}");
        }
    }
}

#[tokio::test]
async fn graph_app_page_carries_the_organising_panel_without_a_form() {
    let (router, _dir) = make_router().await;
    let (s, _, body) = get_req(&router, "/apps/graph?viewer=ana").await;
    assert_eq!(s, StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    for id in [
        "organise",
        "selected",
        "backlinks",
        "collection-id",
        "collect",
        "new-collection",
        "link-verb",
        "link-target",
        "link",
        "organise-status",
        "changes-more",
        "changes",
        "composed",
        "export",
        "import",
        "bundle",
    ] {
        assert!(html.contains(&format!("id=\"{id}\"")), "no #{id}");
    }
    // The CSP posts no forms, so every control is a plain button.
    assert!(!html.contains("<form"));
    assert_eq!(
        html.matches(r#"<button type="button""#).count(),
        html.matches("<button").count()
    );
    // The link verbs offered are exactly the ones the link route keeps.
    for verb in ["reply", "quote", "mention", "attach", "supersede"] {
        assert!(html.contains(&format!(r#"<option value="{verb}">{verb}</option>"#)));
    }
    assert!(!html.contains(r#"<option value="nest">"#));
    assert!(!html.contains(r#"<option value="embed">"#));
}

#[tokio::test]
async fn starting_a_collection_never_replaces_one() {
    let (router, _dir) = make_router().await;
    provision_core_graph_fixture(&router).await;
    let start = |id: &str| {
        json!({
            "id": id,
            "owner": "ana",
            "members": ["pub-item"],
            "actor": "ana",
            "create_only": true
        })
    };

    let (s, j, _) = post_json(&router, "/api/core-graph/collection", start("col-ana")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["members"], json!(["pub-item"]));

    // Ana owns col-ana and could replace it, but a start refuses the id,
    // and the members stay as they were.
    let mut again = start("col-ana");
    again["members"] = json!([]);
    let (s, j, _) = post_json(&router, "/api/core-graph/collection", again).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j, json!({ "ok": false, "error": "id_taken" }));
    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/collection/add",
        json!({ "id": "col-ana", "member_id": "pub-item", "actor": "ana" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["members"], json!(["pub-item"]));

    // An id an object already holds is taken too, and an empty id is refused.
    let (s, j, _) = post_json(&router, "/api/core-graph/collection", start("pub-item")).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(j["error"], "id_taken");
    let (s, j, _) = post_json(&router, "/api/core-graph/collection", start("  ")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "field_required");
}

#[tokio::test]
async fn composed_view_draws_embeds_in_live_and_hides_what_the_viewer_cannot_read() {
    let (router, _dir) = make_router().await;
    let unavailable = json!({ "ok": false, "status": "unavailable" });

    // A live embed follows its target; a snapshot embed keeps the pin.
    for body in [
        json!({ "id": "ana-src", "title": "Source", "body": "first words",
                "owner": "ana", "object_policy": "public", "actor": "ana" }),
        json!({ "id": "ana-host", "title": "Host", "body": "host words",
                "owner": "ana", "object_policy": "public", "actor": "ana",
                "inner_embeds": [
                    { "link_id": "e-live", "target_id": "ana-src", "kind": "live" },
                    { "link_id": "e-snap", "target_id": "ana-src", "kind": "snapshot" }
                ] }),
    ] {
        let (s, _, _) = post_json(&router, "/api/core-graph/object", body).await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/edit",
        json!({ "id": "ana-src", "body": "second words", "actor": "ana" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, j) = get_req(
        &router,
        "/api/core-graph/compose?id=ana-host&viewer=outsider",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let j: Value = serde_json::from_slice(&j).unwrap();
    assert_eq!(j["kind"], "object");
    assert_eq!(j["body"], "host words");
    assert_eq!(j["embeds"][0]["kind"], "live");
    assert_eq!(j["embeds"][0]["body"], "second words");
    assert_eq!(j["embeds"][1]["kind"], "snapshot");
    assert_eq!(j["embeds"][1]["body"], "first words");

    // An embed the viewer may not read is a bare slot: nothing of its
    // title, body or area reaches them, though they can read the host.
    let (s, _, raw) = get_req(
        &router,
        "/api/core-graph/compose?id=public-note-1&viewer=outsider",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let text = String::from_utf8(raw.clone()).unwrap();
    // (The host's own body names its target, as its author wrote it.)
    for secret in ["Private Security Incident", "Rotate keys", "security-ops"] {
        assert!(!text.contains(secret), "leaked {secret}");
    }
    let j: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(
        j["embeds"],
        json!([{ "link_id": "d2-embed-1", "status": "unavailable" }])
    );

    // Someone who may read the target sees it, and its own inner embed is
    // still judged by their rights alone, one level deep.
    let (_, _, raw) = get_req(
        &router,
        "/api/core-graph/compose?id=public-note-1&viewer=authorized-member",
    )
    .await;
    let j: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(j["embeds"][0]["status"], "shown");
    assert_eq!(j["embeds"][0]["body"], "Rotate keys.");
    assert!(!String::from_utf8(raw).unwrap().contains("INNER-SECRET"));
    let (_, _, raw) = get_req(
        &router,
        "/api/core-graph/compose?id=priv-outer-with-inner&viewer=bob",
    )
    .await;
    let text = String::from_utf8(raw).unwrap();
    assert!(text.contains("Outer granted content"));
    assert!(!text.contains("INNER-SECRET"));

    // An unreadable object answers exactly as a missing one.
    for path in [
        "/api/core-graph/compose?id=priv-doc&viewer=outsider",
        "/api/core-graph/compose?id=no-such-thing&viewer=outsider",
    ] {
        let (s, _, j) = get_req(&router, path).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(serde_json::from_slice::<Value>(&j).unwrap(), unavailable);
    }

    // A collection lists only the members the viewer may read.
    let (s, _, raw) = get_req(
        &router,
        "/api/core-graph/compose?id=col-mixed&viewer=outsider",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let j: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(j["kind"], "collection");
    assert_eq!(
        j["members"],
        json!([{ "id": "pub-item", "title": "Public Item", "body": "Visible member" }])
    );
}

/// #14037's acceptance case: a note, its replies from other apps (a chat
/// message and a forum post), and a composed page embedding the thread, all
/// in one graph, discovered, composed live and carried by a D4 bundle.
#[tokio::test]
async fn zettelkasten_reply_thread_works_end_to_end_in_the_core_app() {
    let (from, _from_dir) = make_router().await;
    let (into, _into_dir) = make_router().await;
    let object = |id: &str, title: &str, body: &str, owner: &str, area: &str, policy: &str| {
        json!({ "id": id, "title": title, "body": body, "owner": owner, "area": area,
                "object_policy": policy, "actor": owner })
    };
    for body in [
        object(
            "zk-note",
            "Slip 21a",
            "Links beat folders.",
            "ana",
            "area:notes",
            "public",
        ),
        object(
            "zk-chat",
            "Chat message",
            "Agreed, mostly.",
            "bob",
            "area:chat",
            "public",
        ),
        object(
            "zk-forum",
            "Forum post",
            "Folders still help.",
            "carol",
            "area:forum",
            "public",
        ),
        object(
            "zk-dm",
            "Private aside",
            "PRIVATE-ASIDE-BODY",
            "bob",
            "area:chat",
            "private",
        ),
    ] {
        let (s, j, _) = post_json(&from, "/api/core-graph/object", body).await;
        assert_eq!(s, StatusCode::OK, "{j}");
    }
    for (id, source, actor) in [
        ("zk-r1", "zk-chat", "bob"),
        ("zk-r2", "zk-forum", "carol"),
        ("zk-r3", "zk-dm", "bob"),
    ] {
        let (s, j, _) = post_json(
            &from,
            "/api/core-graph/link",
            json!({ "id": id, "verb": "reply", "source": source, "target": "zk-note", "actor": actor }),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{j}");
    }
    let (s, j, _) = post_json(
        &from,
        "/api/core-graph/collection",
        json!({ "id": "zk-thread", "owner": "ana", "actor": "ana", "create_only": true,
                "members": ["zk-note", "zk-chat", "zk-forum", "zk-dm"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    let (s, j, _) = post_json(
        &from,
        "/api/core-graph/object",
        json!({ "id": "zk-page", "title": "On folders", "body": "The thread so far:",
                "owner": "ana", "object_policy": "public", "actor": "ana",
                "inner_embeds": [
                    { "link_id": "zk-e-thread", "target_id": "zk-thread", "kind": "live" },
                    { "link_id": "zk-e-note", "target_id": "zk-note", "kind": "live" }
                ] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");

    let get = |router: &Router, path: String| {
        let router = router.clone();
        async move {
            let (s, _, raw) = get_req(&router, &path).await;
            (s, serde_json::from_slice::<Value>(&raw).unwrap())
        }
    };
    let member_ids = |embed: &Value| -> Vec<String> {
        embed["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect()
    };

    // Discovery: the note's replies from both apps, and the page that
    // embeds it; not the private aside.
    let (s, j) = get(
        &from,
        "/api/core-graph/backlinks?id=zk-note&viewer=outsider".into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let mut seen: Vec<(String, String)> = j["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["verb"].as_str().unwrap().into(),
                l["source"].as_str().unwrap().into(),
            )
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        [
            ("embed".to_owned(), "zk-page".to_owned()),
            ("reply".to_owned(), "zk-chat".to_owned()),
            ("reply".to_owned(), "zk-forum".to_owned()),
        ]
    );

    // The composed page draws the thread in, live, by each viewer's rights.
    let (s, j) = get(
        &from,
        "/api/core-graph/compose?id=zk-page&viewer=outsider".into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["embeds"][0]["collection"], true);
    assert_eq!(
        member_ids(&j["embeds"][0]),
        ["zk-note", "zk-chat", "zk-forum"]
    );
    assert_eq!(j["embeds"][1]["body"], "Links beat folders.");
    assert!(!j.to_string().contains("PRIVATE-ASIDE-BODY"));
    let (_, j) = get(
        &from,
        "/api/core-graph/compose?id=zk-page&viewer=bob".into(),
    )
    .await;
    assert_eq!(
        member_ids(&j["embeds"][0]),
        ["zk-note", "zk-chat", "zk-forum", "zk-dm"]
    );
    let (s, _, _) = post_json(
        &from,
        "/api/core-graph/edit",
        json!({ "id": "zk-forum", "body": "Folders help, links win.", "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, j) = get(
        &from,
        "/api/core-graph/compose?id=zk-page&viewer=outsider".into(),
    )
    .await;
    assert_eq!(
        j["embeds"][0]["members"][2]["body"],
        "Folders help, links win."
    );

    // Carried to another graph, the page still composes the thread for its
    // importer, and nothing the exporter could not read went with it.
    let (s, export, _) = post_json(
        &from,
        "/api/d5/export",
        json!({ "focus": "zk-page", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{export}");
    assert!(!export.to_string().contains("zk-dm"));
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": export["bundle_b64"], "actor": "dana" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    let (s, j) = get(
        &into,
        "/api/core-graph/compose?id=zk-page&viewer=dana".into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    // A bundle carries its entries in id order, so find each embed by its link.
    let embed = |link: &str| {
        j["embeds"]
            .as_array()
            .and_then(|all| all.iter().find(|e| e["link_id"] == link))
            .cloned()
            .unwrap_or_else(|| panic!("{link} not carried: {j}"))
    };
    let thread = embed("zk-e-thread");
    assert_eq!(thread["collection"], true, "{j}");
    let carried = member_ids(&thread);
    for id in ["zk-note", "zk-chat", "zk-forum"] {
        assert!(carried.contains(&id.to_owned()), "{id} not carried: {j}");
    }
    assert_eq!(embed("zk-e-note")["body"], "Links beat folders.");
    let (s, _) = get(
        &into,
        "/api/core-graph/compose?id=zk-page&viewer=outsider".into(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn core_graph_collections_are_organised_only_by_their_owner_or_managers() {
    let (router, _dir) = make_router().await;
    provision_core_graph_fixture(&router).await;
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
    provision_core_graph_fixture(&router).await;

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

    // Provision Bob's collection via the public REST API and record the cursor.
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({ "id": "col-mixed", "owner": "bob", "actor": "bob", "managers": ["bob"], "members": [] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let base = changes("bob", 0, 50).await["next"].as_u64().unwrap();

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
    let j = changes("outsider", base, 50).await;
    assert_eq!(
        seen(&j),
        [
            ("ch-pub".to_owned(), "created".to_owned()),
            ("ch-pub".to_owned(), "edited".to_owned()),
            ("col-mixed".to_owned(), "member_added".to_owned()),
        ]
    );
    assert!(!j.to_string().contains("ch-priv"), "{j}");
    assert_eq!(j["next"], base + 5);
    assert_eq!(j["truncated"], false);

    // Bob sees everything, once (adding a member twice is one change).
    let j = changes("bob", base, 50).await;
    assert_eq!(seen(&j).len(), 5, "{j}");
    assert!(seen(&j).contains(&("ch-l".to_owned(), "linked".to_owned())));

    // Paging: the cursor picks up after the last change returned.
    let first = changes("bob", base, 2).await;
    assert_eq!(seen(&first).len(), 2);
    assert_eq!(first["next"], base + 2);
    let rest = changes("bob", base + 2, 50).await;
    assert_eq!(seen(&rest).len(), 3);
    assert_eq!(rest["next"], base + 5);
    assert_eq!(changes("bob", base + 5, 50).await["changes"], json!([]));
}

#[tokio::test]
async fn core_graph_typed_links_show_in_frames_backlinks_and_bundles() {
    let (router, _dir) = make_router().await;
    provision_core_graph_fixture(&router).await;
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
    provision_core_graph_fixture(&into).await;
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
    provision_core_graph_fixture(&from).await;
    provision_core_graph_fixture(&into).await;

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
    provision_core_graph_fixture(&router).await;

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

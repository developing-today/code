//! Regression suites for `id-web`'s default-home HTTP surface: the
//! iteration-2/3 talk-page, board-game, IRC/proxy, security and crypto
//! regressions, the crosspost and PDF round-trips, and the static Roc
//! web-wasm allowlist. Split from `default_home_routes.rs` to keep each
//! file under the prod-lines limit (F11.10, #1411).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

mod default_home_support;

use default_home_support::*;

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
        json!({ "id": "col-mixed", "member_id": "priv-member-new" }),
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

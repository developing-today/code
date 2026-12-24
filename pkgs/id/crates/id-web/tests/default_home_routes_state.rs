//! HTTP integration tests for `id-web`'s default home: the talk-page and
//! core-graph grant regressions, recommendations,
//! route-state persistence across restarts, ephemeral homes, clean boot and
//! the interchange/core-graph ACL regressions. Split from
//! `default_home_routes.rs` (F11.10, #20452).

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
    for obj in [
        json!({ "id": "pub-post", "title": "Public Post", "body": "Public body", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "priv-doc", "title": "SECRET-PROJECT-OMEGA", "body": "TOP-SECRET-TOKEN-99421", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
        json!({ "id": "priv-inner", "title": "INNER-SECRET-DELTA", "body": "INNER-SECRET-VALUE-777", "owner": "carol", "area": "area:vault-9", "object_policy": "private", "managers": ["carol"] }),
        json!({ "id": "pub-item", "title": "Public Item", "body": "Visible member", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "priv-member-new", "title": "POST-GRANT-SECRET-MEMBER", "body": "ADDED-LATER-SECRET", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
    ] {
        let (s, _, _) = post_json(&router, "/api/core-graph/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({ "id": "col-mixed", "owner": "bob", "actor": "bob", "area": "area:vault-7", "managers": ["bob"], "members": ["pub-item", "priv-doc"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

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

    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "page-p4-secret",
            "namespace": "vault",
            "title": "PRIVATE-P4-SECRET",
            "body": "CLASSIFIED-BODY-P4",
            "owner": "bob",
            "object_policy": "private"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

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
async fn recommendations_drop_self_edges_and_cap_top1_consistently_across_all_surfaces() {
    let (router, _dir) = make_router().await;

    let (s, _, _) = post_json(
        &router,
        "/api/recommendations/edges",
        json!({
            "edges": [
                { "subject_id": "self-doc-99", "object_id": "self-doc-99", "title": "Self Leak", "is_public": true, "score": 0.99 },
                { "subject_id": "self-doc-99", "object_id": "norm-1", "title": "Norm 1", "is_public": true, "score": 0.85 },
                { "subject_id": "self-doc-99", "object_id": "norm-2", "title": "Norm 2", "is_public": true, "score": 0.80 },
                { "subject_id": "self-doc-99", "object_id": "norm-3", "title": "Norm 3", "is_public": true, "score": 0.75 },
                { "subject_id": "self-doc-99", "object_id": "norm-4", "title": "Norm 4", "is_public": true, "score": 0.70 },
                { "subject_id": "self-doc-99", "object_id": "top1-a", "title": "Top1 A", "is_public": true, "top1_pct": true, "score": 0.98 },
                { "subject_id": "self-doc-99", "object_id": "top1-b", "title": "Top1 B", "is_public": true, "top1_pct": true, "score": 0.96 },
                { "subject_id": "self-doc-99", "object_id": "top1-c", "title": "Top1 C", "is_public": true, "top1_pct": true, "score": 0.94 }
            ]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    // Unscoped /api/recommendations?viewer=outsider
    let (s, _, b) = get_req(&router, "/api/recommendations?viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let rec: Value = serde_json::from_slice(&b).unwrap();
    let item_ids: Vec<&str> = rec["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    let env_ids: Vec<&str> = rec["envelopes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    assert_eq!(item_ids.len(), 5);
    assert_eq!(env_ids.len(), 5);
    for forbidden in ["self-doc-99", "top1-b", "top1-c"] {
        assert!(!item_ids.contains(&forbidden), "items leaked {forbidden}");
        assert!(
            !env_ids.contains(&forbidden),
            "envelopes leaked {forbidden}"
        );
    }
    assert!(item_ids.contains(&"top1-a"));
    assert!(env_ids.contains(&"top1-a"));

    // /api/home/sidebar?viewer=outsider
    let (s, _, b) = get_req(&router, "/api/home/sidebar?viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let sb: Value = serde_json::from_slice(&b).unwrap();
    let sb_ids: Vec<&str> = sb["recommendations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    assert_eq!(sb_ids, env_ids);

    // SSR GET / (#region-discover)
    let (s, _, b) = get_req(&router, "/").await;
    assert_eq!(s, StatusCode::OK);
    let home_html = String::from_utf8(b).unwrap();
    assert!(home_html.contains("data-reco-id=\"top1-a\""));
    assert!(home_html.contains("data-reco-id=\"norm-1\""));
    assert!(!home_html.contains("data-reco-id=\"self-doc-99\""));
    assert!(!home_html.contains("data-reco-id=\"top1-b\""));
    assert!(!home_html.contains("data-reco-id=\"top1-c\""));
}

async fn make_persistent_router_in(dir: &std::path::Path) -> (Router, Arc<DefaultHomeState>) {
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
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "persist-test", dir.join("meta"))
            .await
            .unwrap(),
    );
    let state = AppState::new(
        store,
        None,
        "persist-node".to_owned(),
        tag_store,
        [19u8; 32],
        dir.join("identities.redb"),
    )
    .await
    .unwrap();
    let home = Arc::clone(&state.default_home);
    (create_router(state, WebSecurity::default()), home)
}

#[tokio::test]
async fn all_eight_route_state_namespaces_survive_appstate_drop_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[31u8; 32]);
    let pem = spki_pem(&key);
    let env_id: String;
    let d2_grant_id: String;
    let d2_pinned_hash: String;
    let game_id: String;

    // Boot #1: mutate all 8 route-state namespaces via real HTTP routes.
    {
        let (router, home) = make_persistent_router_in(dir.path()).await;

        // 1. viewers_media: stream open->push->finish, caption POST, bundle import, transport dispatch
        let (s, op, _) = post_json(
            &router,
            "/api/media/stream/open",
            json!({ "ceilingBytes": 65536 }),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let sid = op["streamId"].as_str().unwrap().to_owned();
        let (s, _, _) = post_json(
            &router,
            "/api/media/stream/push",
            json!({ "streamId": sid, "frameBase64": BASE64_STD.encode(b"frame-bytes-1") }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, fin, _) = post_json(
            &router,
            "/api/media/stream/finish",
            json!({ "streamId": sid }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fin["artifact"]["streamId"], "ms-1");

        let (s, _, _) = post_json(
            &router,
            "/api/media/captions/persisted-clip",
            json!({ "owner": "alice", "object_policy": ["alice", "bob"], "webvtt": "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nPersisted cue\n" }),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        let (s, disp, _) = post_json(
            &router,
            "/api/transport/dispatch",
            json!({
                "send_adapter": "id-mail-smtp",
                "recv_adapter": "id-fax-receive",
                "reply_route": "id://reply/persisted",
                "action": "read",
                "authenticated_sender": "alice",
                "cap_token": "cap-persisted-1"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        env_id = disp["envelope"]["id"].as_str().unwrap().to_owned();
        assert_eq!(env_id, "env-1");

        // 2. games_social: board game, IRC /join + message, phpBB board + topic
        let game_post = json!({
            "author": "alice",
            "package": { "hash": "pkg-h1", "version": "1.0" },
            "participants": [{ "author": "alice", "role": "white", "pubkey": pem }]
        });
        let (s, gp, _) = post_json(
            &router,
            "/api/boards/games/post",
            json!({ "post": game_post, "signature": sign_canonical_b64(&key, &game_post), "pubkey": pem }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        game_id = gp["id"].as_str().unwrap().to_owned();
        assert_eq!(game_id, "gp-1");

        let (s, _, _) = post_json(
            &router,
            "/api/irc/command",
            json!({ "channel": "#persist", "author": "alice", "text": "/join #persist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/irc/command",
            json!({ "channel": "#persist", "author": "alice", "cap_write": true, "text": "hello persisted irc" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/phpbb/board",
            json!({ "id": "persist-board", "name": "Persist Board" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/phpbb/topic",
            json!({ "object_id": "topic-p1", "board": "persist-board", "author": "alice", "title": "Persisted Topic", "body": "Durable body" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 3. social_feed: twitter profile+post+petname, instagram media+feed+reply, sticky+didit, proxy adapter+revoke
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/profile",
            json!({ "did": "did:plc:persist", "display_name": "SelfPersist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/petname",
            json!({ "viewer": "bob", "target_did": "did:plc:persist", "petname": "BobNamedAlice" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/post",
            json!({ "author": "alice", "body": "hello #durable" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let png_sha = sha256_hex(SAMPLE_1X1_PNG);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/media",
            json!({ "id": "ig-p1", "media_type": "image/png", "bytes_b64": BASE64_STD.encode(SAMPLE_1X1_PNG), "expected_hash": png_sha }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/feed",
            json!({ "id": "ig-feed-1", "author": "alice", "album_nest": "nest-persist", "caption": "Durable photo" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/feed/reply",
            json!({ "post_id": "ig-feed-1", "source_app": "irc", "author": "bob", "body": "Persisted reply" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/sticky-didit/expectation",
            json!({ "id": "exp-p1", "target_count": 1 }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let cbor_bytes = b"\xa1\x61a\x01";
        let rec_payload = json!({ "id": "rec-p1", "expectation_id": "exp-p1", "author": "alice", "raw_cbor_b64": BASE64_STD.encode(cbor_bytes) });
        let (s, _, _) = post_json(
            &router,
            "/api/sticky-didit/record",
            json!({
                "id": "rec-p1",
                "expectation_id": "exp-p1",
                "author": "alice",
                "raw_cbor_b64": BASE64_STD.encode(cbor_bytes),
                "pubkey": pem,
                "signature": sign_canonical_b64(&key, &rec_payload)
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/proxy/adapters",
            json!({
                "name": "zulip-persist",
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
        let (s, _, _) = post_json(
            &router,
            "/api/proxy/revoke",
            json!({ "token": "tok-revoked-persist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 4. knowledge: notion page, obsidian note, core-graph objects + collection
        let (s, _, _) = post_json(
            &router,
            "/api/notion/page",
            json!({ "id": "np-persist", "owner": "alice", "object_policy": "public", "title": "Persisted Notion" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/obsidian/notes/obs-persist",
            json!({ "content": "# Persisted Obsidian\n[[other]] #durable" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({
                "id": "cg-secret",
                "title": "Secret Persisted Target",
                "body": "Pinned Secret Body",
                "owner": "sec-ops",
                "object_policy": "private",
                "managers": ["sec-ops"],
                "nests": ["nest-sec", "nest-audit"],
                "version": "v1"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({
                "id": "cg-outer",
                "title": "Outer Public Note",
                "body": "Embeds [[cg-secret]]",
                "owner": "alice",
                "object_policy": "public",
                "inner_embeds": [{ "link_id": "l-p", "target_id": "cg-secret", "kind": "snapshot" }]
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 5. interchange: object + event
        let (s, _, _) = post_json(
            &router,
            "/api/interchange/object",
            json!({ "id": "ic-pub", "namespace": "ns1", "title": "IC Pub", "body": "Hello IC", "owner": "alice", "object_policy": "public" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": "ic-pub", "refs": ["ic-missing-closure"] }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 6. talk_collab: talk-page version (tuple-key map!), server talk post (dual-namespace!), jira link, mindmap, d2 grant + revoke
        let ver_payload = json!({
            "domain": "id.changelog-entry/v1",
            "object_id": "tp-obj",
            "version_id": "v2",
            "succeeds": "v1",
            "author": "alice",
            "summary": "Persist v2"
        });
        let (s, _, _) = post_json(
            &router,
            "/api/talk-page/version",
            json!({
                "object_id": "tp-obj",
                "version_id": "v2",
                "succeeds": "v1",
                "author": "alice",
                "role": "maintainer",
                "summary": "Persist v2",
                "signature": sign_canonical_b64(&key, &ver_payload),
                "pubkey": pem
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/talk/post",
            json!({ "object_id": "talk-auto-doc", "pinned_version": "v1", "author": "alice", "body": "Persisted server talk" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/collab/jira/link",
            json!({ "from": "P-1", "to": "P-2" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/collab/mindmap/reparent",
            json!({ "node": "child-1", "new_parent": "root-1" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, gr, _) = post_json(
            &router,
            "/api/d2/grant",
            json!({
                "mode": "snapshot",
                "grantor_role": "manager",
                "window_days": 3,
                "note_id": "cg-outer",
                "object_id": "cg-secret",
                "grantor": "sec-ops",
                "recipient_id": "viewer-p"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        d2_grant_id = gr["grant_id"].as_str().unwrap().to_owned();
        d2_pinned_hash = gr["pinned_hash"].as_str().unwrap().to_owned();
        let (s, _, _) = post_json(
            &router,
            "/api/d2/revoke",
            json!({ "grant_id": d2_grant_id }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 7. layout_caps: workspace preset, synced draft, D3 stream reply
        let (s, _, _) = post_json(
            &router,
            "/api/layout/workspace",
            json!({ "page_id": "ws-persist", "preset": "id_default_home" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/drafts/sync",
            json!({ "docId": "draft-persist", "content": "Offline draft content" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/stream/reply",
            json!({ "target": "st-1", "source_app": "irc", "author": "alice", "body": "D3 persisted reply" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 8. d5_graph: dataset ingest
        let (s, _, _) = post_json(
            &router,
            "/api/graph/dataset",
            json!({
                "objects": [
                    { "id": "g-root", "kind": "note", "label": "Persisted Graph Root", "author": "alice" },
                    { "id": "g-leaf", "kind": "note", "label": "Persisted Graph Leaf", "author": "bob" }
                ],
                "links": [
                    { "id": "g-lnk-1", "verb": "reply", "source": "g-leaf", "target": "g-root", "author": "bob" }
                ]
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        assert!(home.store().unwrap().verify_journal().unwrap() >= 20);
    }

    // Boot #2: completely fresh AppState over the SAME tempdir.
    {
        let (router, home) = make_persistent_router_in(dir.path()).await;
        assert!(home.store().unwrap().verify_journal().unwrap() >= 20);

        // 1. viewers_media readback + non-colliding next IDs
        let (s, _, b) = get_req(&router, "/api/media/artifacts").await;
        assert_eq!(s, StatusCode::OK);
        let arts: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(arts["artifacts"][0]["streamId"], "ms-1");
        let (s, op2, _) = post_json(&router, "/api/media/stream/open", json!({})).await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(op2["streamId"], "ms-2");
        let (s, _, b) = get_req(&router, "/api/media/captions/persisted-clip?viewer=bob").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted cue"));
        let (s, rec, _) = post_json(
            &router,
            "/api/transport/receive",
            json!({ "envelope_id": env_id }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rec["authenticated_sender"], "alice");

        // 2. games_social readback + non-colliding next gp-2
        let (s, _, b) = get_req(&router, &format!("/api/boards/games/{game_id}")).await;
        assert_eq!(s, StatusCode::OK);
        let gm: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(gm["id"], "gp-1");
        let (s, _, b) = get_req(&router, "/api/irc/view?channel=%23persist").await;
        assert_eq!(s, StatusCode::OK);
        let irc: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(irc["messages"][0]["text"], "hello persisted irc");
        let (s, _, b) = get_req(&router, "/api/phpbb/view?topic_id=topic-p1").await;
        assert_eq!(s, StatusCode::OK);
        let ph: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(ph["topic"]["title"], "Persisted Topic");

        // 3. social_feed readback: Petnames replay, binary PNG, raw CBOR, feed+reply, revoked proxy token
        let (s, _, b) = get_req(
            &router,
            "/api/twitter/profile?viewer=bob&did=did:plc:persist",
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let prof: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(prof["self_claimed_name"], "SelfPersist");
        assert_eq!(prof["rendered_name"], "BobNamedAlice");
        assert_eq!(prof["is_petname"], true);

        let (s, _, b) = get_req(&router, "/api/instagram/media/ig-p1").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, SAMPLE_1X1_PNG);
        let (s, _, b) = get_req(&router, "/api/instagram/feed?album_nest=nest-persist").await;
        assert_eq!(s, StatusCode::OK);
        let igf: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(igf["posts"][0]["caption"], "Durable photo");
        assert_eq!(igf["posts"][0]["replies"][0]["body"], "Persisted reply");

        let (s, _, b) = get_req(&router, "/api/sticky-didit/records/rec-p1/raw").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, b"\xa1\x61a\x01");

        let (s, inb, _) = post_json(
            &router,
            "/api/proxy/inbound",
            json!({ "adapter_name": "zulip-persist", "envelope": { "revocation_token": "tok-revoked-persist" } }),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(inb["error"], "revoked_at_receipt");

        // 4. knowledge readback (including ensure_core_graph_doc dual-namespace write!)
        let (s, _, b) = get_req(&router, "/api/notion/page?id=np-persist&actor=bob").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted Notion"));
        let (s, _, b) = get_req(&router, "/api/obsidian/notes/obs-persist").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted Obsidian"));
        let (s, _, b) = get_req(
            &router,
            "/api/core-graph/object?id=talk-auto-doc&viewer=alice",
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("talk-auto-doc"));

        // 5. interchange readback (R11 closure still refuses missing ref)
        let nat_dir = tempfile::tempdir().unwrap();
        let (s, j_nat, _) = post_json(
            &router,
            "/api/interchange/native-export",
            json!({ "actor": "alice", "out_dir": nat_dir.path().to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j_nat["error"], "access_closure_refused");

        // 6. talk_collab readback (tuple-key versions, jira cycle, mindmap cycle, revoked D2 grant, monotonic talk-2)
        let (s, _, b) = get_req(
            &router,
            "/api/talk-page/view?object_id=tp-obj&version_id=v2",
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let tpv: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(tpv["changelog"][0]["version_id"], "v2");

        let (s, cyc, _) = post_json(
            &router,
            "/api/collab/jira/link",
            json!({ "from": "P-2", "to": "P-1" }),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);
        assert_eq!(cyc["error"], "dag_cycle_detected");

        let (s, mcyc, _) = post_json(
            &router,
            "/api/collab/mindmap/reparent",
            json!({ "node": "root-1", "new_parent": "child-1" }),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);
        assert_eq!(mcyc["error"], "mindmap_cycle_detected");

        let (s, _, b) = get_req(
            &router,
            &format!("/api/d2/render?note=cg-outer&viewer=viewer-p&grant_id={d2_grant_id}&pinned_hash={d2_pinned_hash}"),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let d2r: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(d2r["transclusions"][0]["state"], "unavailable");

        let (s, tp2, _) = post_json(
            &router,
            "/api/talk/post",
            json!({ "object_id": "talk-auto-doc", "author": "alice", "body": "second post" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(tp2["post"]["id"], "talk-2");

        // 7. layout_caps readback
        let (s, _, b) = get_req(&router, "/api/drafts/sync?docId=draft-persist").await;
        assert_eq!(s, StatusCode::OK);
        let dr: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(dr["content"], "Offline draft content");
        let (s, _, b) = get_req(&router, "/api/stream").await;
        assert_eq!(s, StatusCode::OK);
        let st_json: Value = serde_json::from_slice(&b).unwrap();
        let st1 = st_json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "st-1")
            .unwrap();
        assert_eq!(st1["replies"][0]["body"], "D3 persisted reply");

        // 8. d5_graph readback
        let (s, fr, _) = post_json(
            &router,
            "/api/graph/frame",
            json!({ "viewer": "anon", "focus": "g-root", "radius": 2 }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fr["focus"], "g-root");
        assert_eq!(fr["nodes"].as_array().unwrap().len(), 2);

        assert!(home.store().unwrap().verify_journal().unwrap() >= 22);
    }
}

#[tokio::test]
async fn route_state_schema_mismatch_falls_back_gracefully_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir
        .path()
        .join(id_store::default_home_store::DEFAULT_HOME_STORE_FILE_NAME);
    {
        let home = DefaultHomeState::open(db_path.clone(), None).await.unwrap();
        let store = home.store().unwrap();
        store.save_route_state("layout_caps", b"not-json").unwrap();
        store
            .save_route_state("d5_graph", br#"{"objects":12345}"#)
            .unwrap();
    }
    // Reopen must succeed cleanly without panicking and initialize empty defaults.
    let reopened = DefaultHomeState::open(db_path, None).await.unwrap();
    assert!(reopened.store().unwrap().verify_journal().unwrap() >= 3);
}

#[tokio::test]
async fn ephemeral_default_home_creates_zero_default_home_db_file() {
    let dir = tempfile::tempdir().unwrap();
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
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "eph-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let (routers, _surface) = id_web::web_routers_with_surface(
        store,
        None,
        "eph-node".to_owned(),
        tag_store,
        [29u8; 32],
        dir.path().join("identities.redb"),
        vec![WebSecurity::default()],
        None,
        false,
        None,
        vec![None],
        None,
        id_web::SeitanState::default(),
        None,
        None,
        None,
        None,
        None,
        true,
    )
    .await
    .unwrap();
    let router = routers.into_iter().next().unwrap();

    // Mutate across namespaces under ephemeral_default_home = true.
    let (s, _, _) = post_json(
        &router,
        "/api/drafts/sync",
        json!({ "docId": "eph-doc", "content": "ram only" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/twitter/profile",
        json!({ "did": "did:plc:eph", "display_name": "Ephemeral" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/graph/dataset",
        json!({ "objects": [{ "id": "e1", "kind": "note", "label": "E", "author": "a" }] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let dh_db = dir
        .path()
        .join(id_store::default_home_store::DEFAULT_HOME_STORE_FILE_NAME);
    assert!(
        !dh_db.exists(),
        "ephemeral_default_home must NEVER create .default-home.redb on disk"
    );
}

#[tokio::test]
async fn clean_boot_zero_seeds_and_new_c5_r2_crud_routes_enforce_acls_and_validation() {
    let (router, _dir) = make_router().await;

    // 1. Zero pre-seeded fixtures across all domains on fresh boot:
    let (s, _, b) = get_req(&router, "/api/graph").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let g_err: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(g_err["error"], "focus_unavailable");

    let (s, _, _) = get_req(&router, "/api/media/captions/clip-1?viewer=alice").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, b) = get_req(&router, "/api/twitter/profile?did=did:plc:alice").await;
    assert_eq!(s, StatusCode::OK);
    let tw_p: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(tw_p["self_claimed_name"], "did:plc:alice");

    let (s, _, b) = get_req(&router, "/api/instagram/feed").await;
    assert_eq!(s, StatusCode::OK);
    let ig_f: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(ig_f["posts"].as_array().unwrap().len(), 0);

    let (s, _, _) = get_req(&router, "/api/core-graph/object?id=priv-doc&viewer=bob").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, _) = get_req(&router, "/api/obsidian/notes/note-17070").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, j_ssh, _) = post_json(
        &router,
        "/api/ssh-viewer/connect",
        json!({ "presentedFingerprint": "SHA256:anything" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j_ssh["error"], "ssh_host_key_unconfigured");

    // 2. Validation & ACL enforcement on new C5-R2 routes:
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "../escape", "title": "bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_id");

    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "owned-1", "owner": "alice", "title": "Owned" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "owned-1", "actor": "bob", "title": "Hijack" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    let (s, j, _) = post_json(
        &router,
        "/api/media/captions/bad-vtt",
        json!({ "webvtt": "NOT-A-VTT" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_webvtt");

    let (s, _, _) = post_json(
        &router,
        "/api/media/captions/own-cap",
        json!({ "owner": "alice", "webvtt": "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nPrivate\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    // Default object_policy is private -> bob is denied, alice is allowed, bob cannot overwrite.
    let (s, _, _) = get_req(&router, "/api/media/captions/own-cap?viewer=bob").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = get_req(&router, "/api/media/captions/own-cap?viewer=alice").await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/media/captions/own-cap",
        json!({ "actor": "bob", "webvtt": "WEBVTT\n\nHijack\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    let (s, j, _) = post_json(
        &router,
        "/api/twitter/profile",
        json!({ "did": "   ", "display_name": "x" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_profile");

    let (s, j, _) = post_json(&router, "/api/proxy/revoke", json!({ "token": "   " })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_token");

    let (s, j, _) = post_json(
        &router,
        "/api/instagram/feed/reply",
        json!({ "post_id": "missing-post", "body": "hi" }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(j["error"], "post_not_found");

    let (s, j, _) = post_json(
        &router,
        "/api/graph/dataset",
        json!({ "objects": [{ "id": "   ", "kind": "note", "label": "bad", "author": "a" }] }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_id");
}

#[tokio::test]
async fn interchange_validation_transitive_r11_anon_default_and_core_graph_acl_regressions() {
    let (router, _dir) = make_router().await;

    // 1. POST /api/interchange/object rejects control chars ("\n", "\r", "\0") and "."
    for bad_id in ["ok\ninjected: true", "ok\rinjected", "ok\0null", "."] {
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/object",
            json!({ "id": bad_id, "owner": "alice", "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "expected 400 for id {bad_id:?}");
        assert_eq!(j["error"], "invalid_id");
    }
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "valid-att-holder",
            "owner": "alice",
            "attachment": { "name": "bad\natt.txt", "body": "x" }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_attachment_name");

    // 2. POST /api/interchange/event rejects traversal/null/control/empty/'.' and >128-char IDs in object_id & refs
    let overlong = "x".repeat(129);
    for bad in [
        "../escape",
        "a/b",
        "a\\b",
        "..",
        ".",
        "foo\0bar",
        "ok\ninjected",
        "",
        "   ",
        overlong.as_str(),
    ] {
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": bad, "refs": [] }),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::BAD_REQUEST,
            "expected 400 invalid_object_id for {bad:?}"
        );
        assert_eq!(j["error"], "invalid_object_id");

        let (s, j, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": "valid-ev-obj", "refs": [bad] }),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::BAD_REQUEST,
            "expected 400 invalid_ref for {bad:?}"
        );
        assert_eq!(j["error"], "invalid_ref");
    }

    // 3. 2-hop R11 transitive closure (`pub-a -> pub-b -> sec-1`) fails closed with 0 files written!
    for obj in [
        json!({ "id": "pub-only", "owner": "alice", "object_policy": "public", "title": "Isolated Public" }),
        json!({ "id": "pub-a", "owner": "alice", "object_policy": "public", "title": "Public A" }),
        json!({ "id": "pub-b", "owner": "alice", "object_policy": "public", "title": "Public B" }),
        json!({ "id": "sec-1", "owner": "bob", "object_policy": "private", "title": "SECRET-HOP-2", "body": "TOP-SECRET" }),
    ] {
        let (s, _, _) = post_json(&router, "/api/interchange/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }
    // Insert 2nd hop BEFORE 1st hop to prove fixed-point iteration is order-independent.
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/event",
        json!({ "object_id": "pub-b", "refs": ["sec-1"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/event",
        json!({ "object_id": "pub-a", "refs": ["pub-b", " pub-b "] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let out_2hop = tempfile::tempdir().unwrap();
    let (s, j, txt) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({
            "actor": "alice",
            "out_dir": out_2hop.path().to_str().unwrap(),
            "object_ids": ["pub-a"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_closure_refused");
    assert!(!txt.contains("SECRET-HOP-2"));
    assert_eq!(
        std::fs::read_dir(out_2hop.path()).unwrap().count(),
        0,
        "2-hop R11 refusal must write 0 files"
    );

    // Positive control: isolated public object succeeds when explicitly scoped.
    let out_pub = tempfile::tempdir().unwrap();
    let (s, j_pub, _) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({
            "actor": "alice",
            "out_dir": out_pub.path().to_str().unwrap(),
            "object_ids": ["pub-only"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_pub["archive"]["objects"].as_array().unwrap().len(), 1);
    assert!(out_pub.path().join("native-archive.json").exists());

    // 4. Omitted / whitespace actor on export & native-export defaults fail-closed to "anon"
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "alice-priv",
            "owner": "alice",
            "object_policy": "private",
            "title": "ALICE-PRIVATE-ONLY",
            "body": "DO-NOT-LEAK-TO-ANON"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    for actor_field in [None, Some(""), Some("   ")] {
        let exp_dir = tempfile::tempdir().unwrap();
        let mut payload = json!({
            "out_dir": exp_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        });
        if let Some(a) = actor_field {
            payload["actor"] = Value::String(a.to_owned());
        }
        let (s, j_exp, txt_exp) = post_json(&router, "/api/interchange/export", payload).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(j_exp["manifest"]["exported"].as_array().unwrap().len(), 0);
        assert!(!txt_exp.contains("ALICE-PRIVATE-ONLY"));
        assert!(!txt_exp.contains("DO-NOT-LEAK-TO-ANON"));

        let nat_dir = tempfile::tempdir().unwrap();
        let mut nat_payload = json!({
            "out_dir": nat_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        });
        if let Some(a) = actor_field {
            nat_payload["actor"] = Value::String(a.to_owned());
        }
        let (s, j_nat, _) = post_json(&router, "/api/interchange/native-export", nat_payload).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j_nat["error"], "access_closure_refused");
        assert_eq!(std::fs::read_dir(nat_dir.path()).unwrap().count(), 0);
    }
    // Also verify unscoped native-export with omitted actor fails closed on private objects
    let nat_all_dir = tempfile::tempdir().unwrap();
    let (s, j_nat_all, _) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({ "out_dir": nat_all_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j_nat_all["error"], "access_closure_refused");
    assert_eq!(std::fs::read_dir(nat_all_dir.path()).unwrap().count(), 0);
    // Positive control: explicit actor="alice" exports alice-priv
    let alice_exp_dir = tempfile::tempdir().unwrap();
    let (s, j_alice, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({
            "actor": "alice",
            "out_dir": alice_exp_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_alice["manifest"]["exported"].as_array().unwrap().len(), 1);
    assert_eq!(
        j_alice["manifest"]["exported"][0]["export_id"],
        "alice-priv"
    );

    // 5. POST /api/core-graph/object rejects empty/whitespace id & /api/core-graph/collection enforces overwrite ACL
    for empty_id in ["", "   "] {
        let (s, j, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({ "id": empty_id, "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_id");

        let (s, j, _) = post_json(
            &router,
            "/api/core-graph/collection",
            json!({ "id": empty_id, "owner": "bob" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_id");
    }

    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-sec",
            "owner": "bob",
            "managers": ["bob", "carol"],
            "members": ["m1"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Non-owner / omitted actor overwrite MUST fail closed with 403 write_forbidden
    for bad_actor in [None, Some("mallory"), Some("   ")] {
        let mut req = json!({ "id": "col-sec", "owner": "mallory", "members": ["hijacked"] });
        if let Some(a) = bad_actor {
            req["actor"] = Value::String(a.to_owned());
        }
        let (s, j, _) = post_json(&router, "/api/core-graph/collection", req).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j["error"], "write_forbidden");
    }
    // Owner & manager overwrite succeeds
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-sec",
            "owner": "bob",
            "actor": "carol",
            "managers": ["bob", "carol"],
            "members": ["m1", "m2"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

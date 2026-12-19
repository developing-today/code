#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::HostAttestation;
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::default_home::DefaultHomeState;
use crate::default_home_routes::apps_common::unix_now_ms;
use crate::{AppState, WebSecurity, create_router};

async fn build_state_at(dir: &std::path::Path) -> AppState {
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
        id_store::tags::TagStore::init_in(&docs, "hosting-pool-test", dir.join("meta"))
            .await
            .unwrap(),
    );
    let mut state = AppState::new(
        store,
        None,
        "test-hosting-node".to_owned(),
        tag_store,
        [11u8; 32],
        dir.join("identities.redb"),
    )
    .await
    .unwrap();
    state.default_home = Arc::new(
        DefaultHomeState::open(dir.join("default-home.redb"), None)
            .await
            .unwrap(),
    );
    state
}

async fn send_json(
    router: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = if let Some(payload) = body {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&payload).unwrap()))
            .unwrap()
    } else {
        Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .unwrap()
    };
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024).await.unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    (status, val)
}

#[tokio::test]
async fn hosting_pool_routes_round_trip_fail_closed_and_persist_across_restart() {
    let dir = tempfile::tempdir().unwrap();

    // --- Boot 1: host LAN game, route player, trigger sync custody, attest cross-host ---
    {
        let state = build_state_at(dir.path()).await;
        let router = create_router(state, WebSecurity::default());

        // Fail-closed on cleartext remote relay URL -> 400.
        let (bad_status, bad_body) = send_json(
            &router,
            "POST",
            "/api/hosting/lan/host",
            Some(json!({
                "app_id": "chess",
                "relay_urls": ["http://evil.remote.example:3340"]
            })),
        )
        .await;
        assert_eq!(bad_status, StatusCode::BAD_REQUEST);
        assert_eq!(bad_body["error"], "invalid_relay_url");

        // Host valid pinned LAN game -> 201 Created.
        let (status, hosted) = send_json(
            &router,
            "POST",
            "/api/hosting/lan/host",
            Some(json!({
                "app_id": "chess",
                "world_id": "world-web-chess",
                "title": "Web LAN Chess",
                "max_players": 2,
                "relay_urls": ["https://relay.community.example:3340"],
                "lan_addrs": ["192.168.1.99:4433"],
                "shape": "community-hub",
                "persistence": "pinned",
                "ttl_secs": 3600
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(
            hosted["ticket_uri"]
                .as_str()
                .unwrap()
                .starts_with("id-ticket://v2/")
        );

        // Route a player onto the hosted instance.
        let (route_status, route_body) = send_json(
            &router,
            "POST",
            "/api/hosting/pool/route",
            Some(json!({ "app_id": "chess", "role": "player" })),
        )
        .await;
        assert_eq!(route_status, StatusCode::OK);
        assert_eq!(route_body["route"]["target"], "local_instance");

        // Scale + attempt idle drain -> pinned instance survives!
        let (scale_status, scaled) = send_json(
            &router,
            "POST",
            "/api/hosting/pool/scale",
            Some(json!({
                "app_id": "chess",
                "drain_idle": true,
                "idle_advance_ms": 9_999_999
            })),
        )
        .await;
        assert_eq!(scale_status, StatusCode::OK);
        assert_eq!(scaled["remaining_instances"], 1);

        // Trigger custody sync with backup manifest -> retained-until verbatim!
        let manifest_hex = "ab".repeat(32);
        let (sync_status, synced) = send_json(
            &router,
            "POST",
            "/api/hosting/sync/trigger",
            Some(json!({
                "backup_manifest_hex": manifest_hex,
                "ack_peer": "central-hosted",
                "retain_until_ms": u64::MAX - 10
            })),
        )
        .await;
        assert_eq!(sync_status, StatusCode::OK);
        assert_eq!(synced["record"]["state"], "retained-until");
        assert_eq!(synced["summary"]["retained-until"], 1);

        // Cross-host attestation: forged signature WITH pin_host_label refused with 403
        // AND must NOT poison the trust store with a leaked pin.
        let now = unix_now_ms();
        let host_key = SigningKey::from_bytes(&[33u8; 32]);
        let valid_att = HostAttestation::sign(
            &host_key,
            "world-remote-b",
            1,
            [5u8; 32],
            true,
            now.saturating_sub(1_000),
            60_000,
        )
        .unwrap();
        let mut forged_att = valid_att.clone();
        forged_att.signature[0] ^= 0xff;
        let (forged_status, _) = send_json(
            &router,
            "POST",
            "/api/hosting/multi-node/attest",
            Some(json!({
                "attestation": forged_att,
                "pin_host_label": "remote-host-b"
            })),
        )
        .await;
        assert_eq!(forged_status, StatusCode::FORBIDDEN);

        // Sending the valid attestation WITHOUT pin_host_label MUST still fail with 403
        // because the rejected forged request did NOT pin host_key!
        let (unpinned_status, _) = send_json(
            &router,
            "POST",
            "/api/hosting/multi-node/attest",
            Some(json!({
                "attestation": valid_att
            })),
        )
        .await;
        assert_eq!(unpinned_status, StatusCode::FORBIDDEN);

        // Explicitly pinning on the valid signed attestation succeeds -> 200.
        let (attest_status, att_resp) = send_json(
            &router,
            "POST",
            "/api/hosting/multi-node/attest",
            Some(json!({
                "attestation": valid_att,
                "pin_host_label": "remote-host-b"
            })),
        )
        .await;
        assert_eq!(attest_status, StatusCode::OK);
        assert_eq!(att_resp["world_id"], "world-remote-b");
    }

    // --- Boot 2 (cold restart from DefaultHomeStore): verify full state persisted! ---
    {
        let state = build_state_at(dir.path()).await;
        let router = create_router(state, WebSecurity::default());

        let (lan_status, lan_games) =
            send_json(&router, "GET", "/api/hosting/lan/games", None).await;
        assert_eq!(lan_status, StatusCode::OK);
        assert_eq!(lan_games["count"], 1);
        assert_eq!(lan_games["games"][0]["world_id"], "world-web-chess");

        let (pool_status, pool_inst) =
            send_json(&router, "GET", "/api/hosting/pool/instances", None).await;
        assert_eq!(pool_status, StatusCode::OK);
        assert_eq!(pool_inst["count"], 1);

        let (custody_status, custody) =
            send_json(&router, "GET", "/api/hosting/sync/custody", None).await;
        assert_eq!(custody_status, StatusCode::OK);
        assert_eq!(custody["summary"]["retained-until"], 1);

        let (sess_status, sessions) =
            send_json(&router, "GET", "/api/hosting/multi-node/sessions", None).await;
        assert_eq!(sess_status, StatusCode::OK);
        assert_eq!(sessions["world_count"], 1);
        assert_eq!(sessions["attestation_count"], 1);
    }
}

#[tokio::test]
async fn hosting_pool_enforces_unique_ids_pinned_capacity_and_sync_400_atomicity() {
    let dir = tempfile::tempdir().unwrap();
    let state = build_state_at(dir.path()).await;
    let router = create_router(state, WebSecurity::default());

    // 1. Two hosted chess games receive distinct monotonic instance IDs.
    let (s1, g1) = send_json(
        &router,
        "POST",
        "/api/hosting/lan/host",
        Some(json!({
            "app_id": "chess",
            "persistence": "autosaved"
        })),
    )
    .await;
    let (s2, g2) = send_json(
        &router,
        "POST",
        "/api/hosting/lan/host",
        Some(json!({
            "app_id": "chess",
            "persistence": "autosaved"
        })),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED);
    assert_eq!(s2, StatusCode::CREATED);
    assert_eq!(g1["instance"]["instance_id"], "chess-inst-0001");
    assert_eq!(g2["instance"]["instance_id"], "chess-inst-0002");

    // 2. Hosting 16 PinnedPermanent instances of `overflow-game` succeeds; 17th fails closed with 409,
    //    and `/pool/scale` with idle drain NEVER drops any PinnedPermanent instance!
    for idx in 0..16 {
        let (st, body) = send_json(
            &router,
            "POST",
            "/api/hosting/lan/host",
            Some(json!({
                "app_id": "overflow-game",
                "world_id": format!("world-ov-{idx}"),
                "persistence": "pinned"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "slot {idx} should succeed: {body}");
    }
    let (ov_status, ov_body) = send_json(
        &router,
        "POST",
        "/api/hosting/lan/host",
        Some(json!({
            "app_id": "overflow-game",
            "world_id": "world-ov-16",
            "persistence": "pinned"
        })),
    )
    .await;
    assert_eq!(ov_status, StatusCode::CONFLICT);
    assert_eq!(ov_body["error"], "pool_saturated");

    let (scale_status, scale_body) = send_json(
        &router,
        "POST",
        "/api/hosting/pool/scale",
        Some(json!({
            "app_id": "overflow-game",
            "drain_idle": true,
            "idle_advance_ms": 9_999_999
        })),
    )
    .await;
    assert_eq!(scale_status, StatusCode::OK);
    // The 2 idle autosaved chess games drained, while all 16 PinnedPermanent overflow-game instances survived!
    assert_eq!(scale_body["remaining_instances"], 16);

    // 3. `/api/hosting/sync/trigger` with past retain_until_ms returns 400 AND leaves `/sync/custody` untouched!
    let (bad_sync_status, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": "poison-sync-item",
            "payload": "hello",
            "ack_peer": "peer-1",
            "retain_until_ms": 1
        })),
    )
    .await;
    assert_eq!(bad_sync_status, StatusCode::BAD_REQUEST);

    // Also reject retain_until_ms without acceptance (no ack_peer) atomically!
    let (unaccepted_status, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": "unaccepted-sync-item",
            "payload": "hello",
            "retain_until_ms": u64::MAX - 10
        })),
    )
    .await;
    assert_eq!(unaccepted_status, StatusCode::BAD_REQUEST);

    let (custody_status, custody_body) =
        send_json(&router, "GET", "/api/hosting/sync/custody", None).await;
    assert_eq!(custody_status, StatusCode::OK);
    assert_eq!(custody_body["records"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn hosting_pool_sync_trigger_blocks_cross_kind_collisions_dual_fields_and_ack_refusals() {
    let dir = tempfile::tempdir().unwrap();
    let state = build_state_at(dir.path()).await;
    let router = create_router(state.clone(), WebSecurity::default());

    let find_record = |custody: &Value, id: &str| -> Value {
        custody["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|rec| rec["item_id"].as_str() == Some(id))
            .cloned()
            .unwrap()
    };

    // CK-1: 64-hex GraphEvent -> same 64-hex backup_manifest_hex WITH ack_peer -> 400 item_kind_mismatch.
    let id_a = "aa".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "item_id": id_a, "payload": "graph-event-a" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "backup_manifest_hex": id_a, "ack_peer": "host.example" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "item_kind_mismatch");

    // CK-2: 64-hex GraphEvent -> same 64-hex backup_manifest_hex WITHOUT ack_peer -> 400 item_kind_mismatch.
    let id_b = "bb".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "item_id": id_b, "payload": "graph-event-b" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "backup_manifest_hex": id_b })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "item_kind_mismatch");

    // CK-3: Accepted 64-hex GraphEvent -> same 64-hex backup_manifest_hex with ack_peer + retain_until_ms
    // MUST return 400 item_kind_mismatch AND leave persisted record untouched.
    let id_c = "cc".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": id_c,
            "payload": "graph-event-c",
            "ack_peer": "p2p-peer-1"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "backup_manifest_hex": id_c,
            "ack_peer": "rogue-backup-host",
            "retain_until_ms": u64::MAX - 10
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "item_kind_mismatch");

    // CK-4: Accepted 64-hex BackupManifest -> same 64-hex item_id with ack_peer + retain_until_ms
    // MUST return 400 item_kind_mismatch AND leave persisted record untouched.
    let id_d = "dd".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "backup_manifest_hex": id_d,
            "ack_peer": "backup-host-1"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": id_d,
            "payload": "spoofed-graph",
            "ack_peer": "rogue-p2p",
            "retain_until_ms": u64::MAX - 10
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "item_kind_mismatch");

    // CK-5: Pending 64-hex GraphEvent -> same 64-hex backup_manifest_hex with ack_peer + retain_until_ms
    // MUST return 400 item_kind_mismatch (not incidental invalid_retention) and stay Pending.
    let id_e = "ee".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "item_id": id_e, "payload": "graph-event-e" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "backup_manifest_hex": id_e,
            "ack_peer": "host.example",
            "retain_until_ms": u64::MAX - 10
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "item_kind_mismatch");

    // CK-6: Dual-field item_id + backup_manifest_hex -> 400 ambiguous_sync_item, neither item created.
    let id_f = "ff".repeat(32);
    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": "distinct-graph-id",
            "backup_manifest_hex": id_f
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "ambiguous_sync_item");

    // Verify all persisted custody records after CK-1..CK-6 are completely intact.
    let (st, custody) = send_json(&router, "GET", "/api/hosting/sync/custody", None).await;
    assert_eq!(st, StatusCode::OK);
    let records = custody["records"].as_array().unwrap();
    assert_eq!(records.len(), 5, "CK-6 must not create any record");
    assert!(
        records
            .iter()
            .all(|r| r["item_id"] != "distinct-graph-id" && r["item_id"] != id_f)
    );

    let rec_a = find_record(&custody, &id_a);
    assert_eq!(rec_a["kind"], "graph_event");
    assert_eq!(rec_a["state"], "pending");
    assert!(rec_a["peer_or_host"].is_null());

    let rec_b = find_record(&custody, &id_b);
    assert_eq!(rec_b["kind"], "graph_event");
    assert_eq!(rec_b["state"], "pending");
    assert!(rec_b["peer_or_host"].is_null());

    let rec_c = find_record(&custody, &id_c);
    assert_eq!(rec_c["kind"], "graph_event");
    assert_eq!(rec_c["state"], "accepted");
    assert_eq!(rec_c["peer_or_host"], "p2p-peer-1");
    assert!(rec_c["retained_until_ms"].is_null());

    let rec_d = find_record(&custody, &id_d);
    assert_eq!(rec_d["kind"], "backup_manifest");
    assert_eq!(rec_d["state"], "accepted");
    assert_eq!(rec_d["peer_or_host"], "backup-host-1");
    assert!(rec_d["retained_until_ms"].is_null());

    let rec_e = find_record(&custody, &id_e);
    assert_eq!(rec_e["kind"], "graph_event");
    assert_eq!(rec_e["state"], "pending");
    assert!(rec_e["peer_or_host"].is_null());

    // Fail-closed ack_refused check: mark an existing GraphEvent and BackupManifest as refused,
    // then verify POST /api/hosting/sync/trigger with ack_peer returns 400 ack_refused (not 200).
    let refused_ev_id = "12".repeat(32);
    let refused_manifest_id = "34".repeat(32);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "item_id": refused_ev_id, "payload": "to-be-refused" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({ "backup_manifest_hex": refused_manifest_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    {
        let mut hp = state
            .default_home
            .routes_state()
            .hosting_pool
            .inner
            .write()
            .unwrap();
        let mut coord_val = serde_json::to_value(&hp.sync_coordinator).unwrap();
        coord_val["records"][&refused_ev_id]["last_refusal"] = json!("forged: rejected");
        coord_val["records"][&refused_manifest_id]["last_refusal"] =
            json!("manifest_corrupt: rejected");
        hp.sync_coordinator = serde_json::from_value(coord_val).unwrap();
    }

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": refused_ev_id,
            "payload": "retry",
            "ack_peer": "p2p-peer-retry"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "ack_refused");

    let (st, body) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "backup_manifest_hex": refused_manifest_id,
            "ack_peer": "backup-host-retry"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "ack_refused");

    // Legitimate same-kind enqueue + ack + retain flows still succeed 200 OK and persist cleanly.
    let legit_ev = "56".repeat(32);
    let (st, ev_resp) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "item_id": legit_ev,
            "payload": "legit-graph-event",
            "ack_peer": "p2p-legit",
            "retain_until_ms": u64::MAX - 20
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ev_resp["record"]["kind"], "graph_event");
    assert_eq!(ev_resp["record"]["state"], "retained-until");
    assert_eq!(ev_resp["record"]["peer_or_host"], "p2p-legit");

    let legit_manifest = "78".repeat(32);
    let (st, m_resp) = send_json(
        &router,
        "POST",
        "/api/hosting/sync/trigger",
        Some(json!({
            "backup_manifest_hex": legit_manifest,
            "ack_peer": "backup-legit",
            "retain_until_ms": u64::MAX - 20
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(m_resp["record"]["kind"], "backup_manifest");
    assert_eq!(m_resp["record"]["state"], "retained-until");
    assert_eq!(m_resp["record"]["peer_or_host"], "backup-legit");

    // Cold restart check: persisted custody still preserves CK-3/CK-4 untouched & legit records retained!
    drop(router);
    drop(state);
    let restarted_state = build_state_at(dir.path()).await;
    let restarted_router = create_router(restarted_state, WebSecurity::default());
    let (st, restarted_custody) =
        send_json(&restarted_router, "GET", "/api/hosting/sync/custody", None).await;
    assert_eq!(st, StatusCode::OK);
    let persisted_graph_c = find_record(&restarted_custody, &id_c);
    assert_eq!(persisted_graph_c["kind"], "graph_event");
    assert_eq!(persisted_graph_c["state"], "accepted");
    assert_eq!(persisted_graph_c["peer_or_host"], "p2p-peer-1");
    assert!(persisted_graph_c["retained_until_ms"].is_null());

    let persisted_manifest_d = find_record(&restarted_custody, &id_d);
    assert_eq!(persisted_manifest_d["kind"], "backup_manifest");
    assert_eq!(persisted_manifest_d["state"], "accepted");
    assert_eq!(persisted_manifest_d["peer_or_host"], "backup-host-1");
    assert!(persisted_manifest_d["retained_until_ms"].is_null());

    let persisted_legit_ev = find_record(&restarted_custody, &legit_ev);
    assert_eq!(persisted_legit_ev["kind"], "graph_event");
    assert_eq!(persisted_legit_ev["state"], "retained-until");

    let persisted_legit_manifest = find_record(&restarted_custody, &legit_manifest);
    assert_eq!(persisted_legit_manifest["kind"], "backup_manifest");
    assert_eq!(persisted_legit_manifest["state"], "retained-until");
}

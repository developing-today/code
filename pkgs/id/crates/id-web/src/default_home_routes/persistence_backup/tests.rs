#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::default_home::DefaultHomeState;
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
        id_store::tags::TagStore::init_in(&docs, "persistence-backup-test", dir.join("meta"))
            .await
            .unwrap(),
    );
    let mut state = AppState::new(
        store,
        None,
        "test-persist-node".to_owned(),
        tag_store,
        [23_u8; 32],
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
    let bytes = to_bytes(resp.into_body(), 8 * 1024 * 1024).await.unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    (status, val)
}

#[tokio::test]
async fn persistence_autosave_replay_and_backup_routes_roundtrip_and_persist_cold_restart() {
    let dir = tempfile::tempdir().unwrap();
    let archive_bytes: Vec<u8>;
    let backup_id: String;

    // --- Boot 1: register instance, autosave (+ 409 conflict checks), replay, backup create/download ---
    {
        let state = build_state_at(dir.path()).await;
        let router = create_router(state, WebSecurity::default());

        let (st, created) = send_json(
            &router,
            "POST",
            "/api/instances",
            Some(json!({
                "instance_id": "web-chess-1",
                "app_id": "chess",
                "world_id": "world-chess-web",
                "policy": "autosaved",
                "write_lease_epoch": 2
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created["instance"]["instance_id"], "web-chess-1");

        // Autosave seq 1 at epoch 2 succeeds.
        let (st, cp1) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/autosave",
            Some(json!({
                "seq": 1,
                "tick": 10,
                "write_lease_epoch": 2,
                "state": "{\"turn\":1}",
                "milestone": false
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(cp1["seq"], 1);

        // Stale write_lease_epoch returns 409 Conflict with ZERO state mutation!
        let (st, err) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/autosave",
            Some(json!({
                "seq": 2,
                "tick": 20,
                "write_lease_epoch": 1,
                "state": "{\"turn\":999}"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["error"], "stale_write_lease_epoch");

        // Stale seq returns 409 Conflict with ZERO state mutation!
        let (st, err) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/autosave",
            Some(json!({
                "seq": 1,
                "tick": 20,
                "write_lease_epoch": 2,
                "state": "{\"turn\":999}"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["error"], "stale_checkpoint_seq");

        // Latest autosave is STILL untouched seq 1!
        let (st, latest) = send_json(
            &router,
            "GET",
            "/api/instances/web-chess-1/autosave/latest",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(latest["checkpoint"]["seq"], 1);
        assert_eq!(latest["state_utf8"], "{\"turn\":1}");

        // Promote to pinned_permanent.
        let (st, promoted) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/policy",
            Some(json!({
                "policy": "pinned_permanent",
                "reason": "league-final"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(promoted["instance"]["policy"]["kind"], "pinned_permanent");

        // Silent demotion without allow_demotion -> 409 Conflict!
        let (st, demote_err) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/policy",
            Some(json!({
                "policy": "autosaved",
                "reason": "try-silent"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(demote_err["error"], "demotion_not_authorized");

        // Record replay frames (frame 0 with keyframe, frame 1 delta + seal_segment).
        let (st, f0) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/replay/frame",
            Some(json!({
                "seq": 0,
                "tick": 5,
                "actor": "alice",
                "action": {"move": "e2e4"},
                "keyframe_state": "board-after-e4"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(f0["has_keyframe"], true);

        let f1_digest = crate::default_home_routes::apps_common::hex_encode(
            id_core::content_id::raw_content_id(b"board-after-e5").digest(),
        );
        let (st, f1) = send_json(
            &router,
            "POST",
            "/api/instances/web-chess-1/replay/frame",
            Some(json!({
                "seq": 1,
                "tick": 10,
                "actor": "bob",
                "action": {"move": "e7e5"},
                "post_state_blake3": f1_digest,
                "seal_segment": true
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(f1["segment"]["segment_seq"], 0);

        let (st, verified) = send_json(
            &router,
            "GET",
            "/api/instances/web-chess-1/replay/verify",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(verified["valid"], true);
        assert_eq!(verified["frame_count"], 2);

        let (st, seek) = send_json(
            &router,
            "GET",
            "/api/instances/web-chess-1/replay/seek?seq=1",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(seek["seek_plan"]["base_keyframe_seq"], 0);
        assert_eq!(seek["base_keyframe_utf8"], "board-after-e4");

        // Create online IDBUNDLE/2 backup and download its verified bytes.
        let (st, bkp) = send_json(
            &router,
            "POST",
            "/api/backup/create",
            Some(json!({ "backup_id": "web-bkp-001" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        backup_id = bkp["backup_id"].as_str().unwrap().to_owned();
        assert_eq!(backup_id, "web-bkp-001");

        let dl_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/backup/{backup_id}/download"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dl_resp.status(), StatusCode::OK);
        assert_eq!(
            dl_resp.headers().get("content-type").unwrap(),
            id_core::idbundle_v2::IDBUNDLE_V2_MEDIA_TYPE
        );
        archive_bytes = to_bytes(dl_resp.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec();

        // Tampered upload to /api/backup/verify fails closed (400 Bad Request).
        let mut tampered = archive_bytes.clone();
        let mid = tampered.len() / 2;
        tampered[mid] ^= 0xff;
        let bad_verify = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/backup/verify")
                    .body(Body::from(tampered.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_verify.status(), StatusCode::BAD_REQUEST);

        // Tampered upload to /api/backup/restore fails closed leaving live state intact!
        let bad_restore = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/backup/restore")
                    .body(Body::from(tampered))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_restore.status(), StatusCode::BAD_REQUEST);
    }

    // --- Boot 2: Cold restart from DefaultHomeStore verifies durable persistence ---
    {
        let state = build_state_at(dir.path()).await;
        let router = create_router(state, WebSecurity::default());

        let (st, list) = send_json(&router, "GET", "/api/instances", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(list["count"], 1);
        assert_eq!(list["instances"][0]["instance_id"], "web-chess-1");

        let (st, bkp_list) = send_json(&router, "GET", "/api/backup/list", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(bkp_list["count"], 1);
        assert_eq!(bkp_list["backups"][0]["backup_id"], backup_id);

        // Restore into a fresh ephemeral server with `?no_auto_pin=1` verifies sovereignty!
        let fresh_dir = tempfile::tempdir().unwrap();
        let fresh_state = build_state_at(fresh_dir.path()).await;
        let fresh_router = create_router(fresh_state, WebSecurity::default());

        let restore_resp = fresh_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/backup/restore?no_auto_pin=1")
                    .body(Body::from(archive_bytes))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(restore_resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &to_bytes(restore_resp.into_body(), 4 * 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["pinned_instances_demoted_to_autosaved"], 1);

        let (st, restored_inst) =
            send_json(&fresh_router, "GET", "/api/instances/web-chess-1", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(restored_inst["instance"]["policy"]["kind"], "auto_saved");
    }
}

#[tokio::test]
async fn persistence_routes_reject_traversal_empty_oversized_and_enforce_catalog_cap() {
    let dir = tempfile::tempdir().unwrap();
    let state = build_state_at(dir.path()).await;
    let router = create_router(state, WebSecurity::default());

    // 1. Path-traversal & unsafe instance_id / app_id rejected with 400 Bad Request.
    for bad_id in ["../escape", ".", "..", "a/b", r"a\b", " lead", ""] {
        let (st, body) = send_json(
            &router,
            "POST",
            "/api/instances",
            Some(json!({
                "instance_id": bad_id,
                "app_id": "chess",
                "policy": "autosaved"
            })),
        )
        .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "POST /api/instances should reject {bad_id:?}, got {body}"
        );
    }
    for bad_path in [
        "/api/instances/%2e%2e",
        "/api/instances/.",
        "/api/instances/..",
        "/api/instances/%2e%2e/autosave/latest",
    ] {
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(bad_path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "GET {bad_path} should return 400 Bad Request"
        );
    }

    // 2. Unsafe backup_id (".", "..", ".hidden") rejected with 400 Bad Request.
    for bad_bkp in [".", "..", ".hidden", "trail.", "../evil"] {
        let (st, _) = send_json(
            &router,
            "POST",
            "/api/backup/create",
            Some(json!({ "backup_id": bad_bkp })),
        )
        .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "should reject backup_id {bad_bkp:?}"
        );
    }
    let dl_dot = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/backup/./download")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_dot.status(), StatusCode::BAD_REQUEST);

    // 3. Create valid instance -> empty autosave returns 400; oversized autosave returns 413.
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/instances",
        Some(json!({
            "instance_id": "bounds-inst",
            "app_id": "chess",
            "policy": "autosaved",
            "write_lease_epoch": 1
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, err) = send_json(
        &router,
        "POST",
        "/api/instances/bounds-inst/autosave",
        Some(json!({
            "seq": 1,
            "tick": 1,
            "write_lease_epoch": 1,
            "state": ""
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"], "empty_payload");

    let oversized = "x".repeat(super::MAX_AUTOSAVE_PAYLOAD_BYTES + 1);
    let oversized_req = Request::builder()
        .method("POST")
        .uri("/api/instances/bounds-inst/autosave")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({
                "seq": 1,
                "tick": 1,
                "write_lease_epoch": 1,
                "state": oversized
            }))
            .unwrap(),
        ))
        .unwrap();
    let oversized_resp = router.clone().oneshot(oversized_req).await.unwrap();
    assert_eq!(oversized_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // Commit valid state, then verify truncated restore leaves live state 100% intact.
    let (st, _) = send_json(
        &router,
        "POST",
        "/api/instances/bounds-inst/autosave",
        Some(json!({
            "seq": 1,
            "tick": 1,
            "write_lease_epoch": 1,
            "state": "live-state-safe"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send_json(
        &router,
        "POST",
        "/api/backup/create",
        Some(json!({ "backup_id": "bkp-0" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let dl = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/backup/bkp-0/download")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let full = to_bytes(dl.into_body(), 16 * 1024 * 1024).await.unwrap();
    let truncated = full[..full.len() / 2].to_vec();
    let trunc_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/backup/restore")
                .body(Body::from(truncated))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trunc_resp.status(), StatusCode::BAD_REQUEST);
    let (st, still_live) = send_json(
        &router,
        "GET",
        "/api/instances/bounds-inst/autosave/latest",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(still_live["state_utf8"], "live-state-safe");

    // 4. Fill remaining catalog slots up to MAX_STORED_BACKUPS (32), then verify 33rd fails closed (507)!
    for idx in 1..super::MAX_STORED_BACKUPS {
        let (st, _) = send_json(
            &router,
            "POST",
            "/api/backup/create",
            Some(json!({ "backup_id": format!("bkp-{idx}") })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "backup {idx} should succeed");
    }
    let (st, cap_err) = send_json(
        &router,
        "POST",
        "/api/backup/create",
        Some(json!({ "backup_id": "bkp-overflow" })),
    )
    .await;
    assert_eq!(st, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(cap_err["error"], "backup_catalog_full");
    let (st, list) = send_json(&router, "GET", "/api/backup/list", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["count"], super::MAX_STORED_BACKUPS);
}

#[tokio::test]
async fn ephemeral_default_home_keeps_persistence_routes_isolated_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut state = build_state_at(dir.path()).await;
        // Switch DefaultHomeState to ephemeral mode (persistence = None).
        state.default_home = Arc::new(DefaultHomeState::new());
        let router = create_router(state, WebSecurity::default());

        let (st, _) = send_json(
            &router,
            "POST",
            "/api/instances",
            Some(json!({
                "instance_id": "eph-mem-only",
                "app_id": "chess",
                "policy": "autosaved"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // Reopen persistent DefaultHomeStore at dir -> must NOT contain `eph-mem-only`!
    let persistent_state = build_state_at(dir.path()).await;
    let persistent_router = create_router(persistent_state, WebSecurity::default());
    let (st, list) = send_json(&persistent_router, "GET", "/api/instances", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["count"], 0);
}

#[tokio::test]
async fn replay_initial_state_instances_summary_and_backup_delete() {
    let dir = tempfile::tempdir().unwrap();
    let deleted_backup_id: String;
    let kept_backup_id: String;

    {
        let state = build_state_at(dir.path()).await;
        let router = create_router(state, WebSecurity::default());

        let (st, _) = send_json(
            &router,
            "POST",
            "/api/instances",
            Some(json!({
                "instance_id": "replay-init-1",
                "app_id": "chess",
                "policy": "autosaved",
                "write_lease_epoch": 1
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        // Invalid initial_state_blake3 hex -> 400 invalid_digest.
        let (st, err) = send_json(
            &router,
            "POST",
            "/api/instances/replay-init-1/replay/frame",
            Some(json!({
                "tick": 1,
                "actor": "p1",
                "action": {"move": "e2e4"},
                "keyframe_state": "{\"board\":\"after-e4\"}",
                "initial_state_blake3": "not-hex"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(err["error"], "invalid_digest");

        // Mismatched initial_state + initial_state_blake3 -> 400 initial_state_mismatch.
        let (st, err) = send_json(
            &router,
            "POST",
            "/api/instances/replay-init-1/replay/frame",
            Some(json!({
                "tick": 1,
                "actor": "p1",
                "action": {"move": "e2e4"},
                "keyframe_state": "{\"board\":\"after-e4\"}",
                "initial_state": "{\"board\":\"start\"}",
                "initial_state_blake3": "0000000000000000000000000000000000000000000000000000000000000000"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(err["error"], "initial_state_mismatch");

        // Matching initial_state + initial_state_blake3 succeeds and anchors ReplayHeader.
        let init_json = "{\"board\":\"start\"}";
        let init_digest =
            crate::default_home_routes::apps_common::blake3_bytes(init_json.as_bytes());
        let init_hex = crate::default_home_routes::apps_common::hex_encode(&init_digest);
        let (st, f0) = send_json(
            &router,
            "POST",
            "/api/instances/replay-init-1/replay/frame",
            Some(json!({
                "tick": 1,
                "actor": "p1",
                "action": {"move": "e2e4"},
                "keyframe_state": "{\"board\":\"after-e4\"}",
                "initial_state": init_json,
                "initial_state_blake3": init_hex,
                "seal_segment": true
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(f0["frame_seq"], 0);

        let (st, replay) =
            send_json(&router, "GET", "/api/instances/replay-init-1/replay", None).await;
        assert_eq!(st, StatusCode::OK);
        let expected_bytes: Vec<u8> = init_digest.to_vec();
        let hdr_bytes: Vec<u8> = replay["header"]["initial_state_blake3"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| u8::try_from(v.as_u64().unwrap()).unwrap())
            .collect();
        assert_eq!(hdr_bytes, expected_bytes);

        let (st, verify) = send_json(
            &router,
            "GET",
            "/api/instances/replay-init-1/replay/verify",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(verify["valid"], true);

        // Save 2 autosaves and check default vs ?summary=1 listing.
        for (seq, tick) in [(1, 10), (2, 20)] {
            let (st, _) = send_json(
                &router,
                "POST",
                "/api/instances/replay-init-1/autosave",
                Some(json!({
                    "seq": seq,
                    "tick": tick,
                    "write_lease_epoch": 1,
                    "state": format!("{{\"tick\":{tick}}}")
                })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
        }

        let (st, plain_list) = send_json(&router, "GET", "/api/instances", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(plain_list["instances"][0].get("autosave_count").is_none());

        let (st, sum_list) = send_json(&router, "GET", "/api/instances?summary=1", None).await;
        assert_eq!(st, StatusCode::OK);
        let row = &sum_list["instances"][0];
        assert_eq!(row["autosave_count"], 2);
        assert_eq!(row["replay_frame_count"], 1);
        assert_eq!(row["replay_segment_count"], 1);
        assert_eq!(row["latest_checkpoint_seq"], 2);

        // Digest-only initial_state_blake3 (without initial_state) on a second instance.
        let (st, _) = send_json(
            &router,
            "POST",
            "/api/instances",
            Some(json!({ "instance_id": "replay-digest-only", "app_id": "checkers" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let digest_only_hex = "ab".repeat(32);
        let (st, _) = send_json(
            &router,
            "POST",
            "/api/instances/replay-digest-only/replay/frame",
            Some(json!({
                "tick": 0,
                "actor": "p1",
                "action": {"op": "init"},
                "keyframe_state": "{}",
                "initial_state_blake3": digest_only_hex
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, v2) = send_json(
            &router,
            "GET",
            "/api/instances/replay-digest-only/replay/verify",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v2["valid"], true);

        // Create two backups and exercise DELETE /api/backup/{id}.
        let (st, b1) = send_json(
            &router,
            "POST",
            "/api/backup/create",
            Some(json!({ "backup_id": "bk-del-1" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        deleted_backup_id = b1["backup_id"].as_str().unwrap().to_owned();

        let (st, b2) = send_json(
            &router,
            "POST",
            "/api/backup/create",
            Some(json!({ "backup_id": "bk-keep-2" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        kept_backup_id = b2["backup_id"].as_str().unwrap().to_owned();

        let (st, err) = send_json(&router, "DELETE", "/api/backup/..bad", None).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(err["error"], "invalid_backup_id");

        let (st, err) = send_json(&router, "DELETE", "/api/backup/does-not-exist", None).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["error"], "backup_not_found");

        let (st, del) = send_json(
            &router,
            "DELETE",
            &format!("/api/backup/{deleted_backup_id}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(del["deleted"], true);
        assert_eq!(del["backup_id"], deleted_backup_id);

        // Deleting twice returns 404.
        let (st, err) = send_json(
            &router,
            "DELETE",
            &format!("/api/backup/{deleted_backup_id}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["error"], "backup_not_found");
    }

    // Cold restart check: deleted backup stays deleted, kept backup remains.
    let state = build_state_at(dir.path()).await;
    let router = create_router(state, WebSecurity::default());
    let (st, list) = send_json(&router, "GET", "/api/backup/list", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["count"], 1);
    assert_eq!(list["backups"][0]["backup_id"], kept_backup_id);
}

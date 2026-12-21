#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use futures::StreamExt;
use id_web::world_ws::{WorldWebState, world_http_routes};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use iroh_blobs::Hash;
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;

async fn post(router: &Router, frame: Value) {
    let response = router
        .clone()
        .oneshot(
            Request::post("/id/session/starter.test")
                .header("content-type", "application/json")
                .body(Body::from(frame.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let response: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(response["ended"], false, "{response}");
}

async fn frames_through_plain_view(
    stream: &mut axum::body::BodyDataStream,
    pending: &mut Vec<u8>,
    expected: &str,
) -> Vec<Value> {
    // A POST's quiet-window response can precede a later view. The held
    // session's SSE stream is the ordered output log across both requests.
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Vec::new();
        loop {
            while let Some(newline) = pending.iter().position(|&byte| byte == b'\n') {
                let line: Vec<_> = pending.drain(..=newline).collect();
                let line = std::str::from_utf8(&line).unwrap().trim_end();
                let Some(data) = line.strip_prefix("data:") else {
                    continue; // sequence ids, separators and keepalives
                };
                let frame: Value = serde_json::from_str(data.trim_start()).unwrap();
                let matched = frame["type"] == "view" && frame["data"] == expected;
                if matched {
                    assert!(frame.get("surface").is_none(), "{frame}");
                }
                frames.push(frame);
                if matched {
                    return frames;
                }
            }
            let chunk = stream
                .next()
                .await
                .expect("held session stream ended")
                .unwrap();
            pending.extend_from_slice(&chunk);
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out awaiting plain view {expected:?}"))
}

#[tokio::test]
async fn shipped_text_counter_accepts_input_on_held_http_session() {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let blobs: iroh_blobs::api::Store = MemStore::new().into();
    let service = WorldService::new(world.clone(), Some("admin".to_owned())).with_blob_store(blobs);
    let wasm = include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");
    let hash = Hash::new(wasm).to_string();
    let (installed_hash, _) = service
        .install_wasm(Some("admin"), wasm.to_vec(), 7, &hash)
        .await
        .unwrap();
    let (_, capability) = world
        .issue("starter".to_owned(), WorldScopes::GUEST)
        .await
        .unwrap();
    let router = world_http_routes().with_state(WorldWebState {
        hub: Some(WorldHub::single(service)),
        cookie_secure: false,
        https_sessions: Default::default(),
    });

    post(
        &router,
        json!({
            "type": "join",
            "capability": capability.expose(),
            "expected_module_hash": installed_hash,
        }),
    )
    .await;
    let response = router
        .clone()
        .oneshot(
            Request::get("/id/session/starter.test/stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body().into_data_stream();
    let mut pending = Vec::new();
    let joined = frames_through_plain_view(&mut stream, &mut pending, "count=0").await;
    assert!(joined.iter().any(|frame| frame["type"] == "snapshot"));

    post(&router, json!({"type": "input", "data_hex": "696e63"})).await;
    let incremented = frames_through_plain_view(&mut stream, &mut pending, "count=1").await;
    assert!(!incremented.iter().any(|frame| frame["type"] == "snapshot"));
    drop(stream);

    let left = router
        .oneshot(
            Request::delete("/id/session/starter.test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(left.status(), StatusCode::NO_CONTENT);
}

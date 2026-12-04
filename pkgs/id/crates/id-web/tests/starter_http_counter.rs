use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use id_caps::world_limits::WorldLimits;
use id_web::world_ws::{WorldWebState, world_http_routes};
use id_worlds::world::{WorldCore, WorldHandle, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use iroh_blobs::Hash;
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn post(router: &Router, frame: Value) -> Vec<Value> {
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
    response["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| serde_json::from_str(frame.as_str().unwrap()).unwrap())
        .collect()
}

fn assert_plain_view(frames: &[Value], expected: &str) {
    assert!(
        frames.iter().any(|frame| {
            frame["type"] == "view"
                && frame["data"] == expected
                && frame.get("surface").is_none()
        }),
        "expected plain view {expected:?}; got {frames:?}",
    );
}

#[tokio::test]
async fn shipped_text_counter_accepts_input_on_held_http_session() {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let blobs: iroh_blobs::api::Store = MemStore::new().into();
    let service = WorldService::new(world.clone(), Some("admin".to_owned())).with_blob_store(blobs);
    let wasm = include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");
    let hash = Hash::new(wasm).to_string();
    service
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

    let joined = post(
        &router,
        json!({"type": "join", "capability": capability.expose()}),
    )
    .await;
    assert!(joined.iter().any(|frame| frame["type"] == "snapshot"));
    assert_plain_view(&joined, "count=0");

    let incremented = post(&router, json!({"type": "input", "data_hex": "696e63"})).await;
    assert_plain_view(&incremented, "count=1");
    assert!(!incremented.iter().any(|frame| frame["type"] == "snapshot"));
}

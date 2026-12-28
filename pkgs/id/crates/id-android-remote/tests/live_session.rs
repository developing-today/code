//! Iroh loopback test for the Android remote-drive client.
//!
//! Oracle: the capability-authorized `/id-world/1` `WorldService` emits a
//! contract-valid view, and the Android bridge returns that view unchanged.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::{join_world_session, parse_endpoint_addr};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::{WorldService, module_hash};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use iroh_blobs::store::mem::MemStore;

const TIC_TAC_TOE: &[u8] = include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm");
const TIMEOUT: Duration = Duration::from_secs(30);

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

#[tokio::test]
async fn client_joins_live_world_and_receives_shell_contract_view() {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let service = WorldService::new(world.clone(), Some("admin".to_owned()))
        .with_blob_store(MemStore::new().into());
    service
        .install_wasm(
            Some("admin"),
            TIC_TAC_TOE.to_vec(),
            7,
            &module_hash(TIC_TAC_TOE),
        )
        .await
        .unwrap();
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();

    let host = loopback_endpoint().await;
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service))
        .spawn();
    let addr = EndpointAddr::from_parts(
        host.id(),
        host.bound_sockets().iter().map(|socket| {
            let ip = if socket.ip().is_unspecified() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                socket.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
        }),
    );
    assert_eq!(
        parse_endpoint_addr(&host.id().to_string()).unwrap(),
        EndpointAddr::from(host.id())
    );
    assert_eq!(
        parse_endpoint_addr(&serde_json::to_string(&addr).unwrap()).unwrap(),
        addr
    );
    let client_endpoint = loopback_endpoint().await;

    let (_session, view) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client_endpoint, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("Android bridge joins before the deadline")
    .expect("the capability-authorized Iroh session succeeds");

    assert!(
        view.sequence > 0,
        "the host view names its durable sequence"
    );
    assert!(
        !view.data.trim().is_empty(),
        "the host view has a non-empty text projection"
    );
    client_endpoint.close().await;
    // The router owns the host endpoint and closes it on shutdown;
    // closing the endpoint first makes shutdown report an error.
    router.shutdown().await.unwrap();
}

/// #1831 slice S3d: a drag and then a tap, run through the design's
/// gesture translator exactly as the Android shell feeds it, reach the
/// live host as `press` / `drag_move` / `release` frames. The guest
/// plays a cell only on a click, so the drag plays nothing and the tap
/// plays the centre cell: the answering view shows exactly one move.
#[tokio::test]
async fn translated_drag_and_tap_reach_the_live_host() {
    use id_worlds::world_session::{AndroidGestures, TouchInput};

    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let service = WorldService::new(world.clone(), Some("admin".to_owned()))
        .with_blob_store(MemStore::new().into());
    service
        .install_wasm(
            Some("admin"),
            TIC_TAC_TOE.to_vec(),
            7,
            &module_hash(TIC_TAC_TOE),
        )
        .await
        .unwrap();
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let host = loopback_endpoint().await;
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service))
        .spawn();
    let addr = EndpointAddr::from_parts(
        host.id(),
        host.bound_sockets().iter().map(|socket| {
            let ip = if socket.ip().is_unspecified() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                socket.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
        }),
    );
    let client_endpoint = loopback_endpoint().await;
    let (mut session, _view) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client_endpoint, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("Android bridge joins before the deadline")
    .expect("the capability-authorized Iroh session succeeds");

    // Oracle: the host's documented Android secondary-button refusal
    // (`no_secondary_button`) is a nonfatal update, and the joined stream
    // still supplies its next view afterwards.
    session
        .send_pointer_frame(&serde_json::json!({
            "type": "pointer", "event": "secondary_press",
            "environment": "android", "pointer_id": 99, "x": 0, "y": 0,
        }))
        .await
        .expect("the refusal-triggering pointer frame conforms");
    let refusal = tokio::time::timeout(TIMEOUT, session.next_update())
        .await
        .expect("host refusal arrives before the deadline")
        .expect("refusal does not disconnect the session");
    assert_eq!(
        refusal,
        id_android_remote::RemoteSessionUpdate::InputRefused(
            id_android_remote::RemoteInputRefusal {
                event: "secondary_press".to_owned(),
                reason: "no_secondary_button".to_owned(),
            }
        )
    );
    let mut gestures = AndroidGestures::new();
    let mut outputs = Vec::new();
    let mut input_queue = id_android_remote::android_input::AndroidInputQueue::default();
    // A drag from cell 0 to cell 1, then a quick tap on the centre cell.
    assert!(input_queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 0,
    }));
    assert!(input_queue.push_touch(TouchInput::Move {
        pointer_id: 0,
        x: 1,
        y: 0,
    }));
    assert!(input_queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 1,
        y: 0,
        at_ms: 400,
    }));
    assert!(input_queue.push_fling(1, 0, 1000.0, -500.0));
    assert!(input_queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 4,
        y: 0,
        at_ms: 1_000,
    }));
    assert!(input_queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 4,
        y: 0,
        at_ms: 1_060,
    }));
    outputs.extend(
        input_queue
            .drain()
            .flat_map(|sample| gestures.handle(sample)),
    );
    // Oracle: the same bounded queue drained by JNI produces contract-valid
    // scroll after release, never alongside the active-contact drag.
    let events: Vec<_> = outputs
        .iter()
        .filter_map(|output| match output {
            id_worlds::world_session::AndroidGestureOutput::Frame(frame) => frame["event"].as_str(),
            _ => None,
        })
        .collect();
    assert_eq!(&events[..3], &["press", "drag_move", "release"]);
    assert!(
        events[3..events.len() - 2]
            .iter()
            .all(|event| *event == "scroll")
    );
    assert!(
        events.len() > 5,
        "fling reaches the real transport as scroll"
    );
    assert_eq!(&events[events.len() - 2..], &["press", "release"]);
    let refusals = session
        .send_gesture_outputs(outputs)
        .await
        .expect("translated frames pass the shell contract and reach the host");
    assert!(
        refusals.is_empty(),
        "nothing in the v1 subset is refused: {refusals:?}"
    );

    let played = tokio::time::timeout(TIMEOUT, async {
        loop {
            let view = session.next_view().await.expect("contract-valid view");
            if !view.data.contains("plays=0") {
                return view;
            }
        }
    })
    .await
    .expect("the host answers the tap before the deadline");
    assert_eq!(
        played.data,
        concat!(
            "----X----  plays=1 next=O\n",
            "- | - | -\n",
            "- | X | -\n",
            "- | - | -\n",
            "MATCH X 0 - 0 O  draws 0  round 1  first to 3  mode duo  series X 0 - 0 O\n",
            "GOAL first to 3  POINTS X 0 - 0 O  GRADE X - O -  LEVEL 1\n",
            "0-8 or click to move  Hint (-25 pts) / Auto (-50 pts)\n",
            "Buttons: [0] [1] [2] [3] [5] [6] [7] [8] [Hint] [Auto] [Reset]"
        ),
        "the drag plays nothing and the tap plays the centre cell, with the complete view intact"
    );
    assert!(
        played.data.contains("- | - | -\n- | X | -\n- | - | -"),
        "the rendered grid shows X in the centre cell: {:?}",
        played.data
    );
    client_endpoint.close().await;
    // The router owns the host endpoint and closes it on shutdown;
    // closing the endpoint first makes shutdown report an error.
    router.shutdown().await.unwrap();
}

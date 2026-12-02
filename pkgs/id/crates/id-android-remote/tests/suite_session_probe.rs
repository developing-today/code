//! PROBE (temporary): print the session recorded through the actual
//! `join_world_session` path so the committed transcript for #18570
//! can be captured verbatim.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::join_world_session;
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
async fn probe_recorded_session() {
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
    let (_, capability) = world.issue("android-poc", WorldScopes::GUEST).await.unwrap();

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
    .expect("join before deadline")
    .expect("join succeeds");
    session.send_tap(1, 1, 100).await.expect("tap relayed");
    // Give the host a brief chance to answer the tap with a view; the
    // recording up to the join view is the deterministic part either way.
    let _ = tokio::time::timeout(Duration::from_secs(2), session.next_view()).await;
    println!("===RECORDED SESSION BEGIN===\n{}===RECORDED SESSION END===", session.recorded_session_jsonl());
    router.shutdown().await.unwrap();
}

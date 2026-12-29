//! The Android bridge puts a small file into a live world (#32029): the
//! host verifies the content hash the bridge computed, stores the bytes
//! and answers with its own hash and size; a world that does not grant
//! `blob.put` refuses with a coded error and the session goes on.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::blobs::{BlobReceipt, MAX_BLOB_BYTES, blob_hash};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, RemoteWorldSession, join_world_session,
};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};

const TIMEOUT: Duration = Duration::from_secs(30);

/// A world that presents one line.
struct Shelf;

impl WorldProgram for Shelf {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("shelf".to_owned()))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// Host a world with `limits` and join it from the bridge.
async fn join(limits: WorldLimits) -> (RemoteWorldSession, Router, Endpoint) {
    let world =
        WorldHandle::spawn_with_program(WorldCore::new("lobby", limits).unwrap(), Box::new(Shelf));
    let service = WorldService::new(world.clone(), None);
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
    let client = loopback_endpoint().await;
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let (session, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");
    (session, router, client)
}

/// The host's answer to the blob the session put: a receipt or a refusal.
async fn next_answer(session: &mut RemoteWorldSession) -> Result<BlobReceipt, RemoteInputRefusal> {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::BlobStored(receipt) => return Ok(receipt),
                RemoteSessionUpdate::InputRefused(refusal) => return Err(refusal),
                _ => {}
            }
        }
    })
    .await
    .expect("the host answers the blob before the deadline")
}

#[tokio::test]
async fn the_bridge_puts_a_small_file_into_a_live_world() {
    let limits = WorldLimits {
        grant_on_use: true,
        ..WorldLimits::default()
    };
    let (mut session, router, _client) = join(limits).await;

    let note = b"shopping: eggs, flour, milk";
    session.send_blob_put(note).await.unwrap();
    let receipt = next_answer(&mut session)
        .await
        .expect("the world stores it");
    // The host computes the hash from the bytes it decoded, so a match
    // means the content arrived as the phone read it.
    assert_eq!(receipt.hash, blob_hash(note));
    assert_eq!(receipt.size, note.len() as u64);

    // The largest file the bridge takes is stored too.
    let full = vec![b'x'; MAX_BLOB_BYTES];
    session.send_blob_put(&full).await.unwrap();
    let receipt = next_answer(&mut session)
        .await
        .expect("the world stores it");
    assert_eq!(receipt.size, MAX_BLOB_BYTES as u64);

    // A larger file is refused before anything is sent.
    assert!(
        session
            .send_blob_put(&vec![0; MAX_BLOB_BYTES + 1])
            .await
            .is_err()
    );
    assert!(session.send_blob_put(b"").await.is_err());
    router.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_world_that_does_not_grant_blob_put_refuses_and_the_session_goes_on() {
    let (mut session, router, _client) = join(WorldLimits::default()).await;

    session.send_blob_put(b"first").await.unwrap();
    let refusal = next_answer(&mut session).await.expect_err("refused");
    assert_eq!(refusal.event, "blob_put");
    assert!(!refusal.reason.is_empty());

    // The session is still up: the next put gets its own answer.
    session.send_blob_put(b"second").await.unwrap();
    let again = next_answer(&mut session).await.expect_err("refused");
    assert_eq!(again.event, "blob_put");
    router.shutdown().await.unwrap();
}

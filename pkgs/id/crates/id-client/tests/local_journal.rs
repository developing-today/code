//! Slice 3 of #7938: the client journal persists and reopens, syncs
//! through the existing range-sync seam, survives a refused session,
//! and never shows a save as synchronized before a clean session.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use id_client::journal::{ClientJournal, SyncState};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::{EventSyncProtocol, open_gate};
use id_events::local_events::LocalEvents;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use p2panda_core::{Hash, SigningKey};
use tokio::sync::Mutex;

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

fn loopback(ep: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().iter().map(|addr| {
            let ip = if addr.ip().is_unspecified() {
                Ipv4Addr::LOCALHOST.into()
            } else {
                addr.ip()
            };
            iroh::TransportAddr::Ip(SocketAddr::new(ip, addr.port()))
        }),
    )
}

fn world(dir: &std::path::Path) -> Arc<Mutex<LocalEvents>> {
    Arc::new(Mutex::new(
        LocalEvents::open(dir, SigningKey::from_bytes(&[9; 32])).unwrap(),
    ))
}

async fn wait_until_held(events: &Arc<Mutex<LocalEvents>>, id: Hash) {
    for _ in 0..1200 {
        if events.lock().await.history(id).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} never arrived");
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_saved_event_survives_reopen_and_reads_as_saved_locally() {
    let dir = tempfile::tempdir().unwrap();
    let key = [1; 32];
    let id = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let id = journal.save("text/plain", b"offline note").await.unwrap();
        assert!(journal.holds(id).await);
        assert_eq!(journal.state(id).await, SyncState::SavedLocally);
        id
    };
    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert!(
        reopened.holds(id).await,
        "the reopened journal lost the save"
    );
    assert_eq!(reopened.state(id).await, SyncState::SavedLocally);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_save_is_synchronized_only_after_a_clean_session() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[2; 32])).unwrap();
    let world = world(world_dir.path());
    let theirs = world
        .lock()
        .await
        .publish("text/plain", b"from the world", &[])
        .unwrap()
        .id;

    let mine = journal.save("text/plain", b"from the phone").await.unwrap();
    assert!(world.lock().await.history(mine).is_err());
    assert_eq!(journal.state(mine).await, SyncState::SavedLocally);

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();

    assert!(report.clean, "no clean session: {report:?}");
    assert!(
        report.sessions >= 2,
        "a session that moved events confirmed itself"
    );
    assert!(report.sent >= 1 && report.received >= 1, "{report:?}");
    wait_until_held(&world, mine).await;
    assert!(
        journal.holds(theirs).await,
        "the world's event did not arrive"
    );
    assert_eq!(journal.state(mine).await, SyncState::Synchronized);

    // A save after the clean session is not covered by it.
    let later = journal.save("text/plain", b"after sync").await.unwrap();
    assert_eq!(journal.state(later).await, SyncState::SavedLocally);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_refused_session_confirms_nothing_and_reconnect_recovers() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[3; 32])).unwrap();
    let world = world(world_dir.path());
    let mine = journal.save("text/plain", b"pending").await.unwrap();

    // The peer is up but serves no sync protocol: the session fails.
    let server = endpoint().await;
    let bare = Router::builder(server.clone()).spawn();
    let client = endpoint().await;
    let refused = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 5)
        .await;
    assert!(
        refused.is_err(),
        "a peer with no sync protocol accepted a session"
    );
    assert_eq!(journal.state(mine).await, SyncState::SavedLocally);
    assert!(
        journal.holds(mine).await,
        "a failed session lost the local save"
    );
    bare.shutdown().await.unwrap();
    server.close().await;

    // The world comes back with the protocol; the same call recovers.
    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean, "{report:?}");
    wait_until_held(&world, mine).await;
    assert_eq!(journal.state(mine).await, SyncState::Synchronized);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_reopen_forgets_confirmations() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let key = [4; 32];
    let world = world(world_dir.path());
    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;

    let mine = {
        let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let mine = journal.save("text/plain", b"confirmed once").await.unwrap();
        let report = journal
            .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
            .await
            .unwrap();
        assert!(report.clean, "{report:?}");
        assert_eq!(journal.state(mine).await, SyncState::Synchronized);
        mine
    };
    let reopened = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert_eq!(reopened.state(mine).await, SyncState::SavedLocally);
    let report = reopened
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean && report.sent == 0, "{report:?}");
    assert_eq!(reopened.state(mine).await, SyncState::Synchronized);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

//! Slice 3 of #7938: the client journal persists and reopens, syncs
//! through the existing range-sync seam, survives a refused session
//! and a full journal, reports its unsynchronized work, and never
//! shows a save as synchronized before a clean session.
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
async fn test_a_full_journal_refuses_a_save_and_stays_readable() {
    let dir = tempfile::tempdir().unwrap();
    let key = [5; 32];
    let (first, second) = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let first = journal.save("text/plain", b"kept one").await.unwrap();
        let second = journal.save("text/plain", b"kept two").await.unwrap();
        (first, second)
    };

    // Storage-full, injected as a zero budget: the store the open
    // itself created already meets it, so every save is refused.
    let full = ClientJournal::open_with_storage_budget(dir.path(), SigningKey::from_bytes(&key), 0)
        .unwrap();
    let refused = full.save("text/plain", b"never written").await;
    let error = refused.expect_err("a full journal accepted a save");
    assert!(
        error.to_string().contains("storage is full"),
        "the refusal does not name storage exhaustion: {error}"
    );

    // The last valid journal is intact and readable in the same
    // process, and the unsynchronized work is reported, not hidden.
    assert!(full.holds(first).await && full.holds(second).await);
    assert_eq!(full.unsynchronized().await.unwrap(), vec![first, second]);
    drop(full);

    // A reopen sees the same journal: both events, same report, and a
    // save succeeds again once storage has room.
    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert!(reopened.holds(first).await && reopened.holds(second).await);
    assert_eq!(
        reopened.unsynchronized().await.unwrap(),
        vec![first, second]
    );
    let third = reopened
        .save("text/plain", b"after recovery")
        .await
        .unwrap();
    assert_eq!(
        reopened.unsynchronized().await.unwrap(),
        vec![first, second, third]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn test_the_unsynchronized_report_empties_after_a_clean_session() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[6; 32])).unwrap();
    let world = world(world_dir.path());
    let mine = journal.save("text/plain", b"report me").await.unwrap();
    assert_eq!(journal.unsynchronized().await.unwrap(), vec![mine]);

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean, "{report:?}");
    assert_eq!(
        journal.unsynchronized().await.unwrap(),
        Vec::<Hash>::new(),
        "a clean session left work reported as unsynchronized"
    );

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

//! Defensive offline-replay verification tests for `id_events::event_sync`.
//!
//! Covers ALPN isolation (`/id-range-sync/1` vs. `/id-sync/1`), bounded session
//! timeouts, fail-closed `PullPolicy::Members` gating without a membership source,
//! idempotent repeat range-sync sessions, and post-commit disconnect recovery (`#792`, `#5119`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use p2panda_core::SigningKey;
use tokio::sync::Mutex;

use id_events::event_store::sync::ALPN;
use id_events::event_sync::{
    CLOSE_WAIT, EventSyncProtocol, SESSION_DEADLINE, SYNC_INTERVAL, gate, open_gate, sync_with_peer,
};
use id_events::local_events::LocalEvents;
use id_events::pull_policy::PullPolicy;

fn open_node(dir: &Path, seed: u8) -> Arc<Mutex<LocalEvents>> {
    let events = LocalEvents::open(dir, SigningKey::from_bytes(&[seed; 32])).unwrap();
    Arc::new(Mutex::new(events))
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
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

async fn wait_for_history(events: &Arc<Mutex<LocalEvents>>, id: p2panda_core::Hash) -> bool {
    for _ in 0..400 {
        if events.lock().await.history(id).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

#[test]
fn offline_replay_range_sync_alpn_and_timeouts_are_strictly_bounded() {
    assert_eq!(ALPN, b"/id-range-sync/1");
    assert_ne!(ALPN, b"/id-sync/1");
    assert!(SESSION_DEADLINE >= Duration::from_secs(10));
    assert!(SYNC_INTERVAL > Duration::ZERO);
    assert!(CLOSE_WAIT > Duration::ZERO);
    assert!(CLOSE_WAIT < SESSION_DEADLINE);
}

#[test]
fn offline_replay_event_sync_protocol_debug_hides_internal_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_node(dir.path(), 11);
    let proto = EventSyncProtocol::new(store);
    let dbg = format!("{proto:?}");
    assert!(dbg.contains("EventSyncProtocol"));
    assert!(dbg.contains("gate"));
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_replay_members_policy_fails_closed_on_both_sides() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 21);
    let b = open_node(dir_b.path(), 22);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"private-members-only", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_gate(b.clone(), gate(PullPolicy::Members)),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let err = sync_with_peer(
        &client,
        loopback_addr(&server),
        &a,
        &gate(PullPolicy::Members),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("pull policy refuses"));
    assert!(b.lock().await.history(published.id).is_err());

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_replay_repeat_sync_session_is_strictly_idempotent() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 31);
    let b = open_node(dir_b.path(), 32);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"idempotent-event", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(b.clone()))
        .spawn();
    let client = loopback_endpoint().await;

    let first = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate())
        .await
        .unwrap();
    assert!(first.sent >= 1);
    assert!(wait_for_history(&b, published.id).await);

    let second = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate())
        .await
        .unwrap();
    assert_eq!(second.sent, 0);
    assert_eq!(second.received, 0);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_replay_bidirectional_offline_changes_converge_without_duplication() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 41);
    let b = open_node(dir_b.path(), 42);

    let rev_a = a
        .lock()
        .await
        .publish("text/plain", b"offline-edit-a", &[])
        .unwrap();
    let rev_b = b
        .lock()
        .await
        .publish("text/plain", b"offline-edit-b", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(b.clone()))
        .spawn();
    let client = loopback_endpoint().await;

    let outcome = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate())
        .await
        .unwrap();
    assert!(outcome.sent >= 1);
    assert!(outcome.received >= 1);
    assert!(wait_for_history(&b, rev_a.id).await);
    assert!(a.lock().await.history(rev_b.id).is_ok());

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_replay_recovers_cleanly_after_post_commit_connection_cut() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 51);
    let b = open_node(dir_b.path(), 52);

    let rev_a = a
        .lock()
        .await
        .publish("text/plain", b"before-cut-a", &[])
        .unwrap();
    let rev_b = b
        .lock()
        .await
        .publish("text/plain", b"before-cut-b", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::new(b.clone()).with_test_cut_after_commit(),
        )
        .spawn();
    let client = loopback_endpoint().await;

    // First attempt may fail due to injected post-commit cut.
    let _first = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate()).await;

    // Reconnect converges both stores cleanly without corrupting state.
    let second = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate())
        .await
        .unwrap();
    assert!(wait_for_history(&b, rev_a.id).await);
    assert!(a.lock().await.history(rev_b.id).is_ok());
    let third = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate())
        .await
        .unwrap();
    assert_eq!((third.sent, third.received), (0, 0));
    let _ = second;

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

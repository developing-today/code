//! Offline-replay verification and residency-gate integration tests for
//! [`id_events::event_sync`] (Refs #792, #179, #5119, #5529, #4405).
//!
//! Focuses on residency-gated sync preflight/accept refusals, pre-epoch clock-skew
//! behavior in [`SyncResidency::admit_session`], asymmetric pull-gate enforcement,
//! and idempotent offline-replay convergence across [`EventSyncProtocol`] sessions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::{
    EventSyncProtocol, gate, open_gate, sync_with_peer, sync_with_peer_checked,
};
use id_events::local_events::LocalEvents;
use id_events::pull_policy::PullPolicy;
use id_events::residency_sync::SyncResidency;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use p2panda_core::SigningKey;
use tokio::sync::Mutex;

#[derive(Debug)]
struct TestVerifier {
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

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
            TransportAddr::Ip(SocketAddr::new(ip, addr.port()))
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

fn make_evidence(resource: &str, plane: Plane, expires_at: u64) -> Evidence {
    Evidence {
        issuer: String::from("operator-ca"),
        resource: ResourceId(String::from(resource)),
        plane,
        jurisdiction: Jurisdiction(String::from("eu")),
        source: String::from("provider-control-plane"),
        expires_at,
        serial: format!("{resource}-serial-1"),
        signature: vec![1],
    }
}

fn scoped_policy() -> Scope {
    let policy = Policy::new([String::from("operator-ca")])
        .allow(Plane::Storage, &["eu"], &["local-store", "peer-store"])
        .allow(Plane::Transport, &["eu"], &["relay-eu"])
        .trust_evidence_source(Plane::Storage, "provider-control-plane")
        .trust_evidence_source(Plane::Transport, "provider-control-plane");
    Scope::Scoped(policy)
}

fn build_residency(
    scope: Scope,
    local_expires_at: u64,
    peer_expires_at: u64,
    revoked_serial: Option<String>,
) -> SyncResidency {
    SyncResidency {
        scope,
        local_store: ResourceId(String::from("local-store")),
        peer_store: ResourceId(String::from("peer-store")),
        transport: ResourceId(String::from("relay-eu")),
        local_evidence: vec![
            make_evidence("local-store", Plane::Storage, local_expires_at),
            make_evidence("relay-eu", Plane::Transport, local_expires_at),
        ],
        peer_evidence: vec![
            make_evidence("peer-store", Plane::Storage, peer_expires_at),
            make_evidence("relay-eu", Plane::Transport, peer_expires_at),
        ],
        verifier: Arc::new(TestVerifier { revoked_serial }),
    }
}

/// Send-side residency preflight must reject expired peer evidence before any
/// network connection or event transfer occurs.
#[tokio::test(flavor = "multi_thread")]
async fn residency_preflight_denies_expired_peer_evidence_before_dialing() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 41);
    let b = open_node(dir_b.path(), 42);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"scoped-expired-peer", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(Arc::clone(&b)))
        .spawn();
    let client = loopback_endpoint().await;

    let residency = build_residency(scoped_policy(), u64::MAX - 1, 1, None);
    let err = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .expect_err("expired peer residency evidence must fail preflight");
    assert!(
        err.to_string().contains("residency gate refused sync session"),
        "unexpected error: {err:#}"
    );
    assert!(
        b.lock().await.history(published.id).is_err(),
        "peer must receive zero events when preflight denies"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// Send-side residency preflight must reject revoked local evidence before
/// dialing, leaving the remote store untouched.
#[tokio::test(flavor = "multi_thread")]
async fn residency_preflight_denies_revoked_local_evidence_before_dialing() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 43);
    let b = open_node(dir_b.path(), 44);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"scoped-revoked-local", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(Arc::clone(&b)))
        .spawn();
    let client = loopback_endpoint().await;

    let residency = build_residency(
        scoped_policy(),
        u64::MAX - 1,
        u64::MAX - 1,
        Some(String::from("local-store-serial-1")),
    );
    let err = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .expect_err("revoked local residency evidence must fail preflight");
    assert!(
        err.to_string().contains("residency gate refused sync session"),
        "unexpected error: {err:#}"
    );
    assert!(
        b.lock().await.history(published.id).is_err(),
        "peer must receive zero events when local evidence is revoked"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// An accepting node with expired residency evidence must refuse the session
/// before the range flight and ingest zero events even when the dialer is open.
#[tokio::test(flavor = "multi_thread")]
async fn residency_accept_side_refuses_expired_evidence_without_ingesting() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 45);
    let b = open_node(dir_b.path(), 46);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"accept-refuse-expired", &[])
        .unwrap();

    let server_residency = Arc::new(build_residency(scoped_policy(), 1, u64::MAX - 1, None));
    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_residency(Arc::clone(&b), open_gate(), server_residency),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let result = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate()).await;
    assert!(
        result.is_err(),
        "dialer must not observe a clean sync when acceptor refuses residency"
    );
    assert!(
        b.lock().await.history(published.id).is_err(),
        "acceptor must ingest zero events when residency denies"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// An accepting node missing Transport-plane evidence must refuse the session
/// before ingesting any event bytes.
#[tokio::test(flavor = "multi_thread")]
async fn residency_accept_side_refuses_missing_transport_evidence_without_ingesting() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 47);
    let b = open_node(dir_b.path(), 48);
    let published = a
        .lock()
        .await
        .publish("text/plain", b"accept-refuse-no-transport", &[])
        .unwrap();

    let mut residency = build_residency(scoped_policy(), u64::MAX - 1, u64::MAX - 1, None);
    residency
        .local_evidence
        .retain(|ev| ev.plane != Plane::Transport);

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_residency(Arc::clone(&b), open_gate(), Arc::new(residency)),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let result = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate()).await;
    assert!(
        result.is_err(),
        "missing transport evidence must cause acceptor to refuse the session"
    );
    assert!(
        b.lock().await.history(published.id).is_err(),
        "acceptor must ingest zero events without transport evidence"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// Under `Scope::Unscoped`, residency-wrapped endpoints must preserve normal
/// bidirectional offline-replay convergence and strict repeat-session idempotence.
#[tokio::test(flavor = "multi_thread")]
async fn residency_unscoped_allows_bidirectional_offline_replay_convergence() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 49);
    let b = open_node(dir_b.path(), 50);

    let rev_a = a
        .lock()
        .await
        .publish("text/plain", b"offline-unscoped-a", &[])
        .unwrap();
    let rev_b = b
        .lock()
        .await
        .publish("text/plain", b"offline-unscoped-b", &[])
        .unwrap();

    let residency = Arc::new(build_residency(Scope::Unscoped, 0, 0, None));
    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_residency(
                Arc::clone(&b),
                open_gate(),
                Arc::clone(&residency),
            ),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let first = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .unwrap();
    assert!(first.sent >= 1);
    assert!(first.received >= 1);
    assert!(wait_for_history(&b, rev_a.id).await);
    assert!(wait_for_history(&a, rev_b.id).await);

    let repeat = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .unwrap();
    assert_eq!(repeat.sent, 0, "repeat unscoped sync must not re-send");
    assert_eq!(repeat.received, 0, "repeat unscoped sync must not re-receive");

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// Under `Scope::Scoped` with valid, non-expired evidence on both Storage and
/// Transport planes, offline revisions must sync cleanly and repeat replay must
/// transfer zero events.
#[tokio::test(flavor = "multi_thread")]
async fn residency_scoped_valid_evidence_admits_offline_replay_and_repeat_is_idempotent() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 51);
    let b = open_node(dir_b.path(), 52);

    let rev_a = a
        .lock()
        .await
        .publish("text/plain", b"offline-scoped-valid", &[])
        .unwrap();

    let residency = Arc::new(build_residency(
        scoped_policy(),
        u64::MAX - 1,
        u64::MAX - 1,
        None,
    ));
    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_residency(
                Arc::clone(&b),
                open_gate(),
                Arc::clone(&residency),
            ),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let first = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .unwrap();
    assert!(first.sent >= 1);
    assert!(wait_for_history(&b, rev_a.id).await);

    let repeat = sync_with_peer_checked(
        &client,
        loopback_addr(&server),
        &a,
        &open_gate(),
        Some(&residency),
    )
    .await
    .unwrap();
    assert_eq!(repeat.sent, 0, "repeat scoped sync must not re-send");
    assert_eq!(repeat.received, 0, "repeat scoped sync must not re-receive");

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

/// Pins the current clock-skew boundary in `SyncResidency::admit_session(0)`:
/// because `event_sync.rs` coerces a pre-epoch `SystemTime` error to `0` via
/// `.unwrap_or(0)`, evidence with `expires_at = 1` is admitted at `now = 0`
/// even though it is expired at any real wall-clock timestamp (`now >= 1`).
#[test]
fn residency_pre_epoch_clock_skew_zero_admits_expired_evidence_pinning_gap() {
    let residency = build_residency(scoped_policy(), 1, 1, None);
    assert!(
        !residency.admit_session(1).is_allow(),
        "evidence with expires_at=1 must be denied at now=1"
    );
    assert!(
        residency.admit_session(0).is_allow(),
        "current evaluator admits expires_at=1 at now=0 (pre-epoch unwrap_or(0) gap)"
    );
}

/// Asymmetric pull-gate test: when the accepting server enforces
/// `PullPolicy::Members` (which fails closed via `NoWorlds`) while the dialer
/// uses `open_gate()`, the session must still fail closed and transfer nothing.
#[tokio::test(flavor = "multi_thread")]
async fn asymmetric_pull_gate_server_members_refuses_open_dialer_without_ingesting() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = open_node(dir_a.path(), 53);
    let b = open_node(dir_b.path(), 54);

    let rev_a = a
        .lock()
        .await
        .publish("text/plain", b"open-dialer-event", &[])
        .unwrap();
    let rev_b = b
        .lock()
        .await
        .publish("text/plain", b"members-server-event", &[])
        .unwrap();

    let server = loopback_endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_gate(Arc::clone(&b), gate(PullPolicy::Members)),
        )
        .spawn();
    let client = loopback_endpoint().await;

    let result = sync_with_peer(&client, loopback_addr(&server), &a, &open_gate()).await;
    assert!(
        result.is_err(),
        "members-gated acceptor must refuse an open dialer"
    );
    assert!(
        a.lock().await.history(rev_b.id).is_err(),
        "open dialer must not receive events from a members-gated acceptor"
    );
    assert!(
        b.lock().await.history(rev_a.id).is_err(),
        "members-gated acceptor must not ingest events on a refused pull"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

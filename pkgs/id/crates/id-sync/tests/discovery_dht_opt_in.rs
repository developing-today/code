//! `S5.16` DHT opt-in test inside `id-sync`: proves with a counting spy
//! `AddressLookup` that default `DhtPolicy::Off` emits zero publishes and
//! zero resolves, while `DhtPolicy::Server` and `DhtPolicy::Endpoint` invoke it.
//!
//! Mirrors `pkgs/id/tests/dht_opt_in.rs` scoped to `id-sync` (zero root edits).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use futures_lite::stream::Boxed;
use id_sync::dht::{DhtPolicy, with_lookup};
use iroh::{
    Endpoint, EndpointId,
    address_lookup::{AddressLookup, EndpointData, Error, Item, MemoryLookup},
    endpoint::{RelayMode, presets},
};

const ALPN: &[u8] = b"/id-sync-dht-spy/1";

#[derive(Debug, Clone, Default)]
struct SpyDhtLookup {
    peers: MemoryLookup,
    publishes: Arc<AtomicUsize>,
    resolves: Arc<Mutex<Vec<EndpointId>>>,
}

impl SpyDhtLookup {
    fn publishes(&self) -> usize {
        self.publishes.load(Ordering::SeqCst)
    }

    fn resolves(&self) -> Vec<EndpointId> {
        self.resolves.lock().unwrap().clone()
    }
}

impl AddressLookup for SpyDhtLookup {
    fn publish(&self, _data: &EndpointData) {
        self.publishes.fetch_add(1, Ordering::SeqCst);
    }

    fn resolve(&self, endpoint_id: EndpointId) -> Option<Boxed<Result<Item, Error>>> {
        self.resolves.lock().unwrap().push(endpoint_id);
        self.peers.resolve(endpoint_id)
    }
}

async fn bind_loopback_peer() -> Option<Endpoint> {
    let ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .ok()?;
    let accepting = ep.clone();
    tokio::spawn(async move {
        while let Some(incoming) = accepting.accept().await {
            tokio::spawn(async move {
                if let Ok(conn) = incoming.await {
                    conn.closed().await;
                }
            });
        }
    });
    Some(ep)
}

/// Oracle: `DhtPolicy::Off` (default) drops the lookup unmounted, yielding
/// strictly `0` publishes and `0` resolves even when dialing a peer by ID.
#[tokio::test]
async fn dht_policy_off_performs_zero_publishes_and_zero_resolves() {
    let Some(peer) = bind_loopback_peer().await else {
        eprintln!(
            "skipping dht_policy_off_performs_zero_publishes_and_zero_resolves: UDP unavailable"
        );
        return;
    };
    let spy = SpyDhtLookup::default();
    spy.peers.add_endpoint_info(peer.addr());

    let policy = DhtPolicy::default();
    assert!(!policy.is_on());
    let client = with_lookup(
        &policy,
        Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
        spy.clone(),
    )
    .bind()
    .await
    .unwrap();

    tokio::time::sleep(Duration::from_millis(400)).await;
    let dial = tokio::time::timeout(Duration::from_secs(2), client.connect(peer.id(), ALPN)).await;
    assert!(dial.is_err() || dial.unwrap().is_err());
    assert_eq!(spy.publishes(), 0, "DhtPolicy::Off must never publish");
    assert!(
        spy.resolves().is_empty(),
        "DhtPolicy::Off must never resolve"
    );

    client.close().await;
    peer.close().await;
}

/// Oracle: `DhtPolicy::Server` (`--dht`) and `DhtPolicy::Endpoint` mount the
/// lookup, yielding `>= 1` publish and resolving the target peer ID.
#[tokio::test]
async fn dht_policy_server_and_endpoint_invoke_lookup() {
    let Some(peer) = bind_loopback_peer().await else {
        eprintln!("skipping dht_policy_server_and_endpoint_invoke_lookup: UDP unavailable");
        return;
    };
    for policy in [
        DhtPolicy::from_server(true),
        DhtPolicy::from_worlds(["arcade"]),
    ] {
        let spy = SpyDhtLookup::default();
        spy.peers.add_endpoint_info(peer.addr());
        let client = with_lookup(
            &policy,
            Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
            spy.clone(),
        )
        .bind()
        .await
        .unwrap();

        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) && spy.publishes() == 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(spy.publishes() > 0, "expected publish for {policy:?}");
        let conn = tokio::time::timeout(Duration::from_secs(5), client.connect(peer.id(), ALPN))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(conn.remote_id(), peer.id());
        assert!(spy.resolves().contains(&peer.id()));
        conn.close(0_u32.into(), b"done");
        client.close().await;
    }
    peer.close().await;
}

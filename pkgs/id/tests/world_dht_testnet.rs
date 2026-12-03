//! World discovery over a local Mainline testnet (#18519): the
//! announcement registry from `world_dht` running on a real
//! `iroh-mainline-endpoint-discovery` `Publisher` whose Mainline node is
//! bootstrapped on a local `n0-mainline` testnet. No public DHT and no
//! public address-index server is contacted: the index names an
//! unreachable local server, so the publisher's background task can
//! never publish — the test's oracle is the registry itself (which
//! infohashes the publisher holds), which is exactly the state the
//! acceptance criteria pin: public opted-in worlds are registered,
//! private worlds are refused, opt-outs are removed.
//!
//! The live resolve leg (a second node turning the announcement back
//! into this endpoint's ID through a real address-index server) needs a
//! running `udp-addr-index` server, which #18519 puts out of scope; it
//! is covered by the discovery crate's own test suite, and
//! `WorldResolver` is a typed wrapper over it.
//! Run with `cargo test --features dht --test world_dht_testnet`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

use id::dht::DhtPolicy;
use id::world_dht::{WorldAnnouncer, WorldResolver, world_infohash};
use iroh_base::SecretKey;
use iroh_mainline_endpoint_discovery::AddrIndex;
use n0_mainline_08::{Dht, Testnet};
use udp_addr_index::{Limits, Server, UdpHandle};

const RESOLVE_LIMIT: Duration = Duration::from_secs(30);

/// A world announcer on a testnet-bootstrapped Mainline node, with the
/// address index pointed at a dead local server (see the module docs).
async fn testnet_announcer(testnet: &Testnet) -> WorldAnnouncer {
    let mut builder = Dht::builder();
    builder.bootstrap(&testnet.bootstrap);
    let dht = builder.build().unwrap();
    let index = AddrIndex::udp(dht.clone(), "127.0.0.1:9".parse().unwrap())
        .await
        .unwrap();
    WorldAnnouncer::new(SecretKey::generate(), dht, index)
}

/// An address-index service attached to its own DHT node in the local
/// testnet. Keeping it separate from publisher and reader DHT nodes mirrors
/// the real UDP service and gives both clients one stable loopback address.
async fn testnet_address_index(testnet: &Testnet) -> (SocketAddrV4, UdpHandle) {
    let mut builder = Dht::builder();
    builder.bootstrap(&testnet.bootstrap).port(0);
    let dht = builder.build().unwrap();
    let bound = dht.info().await.unwrap().local_addr();
    let server_addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, bound.port());
    let server = Server::new(Limits::for_tests());
    let handle = server.attach_with_rendezvous(dht, None).await.unwrap();
    (server_addr, handle)
}

#[tokio::test]
async fn public_world_is_announced_and_private_world_is_refused() {
    let testnet = Testnet::new(3).await.unwrap();
    let mut announcer = testnet_announcer(&testnet).await;

    let policy = DhtPolicy::from_worlds(["world-a", "secret-world"]);
    let report = announcer.sync(&policy, &BTreeSet::new(), |world| world != "secret-world");

    assert_eq!(report.added, ["world-a"]);
    assert_eq!(report.refused.len(), 1);
    assert_eq!(report.refused[0].0, "secret-world");
    // The publisher holds exactly the public world's infohash.
    assert_eq!(
        announcer.announced_infohashes(),
        vec![world_infohash("world-a")]
    );
    assert_eq!(
        announcer.endpoint_id(),
        announcer.sink().id(),
        "the announcer publishes its own endpoint identity"
    );
}

#[tokio::test]
async fn opt_out_and_turning_private_stop_the_announcement() {
    let testnet = Testnet::new(3).await.unwrap();
    let mut announcer = testnet_announcer(&testnet).await;

    let policy = DhtPolicy::from_worlds(["world-a", "world-b"]);
    announcer.sync(&policy, &BTreeSet::new(), |_| true);
    assert_eq!(announcer.announced_infohashes().len(), 2);

    // world-a turns private: the next pass removes it, world-b stays.
    let report = announcer.sync(&policy, &BTreeSet::new(), |world| world != "world-a");
    assert_eq!(report.removed, ["world-a"]);
    assert_eq!(
        announcer.announced_infohashes(),
        vec![world_infohash("world-b")]
    );

    // Opting out entirely (policy off) removes the rest.
    let report = announcer.sync(&DhtPolicy::Off, &BTreeSet::new(), |_| true);
    assert_eq!(report.removed, ["world-b"]);
    assert!(announcer.announced_infohashes().is_empty());
}

#[tokio::test]
async fn world_resolver_returns_the_public_publisher_endpoint_id() {
    // Oracle: resolving only the world id returns exactly the endpoint id
    // whose Publisher announced that world's infohash.
    let testnet = Testnet::new(3).await.unwrap();
    let (index_addr, _index_server) = testnet_address_index(&testnet).await;

    let mut publisher_builder = Dht::builder();
    publisher_builder.bootstrap(&testnet.bootstrap);
    let publisher_dht = publisher_builder.build().unwrap();
    let publisher_index = AddrIndex::udp(publisher_dht.clone(), index_addr)
        .await
        .unwrap();
    let mut announcer = WorldAnnouncer::new(SecretKey::generate(), publisher_dht, publisher_index);
    let publisher = announcer.endpoint_id();
    announcer.sync(
        &DhtPolicy::from_worlds(["world-a"]),
        &BTreeSet::new(),
        |_| true,
    );
    tokio::time::timeout(RESOLVE_LIMIT, announcer.sink().wait_published())
        .await
        .expect("publisher did not publish its address-index record and infohash");

    let mut reader_builder = Dht::builder();
    reader_builder.bootstrap(&testnet.bootstrap);
    let reader_dht = reader_builder.build().unwrap();
    let reader_index = AddrIndex::udp(reader_dht.clone(), index_addr)
        .await
        .unwrap();
    let resolver = WorldResolver::new(reader_dht, reader_index);

    let started = Instant::now();
    loop {
        let endpoints = resolver.resolve("world-a").await.unwrap_or_default();
        if endpoints.contains(&publisher) {
            assert_eq!(endpoints, [publisher]);
            break;
        }
        assert!(
            started.elapsed() < RESOLVE_LIMIT,
            "world DHT resolve did not return publisher endpoint {publisher} within {RESOLVE_LIMIT:?}"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

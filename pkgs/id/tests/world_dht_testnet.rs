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
//! into this endpoint's ID through a real address-index server) runs
//! against the local `udp-addr-index` server below, and the final test
//! continues from the resolved endpoint through the #2260 holder
//! query to an actual blob fetch from the holder.
//! Run with `cargo test --features dht --test world_dht_testnet`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

use id::commands::put::add_raw;
use id::dht::DhtPolicy;
use id::holders::{ProviderTable, announce};
use id::world_dht::{WorldAnnouncer, WorldResolver, world_infohash};
use iroh::{
    Endpoint,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_base::SecretKey;
use iroh_blobs::{BlobsProtocol, api::Store, get::request::get_blob, store::mem::MemStore};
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

#[tokio::test]
async fn reader_fetches_a_blob_from_the_resolved_holder() {
    // The last #18519 acceptance leg, end to end: reader B starts with
    // only the world id. B resolves the world's publisher EndpointId
    // through the testnet announcement (as in the resolve test above),
    // asks the #2260 provider-table holder query who holds the blob,
    // dials that holder, and fetches the blob's bytes from it. The
    // oracle is the payload itself: the bytes B receives are exactly
    // the bytes A put in its store, and the connection's remote id is
    // the resolved holder — no other endpoint is ever contacted.
    //
    // The holder announcement is applied to B's table directly: the
    // #2260 machinery under test here is the table plus its query, and
    // announcement transport is covered by the holders module's own
    // tests. Dialing uses A's harness-known endpoint address (the
    // loopback transport bootstrap, as in `blob_gate.rs`); ID-only
    // dialing through a lookup is proven by `dht_testnet.rs`.
    let testnet = Testnet::new(3).await.unwrap();
    let (index_addr, _index_server) = testnet_address_index(&testnet).await;

    // Publisher A: one secret key behind both the announcer and the
    // blobs endpoint, so the announced identity is the serving one.
    let publisher_key = SecretKey::generate();
    let publisher_id = publisher_key.public();
    let store: Store = MemStore::new().into();
    let payload: &[u8] = b"world-a blob, fetched end to end by a reader who knew only the world id";
    let (hash, _tag) = add_raw(&store, payload.to_vec()).await.unwrap();
    let publisher_endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .secret_key(publisher_key.clone())
        .bind()
        .await
        .unwrap();
    let _router = Router::builder(publisher_endpoint.clone())
        .accept(iroh_blobs::ALPN, BlobsProtocol::new(&store, None))
        .spawn();

    let mut publisher_builder = Dht::builder();
    publisher_builder.bootstrap(&testnet.bootstrap);
    let publisher_dht = publisher_builder.build().unwrap();
    let publisher_index = AddrIndex::udp(publisher_dht.clone(), index_addr)
        .await
        .unwrap();
    let mut announcer = WorldAnnouncer::new(publisher_key, publisher_dht, publisher_index);
    assert_eq!(announcer.endpoint_id(), publisher_id);
    announcer.sync(
        &DhtPolicy::from_worlds(["world-a"]),
        &BTreeSet::new(),
        |_| true,
    );
    tokio::time::timeout(RESOLVE_LIMIT, announcer.sink().wait_published())
        .await
        .expect("publisher did not publish its address-index record and infohash");

    // Reader B: knows only the world id (and, as any reader of the
    // world would, the blob hash it wants).
    let mut reader_builder = Dht::builder();
    reader_builder.bootstrap(&testnet.bootstrap);
    let reader_dht = reader_builder.build().unwrap();
    let reader_index = AddrIndex::udp(reader_dht.clone(), index_addr)
        .await
        .unwrap();
    let resolver = WorldResolver::new(reader_dht, reader_index);

    let started = Instant::now();
    let resolved = loop {
        let endpoints = resolver.resolve("world-a").await.unwrap_or_default();
        if endpoints.contains(&publisher_id) {
            break endpoints;
        }
        assert!(
            started.elapsed() < RESOLVE_LIMIT,
            "world DHT resolve did not return publisher endpoint {publisher_id} within {RESOLVE_LIMIT:?}"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    assert_eq!(resolved, [publisher_id]);

    // The #2260 holder query: A's announcement, applied to B's
    // provider table, names exactly the resolved endpoint for the blob
    // in this world — and nobody for the same blob in another world.
    let table = ProviderTable::new();
    table.apply_announcement(
        &announce(publisher_id, Some("world-a".to_owned()), [hash]),
        Instant::now(),
    );
    let holders = table.holders(Some("world-a"), &hash);
    assert_eq!(holders.len(), 1);
    assert_eq!(holders[0].endpoint, publisher_id);
    assert!(table.holders(Some("world-b"), &hash).is_empty());

    // Fetch: dial the holder the query returned and pull the blob.
    let reader_endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let conn = tokio::time::timeout(
        RESOLVE_LIMIT,
        reader_endpoint.connect(publisher_endpoint.addr(), iroh_blobs::ALPN),
    )
    .await
    .expect("dial to the resolved holder timed out")
    .unwrap();
    assert_eq!(conn.remote_id(), holders[0].endpoint);
    let bytes = tokio::time::timeout(RESOLVE_LIMIT, get_blob(conn.clone(), hash).bytes())
        .await
        .expect("blob fetch from the resolved holder timed out")
        .unwrap();
    assert_eq!(&bytes[..], payload);
    conn.close(0u32.into(), b"done");
}

#[tokio::test]
async fn test_public_directory_local_mainline_and_live_probe() {
    // Oracle: the directory's exact publisher identity comes back from an
    // independent DHT reader and authenticates its service on the Iroh dial.
    // Only a configured relay is available. Disable direct transports.
    // The test-local relay uses a self-signed fixture. Production never
    // overrides TLS certificate verification.
    use id::dht::directory::{self, Directory};
    use id::world_dht::Network;
    let testnet = Testnet::new(3).await.unwrap();
    // Use the production exact-bind service and the upstream Mainline clients.
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let index = socket.local_addr().unwrap().to_string().parse().unwrap();
    let index_service = tokio::spawn(id::world_dht::index::serve(socket));
    let seeds = testnet
        .bootstrap
        .iter()
        .map(|s| s.parse().unwrap())
        .collect();
    let network = Network::new(seeds, vec![index]).unwrap();
    let topic = "replay:arcade";
    let directory = Directory::new(vec![topic.to_owned()]).unwrap();
    let key = SecretKey::generate();
    let publisher = directory.publish(&key, &network).await.unwrap();
    let (_map, url, _relay) = iroh::test_utils::run_relay_server_with(false)
        .await
        .unwrap();
    let relay_only = || {
        directory::custom_relay(
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify()),
            &url,
        )
        .unwrap()
    };
    let server = relay_only().secret_key(key).bind().await.unwrap();
    // The fixture is a signed public envelope, not a validated score.
    use id_sync::replay::{self, ReplayGraph, Replica, Trust};
    const FIXTURE: &str = r#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}"#;
    let pins = ["ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c".to_owned()];
    let source_dir = tempfile::tempdir().unwrap();
    let source = ReplayGraph::open(source_dir.path(), &pins).unwrap();
    let object = source.put(FIXTURE.as_bytes(), None).unwrap().id;
    drop(source);
    let replica = Replica::open(source_dir.path(), &pins, &[]).unwrap();
    let router = Router::builder(server.clone())
        .accept(replay::ALPN, replica)
        .accept(directory::ALPN, directory)
        .spawn();
    let client = relay_only().bind().await.unwrap();
    tokio::time::timeout(RESOLVE_LIMIT, server.online())
        .await
        .unwrap();
    tokio::time::timeout(RESOLVE_LIMIT, client.online())
        .await
        .unwrap();
    tokio::time::timeout(RESOLVE_LIMIT, publisher.sink().wait_published())
        .await
        .unwrap();
    let reader = network.resolver().await.unwrap();
    let id = tokio::time::timeout(RESOLVE_LIMIT, async {
        loop {
            if let Ok(ids) = reader
                .resolve_bounded(topic, Duration::from_secs(5), 1)
                .await
                && let Some(id) = ids.first()
            {
                break *id;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(id, server.id());
    let target = iroh::EndpointAddr::from(id).with_relay_url(url.clone());
    let hint = directory::probe(&client, target.clone(), topic)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hint.endpoint, id.to_string());
    assert_eq!(hint.service, topic);
    // A second independently keyed host pulls only on request and re-serves
    // the immutable bytes. The fresh client re-evaluates its own pin.
    let mirror = relay_only().bind().await.unwrap();
    tokio::time::timeout(RESOLVE_LIMIT, mirror.online())
        .await
        .unwrap();
    let mirror_dir = tempfile::tempdir().unwrap();
    let cache = ReplayGraph::open(mirror_dir.path(), &pins).unwrap();
    assert!(!cache.contains(&object).unwrap());
    replay::pull(&cache, &mirror, target, &object, false)
        .await
        .unwrap();
    drop(cache);
    let second = Router::builder(mirror.clone())
        .accept(
            replay::ALPN,
            Replica::open(mirror_dir.path(), &pins, &[]).unwrap(),
        )
        .accept(
            directory::ALPN,
            Directory::new(vec![topic.to_owned()]).unwrap(),
        )
        .spawn();
    let destination = iroh::EndpointAddr::from(mirror.id()).with_relay_url(url.clone());
    let hint = directory::probe(&client, destination.clone(), topic)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hint.endpoint, mirror.id().to_string());
    let client_dir = tempfile::tempdir().unwrap();
    let fresh = ReplayGraph::open(client_dir.path(), &pins).unwrap();
    let evidence = replay::pull(&fresh, &client, destination, &object, false)
        .await
        .unwrap();
    assert_eq!(evidence.trust, Trust::Pinned);
    assert_eq!(fresh.get(&object, false).unwrap().1, FIXTURE.as_bytes());
    index_service.abort();
    second.shutdown().await.unwrap();
    router.shutdown().await.unwrap();
    client.close().await;
}

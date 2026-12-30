//! The Android bridge reads a host's public world directory (#32081): a
//! hub with an open world and a stored one lists both, marks its default
//! world, and counts who is present, without a capability.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use id_android_remote::directory::{ListedWorld, read_host_directory};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};

/// Two stored worlds, opened in memory when named.
struct TwoWorlds;

impl WorldOpener for TwoWorlds {
    fn open<'a>(&'a self, name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if !self.exists(name) {
                return Ok(None);
            }
            let world = WorldHandle::spawn(WorldCore::new(name, WorldLimits::default())?);
            Ok(Some(WorldService::new(world, None)))
        })
    }

    fn exists(&self, name: &str) -> bool {
        matches!(name, "annex" | "lobby")
    }

    fn list(&self) -> Vec<String> {
        vec!["annex".to_owned(), "lobby".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

#[tokio::test]
async fn the_bridge_lists_a_hosts_worlds_before_joining() {
    let opener: Arc<dyn WorldOpener> = Arc::new(TwoWorlds);
    let hub = WorldHub::new(
        opener,
        Some("admin".to_owned()),
        "lobby",
        HubLimits::default(),
    );
    // One session holds the lobby open; the annex stays in storage.
    let _held = hub.lease(Some("lobby"), Some("admin")).await.unwrap();
    let host = loopback_endpoint().await;
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(hub.clone()))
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

    let directory =
        tokio::time::timeout(Duration::from_secs(30), read_host_directory(&client, addr))
            .await
            .expect("the directory arrives before the deadline")
            .expect("the host lists its worlds");
    assert_eq!(directory.default, "lobby");
    assert!(!directory.more);
    assert_eq!(
        directory.worlds,
        vec![
            ListedWorld {
                name: "annex".to_owned(),
                open: false,
                presence: 0,
                default: false,
            },
            ListedWorld {
                name: "lobby".to_owned(),
                open: true,
                presence: 1,
                default: true,
            },
        ]
    );
    router.shutdown().await.unwrap();
}

//! Opt-in CLI peer and reader for the ID public service directory.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    time::Duration,
};

use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
#[cfg(feature = "dht")]
use id_core::connectivity::{RelayPolicy, public_builder};
use id_sync::dht::directory::{self, Directory};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, endpoint::presets,
    protocol::Router,
};
use tokio::task::JoinSet;

/// Publish or seek public services. Direct mode never calls public discovery.
#[derive(Debug, Parser)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, Args)]
struct Transport {
    /// Opt into public Mainline discovery (requires the dht feature).
    #[arg(long)]
    dht: bool,
    /// Use this HTTPS relay only. Defaults to direct-only unless --dht.
    #[arg(long)]
    relay: Option<RelayUrl>,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Serve only signed Iroh endpoint records on one explicit IPv4 socket.
    #[cfg(feature = "dht")]
    Index {
        /// Exact UDP socket. Wildcard addresses are refused.
        #[arg(long, default_value = "127.0.0.1:6882")]
        listen: std::net::SocketAddrV4,
    },
    /// Run a temporary, independently keyed, discovery-only CLI peer.
    Announce {
        /// Explicit public selector. Repeat for additional services.
        #[arg(long, required = true)]
        service: Vec<String>,
        /// Direct UDP listen socket.
        #[arg(long)]
        listen: Option<SocketAddr>,
        #[command(flatten)]
        transport: Transport,
    },
    /// Check a named service on a pinned peer or seek it via Mainline.
    Seek {
        /// Exact kind:name. Kinds are room, peer, server, board, presence, replay.
        #[arg(long)]
        service: String,
        /// Include presence, board and replay hints on each responding room peer.
        #[arg(long)]
        room_services: bool,
        /// Pin one Iroh identity. Requires --addr or --relay.
        #[arg(long, conflicts_with = "dht", required_unless_present = "dht")]
        peer: Option<EndpointId>,
        /// Also probe this endpoint through --relay when Mainline is slow or empty.
        #[arg(long, requires_all = ["relay", "dht"], conflicts_with = "peer")]
        seed_peer: Option<EndpointId>,
        /// Direct UDP address for the selected peer.
        #[arg(long, requires = "peer", conflicts_with = "dht")]
        addr: Option<SocketAddr>,
        /// Refresh live service connections and print JSON snapshots until Ctrl-C.
        #[arg(long)]
        watch: bool,
        #[command(flatten)]
        transport: Transport,
    },
}

impl Transport {
    fn builder(&self, publish: bool) -> Result<iroh::endpoint::Builder> {
        let minimal = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
        #[cfg(not(feature = "dht"))]
        {
            let _ = publish;
            ensure!(!self.dht, "Mainline discovery requires the dht feature");
        }
        #[cfg(feature = "dht")]
        if self.dht {
            // Reject malformed DHT configuration before opening a public endpoint.
            let _ = directory::network()?;
            ensure!(
                std::env::var_os("ID_DHT_BOOTSTRAP").is_none() || self.relay.is_some(),
                "custom Mainline seeds require --relay to avoid public address lookup"
            );
        }
        if let Some(relay) = &self.relay {
            return directory::custom_relay(minimal, relay);
        }
        #[cfg(feature = "dht")]
        if self.dht {
            if publish {
                return Ok(public_builder(RelayPolicy::N0).address_lookup(id_sync::dht::mainline()));
            }
            return Ok(directory::read_only_lookup(
                Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Default),
            ));
        }
        Ok(minimal)
    }
}

async fn seek(
    service: &str,
    peer: Option<EndpointId>,
    seed_peer: Option<EndpointId>,
    addr: Option<SocketAddr>,
    watch: bool,
    room_services: bool,
    transport: Transport,
) -> Result<()> {
    directory::validate(service)?;
    ensure!(
        !room_services || service.starts_with("room:"),
        "--room-services requires --service room:name"
    );
    ensure!(
        transport.dht || addr.is_some() || transport.relay.is_some(),
        "--peer requires --addr or --relay"
    );
    let builder = transport.builder(false)?;
    #[cfg(feature = "dht")]
    let mut bootstrap = Box::pin(directory::reader(watch));
    #[cfg(feature = "dht")]
    let mut resolver = None;
    let endpoint = builder.bind().await?;
    let mut sessions = BTreeMap::new();
    loop {
        let mut peers = BTreeSet::new();
        if let Some(peer) = peer.or(seed_peer) {
            peers.insert(peer);
        }
        #[cfg(feature = "dht")]
        if transport.dht && resolver.is_none() {
            // Keep a pending bootstrap alive between watch snapshots. Direct
            // lookups never poll it, including when DHT configuration is bad.
            tokio::select! {
                result = &mut bootstrap => match result {
                    Ok(reader) => resolver = Some(reader),
                    Err(error) if seed_peer.is_some() => {
                        eprintln!("Mainline unavailable, probing seed: {error}");
                        bootstrap = Box::pin(directory::reader(watch));
                    }
                    Err(error) => return Err(error),
                },
                _ = tokio::time::sleep(Duration::from_secs(8)), if seed_peer.is_some() => {
                    eprintln!("Mainline bootstrap pending, probing seed");
                }
                signal = tokio::signal::ctrl_c() => {
                    signal?;
                    return Ok(());
                }
            }
        }
        #[cfg(feature = "dht")]
        if let Some(reader) = &resolver {
            match reader
                .resolve_bounded(service, Duration::from_secs(10), directory::MAX_PEERS)
                .await
            {
                Ok(ids) => {
                    for id in ids {
                        if peers.len() >= directory::MAX_PEERS {
                            break;
                        }
                        peers.insert(id);
                    }
                }
                Err(error) if watch || seed_peer.is_some() => {
                    eprintln!("Mainline refresh failed: {error}");
                }
                Err(error) => return Err(error),
            }
        }
        // Recheck existing connections through transient DHT gaps. Keep the
        // fanout bounded even if an index rotates through many endpoint IDs.
        for id in sessions.keys() {
            if peers.len() >= directory::MAX_PEERS {
                break;
            }
            peers.insert(*id);
        }
        let mut jobs = JoinSet::new();
        for id in peers {
            let mut target = EndpointAddr::from(id);
            if let Some(ip) = addr {
                target = target.with_ip_addr(ip);
            }
            if let Some(url) = &transport.relay {
                target = target.with_relay_url(url.clone());
            }
            let client = endpoint.clone();
            let service = service.to_owned();
            let prior = sessions.remove(&id);
            jobs.spawn(async move {
                let result = if room_services {
                    directory::refresh_room(&client, target, &service, prior).await
                } else {
                    directory::refresh(&client, target, &service, prior)
                        .await
                        .map(|answer| {
                            answer.map(|(room, session)| {
                                let listing = directory::RoomListing {
                                    room,
                                    services: Vec::new(),
                                };
                                (listing, session)
                            })
                        })
                };
                (id, result)
            });
        }
        sessions.clear();
        let mut hints = Vec::new();
        while let Some(result) = jobs.join_next().await {
            match result? {
                (id, Ok(Some((hint, session)))) => {
                    hints.push(hint);
                    sessions.insert(id, session);
                }
                (_, Ok(None)) => {}
                (_, Err(error)) => eprintln!("discovery probe failed: {error}"),
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        hints.retain_mut(|item| item.retain_live(now));
        hints.sort_by(|a, b| a.room.endpoint.cmp(&b.room.endpoint));
        let snapshot = if room_services {
            serde_json::to_string(&hints)?
        } else {
            serde_json::to_string(&hints.iter().map(|item| &item.room).collect::<Vec<_>>())?
        };
        println!("{snapshot}");
        if !watch {
            endpoint.close().await;
            ensure!(!hints.is_empty(), "no live provider answered");
            return Ok(());
        }
        tokio::select! {
            signal = tokio::signal::ctrl_c() => {
                signal?;
                endpoint.close().await;
                return Ok(());
            },
            () = tokio::time::sleep(Duration::from_secs(15)) => {}
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().action {
        #[cfg(feature = "dht")]
        Action::Index { listen } => {
            ensure!(
                !listen.ip().is_unspecified()
                    && !listen.ip().is_multicast()
                    && !listen.ip().is_broadcast(),
                "bind the index to one explicit IPv4 address"
            );
            let socket = tokio::net::UdpSocket::bind(listen).await?;
            println!("{}", serde_json::json!({"index": socket.local_addr()?}));
            tokio::select! {
                result = id_sync::world_dht::index::serve(socket) => result,
                signal = tokio::signal::ctrl_c() => Ok(signal?),
            }
        }
        Action::Seek {
            service,
            peer,
            seed_peer,
            addr,
            watch,
            room_services,
            transport,
        } => {
            seek(
                &service,
                peer,
                seed_peer,
                addr,
                watch,
                room_services,
                transport,
            )
            .await
        }
        Action::Announce {
            service,
            listen,
            transport,
        } => {
            let directory = Directory::new(service)?;
            let key = SecretKey::generate();
            let mut builder = transport.builder(true)?.secret_key(key.clone());
            if let Some(addr) = listen {
                builder = builder.clear_ip_transports().bind_addr(addr)?;
            }
            let endpoint = builder.bind().await?;
            let (router, _renewal) = directory
                .attach(Router::builder(endpoint.clone()), &key, transport.dht)
                .await?;
            let router = router.spawn();
            println!(
                "{}",
                serde_json::json!({"endpoint": endpoint.id().to_string(), "bound": endpoint.bound_sockets()})
            );
            tokio::signal::ctrl_c().await?;
            router.shutdown().await?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[expect(clippy::unwrap_used)]
    async fn test_public_directory_room_services_requires_room() {
        // Reject a non-room selector before opening an endpoint or DHT reader.
        let transport = Transport {
            dht: true,
            relay: None,
        };
        let error = seek("peer:arcade", None, None, None, false, true, transport)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("--room-services"));
    }

    #[test]
    fn test_public_directory_requires_one_destination() {
        // Oracle: an explicit peer can never invoke Mainline for a fallback.
        let id = SecretKey::generate().public().to_string();
        let base = ["id-discover", "seek", "--service", "server:arcade"];
        assert!(Cli::try_parse_from(base).is_err());
        let seed = ["--relay", "https://relay.example/", "--seed-peer", &id];
        assert!(Cli::try_parse_from(base.into_iter().chain(seed)).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--dht"]).chain(seed)).is_ok());
        let missing_relay = base.into_iter().chain(["--dht", "--seed-peer", &id]);
        assert!(Cli::try_parse_from(missing_relay).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--watch", "--dht"])).is_ok());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--dht", "--peer", &id])).is_err());
        assert!(
            Cli::try_parse_from(base.into_iter().chain(["--dht", "--addr", "127.0.0.1:9"]))
                .is_err()
        );
        assert!(
            Cli::try_parse_from(
                base.into_iter()
                    .chain(["--peer", &id, "--addr", "127.0.0.1:9"])
            )
            .is_ok()
        );
    }
}

//! Opt-in CLI peer and reader for the ID public service directory.

use std::net::SocketAddr;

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
        /// Pin one Iroh identity. Requires --addr or --relay.
        #[arg(long, conflicts_with = "dht", required_unless_present = "dht")]
        peer: Option<EndpointId>,
        /// Direct UDP address for the selected peer.
        #[arg(long, requires = "peer", conflicts_with = "dht")]
        addr: Option<SocketAddr>,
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
    addr: Option<SocketAddr>,
    transport: Transport,
) -> Result<()> {
    directory::validate(service)?;
    ensure!(
        transport.dht || addr.is_some() || transport.relay.is_some(),
        "--peer requires --addr or --relay"
    );
    let builder = transport.builder(false)?;
    let peers = match peer {
        Some(peer) => vec![peer],
        #[cfg(feature = "dht")]
        None => directory::candidates(service).await?,
        #[cfg(not(feature = "dht"))]
        None => anyhow::bail!("Mainline discovery requires the dht feature"),
    };
    let endpoint = builder.bind().await?;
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
        jobs.spawn(async move { directory::probe(&client, target, &service).await });
    }
    let mut hints = Vec::new();
    while let Some(result) = jobs.join_next().await {
        match result? {
            Ok(Some(hint)) => hints.push(hint),
            Ok(None) => {}
            Err(error) => eprintln!("discovery probe failed: {error}"),
        }
    }
    endpoint.close().await;
    hints.sort_by(|a, b| a.endpoint.cmp(&b.endpoint));
    println!("{}", serde_json::to_string(&hints)?);
    ensure!(!hints.is_empty(), "no live provider answered");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().action {
        Action::Seek {
            service,
            peer,
            addr,
            transport,
        } => seek(&service, peer, addr, transport).await,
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

    #[test]
    fn test_public_directory_requires_one_destination() {
        // Oracle: an explicit peer can never invoke Mainline for a fallback.
        let id = SecretKey::generate().public().to_string();
        let base = ["id-discover", "seek", "--service", "server:arcade"];
        assert!(Cli::try_parse_from(base).is_err());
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

//! Opt-in public replay replication. Never opens an ID account or private graph.

use std::{
    io::{Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
use id_sync::dht::directory::{self, Directory};
use id_sync::replay::{self, Evidence, MAX_BYTES, ReplayGraph, Replica, Trust};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey, TransportAddr,
    endpoint::{RelayMode, presets},
    protocol::Router,
};

#[derive(Parser)]
#[command(about = "Exchange public replay evidence. A pinned signature does not verify a score.")]
struct Cli {
    /// Directory dedicated to this public replica.
    #[arg(long)]
    store: PathBuf,
    /// Trusted Ed25519 issuer as lowercase hex. Repeat for rotations.
    #[arg(long)]
    pin: Vec<String>,
    /// WARNING: expose quarantined data. Never execute it or use it for scoring.
    #[arg(long)]
    include_untrusted: bool,
    /// Explicit Iroh relay. By default only direct addresses are used.
    #[arg(long)]
    relay: Option<RelayUrl>,
    /// Use only the named relay for serve, pull or deposit. No direct IP or DHT.
    #[arg(long, requires = "relay")]
    relay_only: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Args)]
struct Target {
    #[arg(long)]
    peer: EndpointId,
    #[arg(long)]
    addr: Option<SocketAddr>,
}

impl Target {
    fn address(self, relay: Option<RelayUrl>) -> Result<EndpointAddr> {
        ensure!(
            self.addr.is_some() || relay.is_some(),
            "supply --addr or --relay"
        );
        let addrs = self
            .addr
            .map(TransportAddr::Ip)
            .into_iter()
            .chain(relay.map(TransportAddr::Relay));
        Ok(EndpointAddr::from_parts(self.peer, addrs))
    }
}

#[derive(Subcommand)]
enum Action {
    /// Print the public endpoint ID for a private Iroh key without connecting.
    Identity {
        #[arg(long)]
        key_file: PathBuf,
    },
    /// Import an already public, canonical JSON envelope into this replica.
    Import {
        #[arg(long)]
        file: PathBuf,
        /// Confirm this envelope is safe to serve publicly.
        #[arg(long, required = true)]
        public: bool,
    },
    /// Print one exact local envelope to stdout, diagnostics to stderr.
    Show {
        #[arg(long)]
        id: String,
    },
    /// Enumerate a local page of IDs.
    List {
        #[arg(long)]
        after: Option<String>,
    },
    /// Explicit HTTPS retrieval. No redirect or fallback.
    Fetch {
        #[arg(long)]
        origin: String,
        #[arg(long, required_unless_present = "mirror", conflicts_with = "mirror")]
        id: Option<String>,
        /// Copy a page of public objects and print its continuation.
        #[arg(long)]
        mirror: bool,
        /// Opaque continuation returned by the chosen origin.
        #[arg(long, requires = "mirror", conflicts_with = "id")]
        cursor: Option<String>,
        /// Maximum pages per invocation, from 1 to 8. Defaults to 1.
        #[arg(long, requires = "mirror", conflicts_with = "id", value_parser = clap::value_parser!(u8).range(1..=8))]
        pages: Option<u8>,
    },
    /// Start a public read service. With no allowlist, deposits are disabled.
    Serve {
        /// Private Iroh identity file (hex seed).
        #[arg(long)]
        key_file: PathBuf,
        #[arg(long)]
        listen: Option<SocketAddr>,
        #[arg(long)]
        allow_deposit: Vec<EndpointId>,
        /// Explicit public replay service, for example replay:arcade. Repeatable.
        #[arg(long)]
        advertise: Vec<String>,
        /// Announce public replay selectors on Mainline. Requires --relay.
        #[arg(long, requires = "advertise")]
        dht: bool,
    },
    /// Send one public envelope using an authorized endpoint identity.
    Deposit {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        key_file: PathBuf,
        #[arg(long)]
        id: String,
        /// Confirm publication of the selected object to the named peer.
        #[arg(long, required = true)]
        public: bool,
    },
    /// Find one public replay by ID through Mainline and an explicit --relay.
    Find {
        /// Public replay selector, such as replay:arcade.
        #[arg(long)]
        service: String,
        /// Exact envelope SHA-256 in lowercase hex.
        #[arg(long)]
        id: String,
        /// Opt into a one-shot Mainline query. Requires the dht build feature.
        #[arg(long, required = true)]
        dht: bool,
    },
    /// Fetch one ID or mirror one page. Resume with --after NEXT.
    Pull {
        #[command(flatten)]
        target: Target,
        #[arg(long, required_unless_present = "mirror", conflicts_with = "mirror")]
        id: Option<String>,
        #[arg(long)]
        mirror: bool,
        #[arg(long, requires = "mirror")]
        after: Option<String>,
    },
}

fn read_key(path: &Path) -> Result<SecretKey> {
    let value = std::fs::read_to_string(path)?;
    ensure!(value.trim().len() == 64, "expected hex Iroh key");
    Ok(value.trim().parse()?)
}

fn validate_transport(cli: &Cli) -> Result<()> {
    if cli.relay_only {
        let compatible = match &cli.action {
            Action::Serve { listen, dht, .. } => listen.is_none() && !dht,
            Action::Pull { target, .. } | Action::Deposit { target, .. } => target.addr.is_none(),
            _ => false,
        };
        ensure!(
            compatible,
            "--relay-only requires serve, pull or deposit without --listen, --addr or --dht"
        );
    }
    Ok(())
}

fn builder(relay: Option<RelayUrl>, relay_only: bool) -> Result<iroh::endpoint::Builder> {
    let builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
    let builder = if relay_only {
        builder.clear_ip_transports()
    } else {
        builder
    };
    match relay {
        Some(url) => directory::custom_relay(builder, &url),
        None => Ok(builder),
    }
}

fn report(e: &Evidence) -> Result<()> {
    if e.trust != Trust::Pinned {
        eprintln!("WARNING: QUARANTINED evidence. Never execute or score it.");
    }
    eprintln!("{}", serde_json::to_string(e)?);
    Ok(())
}

#[cfg(any(feature = "dht", test))]
const FIND_LIMIT: usize = 8;

#[cfg(any(feature = "dht", test))]
fn validate_find(service: &str, id: &str, pinned: bool, include: bool) -> Result<()> {
    directory::validate(service)?;
    ensure!(
        service.starts_with("replay:"),
        "find requires a replay: selector"
    );
    replay::check_id(id)?;
    ensure!(
        pinned || include,
        "supply --pin or explicitly enable --include-untrusted"
    );
    Ok(())
}

// Probe the advertised service immediately before revealing an object ID.
// A provider that lacks this object must not prevent trying the next one.
#[cfg(any(feature = "dht", test))]
async fn find_from(
    graph: &ReplayGraph,
    endpoint: &Endpoint,
    service: &str,
    id: &str,
    include: bool,
    candidates: impl IntoIterator<Item = EndpointAddr>,
) -> Result<(EndpointId, Evidence)> {
    let mut seen = std::collections::BTreeSet::new();
    for peer in candidates.into_iter().take(directory::MAX_PEERS) {
        if seen.len() >= FIND_LIMIT {
            break;
        }
        if peer.id == endpoint.id() || !seen.insert(peer.id) {
            continue;
        }
        if !matches!(
            directory::probe(endpoint, peer.clone(), service).await,
            Ok(Some(_))
        ) {
            continue;
        }
        let provider = peer.id;
        if let Ok(evidence) = replay::pull(graph, endpoint, peer, id, include).await {
            // An exact ID fixes the bytes. Another provider cannot change
            // the signature decision, so never retry a failed trust check.
            ensure!(
                evidence.trust == Trust::Pinned || include,
                "WARNING: QUARANTINED replay {} ({:?}). Never execute or score it.",
                evidence.id,
                evidence.trust
            );
            return Ok((provider, evidence));
        }
    }
    anyhow::bail!("no live provider returned the requested replay {id} for {service}")
}

#[cfg(feature = "dht")]
async fn find(cli: &Cli, service: &str, id: &str) -> Result<()> {
    use std::time::Duration;
    validate_find(service, id, !cli.pin.is_empty(), cli.include_untrusted)?;
    let relay = cli
        .relay
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("find requires an explicit --relay"))?;
    let builder = builder(Some(relay.clone()), false)?;
    let graph = ReplayGraph::open(&cli.store, &cli.pin)?;
    let (provider, evidence) =
        id_core::connectivity::within(Duration::from_secs(120), "finding a public replay", async {
            let peers = directory::candidates(service).await?;
            let candidates = peers
                .into_iter()
                .map(|peer| EndpointAddr::from(peer).with_relay_url(relay.clone()));
            let endpoint = builder.bind().await?;
            let found = find_from(
                &graph,
                &endpoint,
                service,
                id,
                cli.include_untrusted,
                candidates,
            )
            .await;
            endpoint.close().await;
            found
        })
        .await?;
    println!(
        "{}",
        serde_json::json!({
            "provider":provider.to_string(),"service":service,
            "id":evidence.id,"trust":evidence.trust,"size":evidence.size
        })
    );
    Ok(())
}

#[cfg(test)]
#[path = "id-replay/find_tests.rs"]
mod find_tests;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    validate_transport(&cli)?;
    let include = cli.include_untrusted;
    if include {
        eprintln!("WARNING: untrusted evidence enabled. Do not execute or score it.");
    }
    if let Action::Find { service, id, dht } = &cli.action {
        ensure!(*dht, "find requires --dht");
        #[cfg(feature = "dht")]
        return find(&cli, service, id).await;
        #[cfg(not(feature = "dht"))]
        {
            let _ = (service, id);
            anyhow::bail!("find requires a binary built with the dht feature");
        }
    }
    if let Action::Identity { ref key_file } = cli.action {
        println!("{}", read_key(key_file)?.public());
        return Ok(());
    }
    if let Action::Serve {
        key_file,
        listen,
        allow_deposit,
        advertise,
        dht,
    } = cli.action
    {
        ensure!(
            !dht || cli.relay.is_some(),
            "Mainline replay discovery requires an explicit --relay"
        );
        ensure!(
            advertise.iter().all(|s| s.starts_with("replay:")),
            "only replay: selectors may be advertised"
        );
        let services = (!advertise.is_empty())
            .then(|| Directory::new(advertise))
            .transpose()?;
        let key = read_key(&key_file)?;
        let mut builder = builder(cli.relay.clone(), cli.relay_only)?.secret_key(key.clone());
        if let Some(addr) = listen {
            builder = builder.clear_ip_transports().bind_addr(addr)?;
        }
        let replica = Replica::open(&cli.store, &cli.pin, &allow_deposit)?;
        let endpoint = builder.bind().await?;
        let router_builder = Router::builder(endpoint.clone()).accept(replay::ALPN, replica);
        let (router_builder, _announcements) = match services {
            Some(services) => services.attach(router_builder, &key, dht).await?,
            None => (router_builder, directory::Announcements::default()),
        };
        let router = router_builder.spawn();
        if cli.relay.is_some() {
            id_core::connectivity::await_home_relay(
                &endpoint,
                id_core::connectivity::HOME_RELAY_DEADLINE,
            )
            .await?;
        }
        println!(
            "peer={} sockets={:?}",
            endpoint.id(),
            endpoint.bound_sockets()
        );
        tokio::signal::ctrl_c().await?;
        router.shutdown().await?;
        return Ok(());
    }
    let graph = ReplayGraph::open(&cli.store, &cli.pin)?;
    match cli.action {
        Action::Import { file, public: true } => {
            let mut bytes = Vec::new();
            std::fs::File::open(file)?
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let e = graph.put(&bytes, None)?;
            report(&e)?;
            println!("{}", e.id);
        }
        Action::Show { id } => {
            let (e, bytes) = graph.get(&id, include)?;
            report(&e)?;
            std::io::stdout().write_all(&bytes)?;
        }
        Action::List { after } => println!(
            "{}",
            serde_json::to_string(&graph.page(after.as_deref(), include)?)?
        ),
        Action::Fetch {
            origin,
            id: Some(id),
            ..
        } => report(&replay::fetch_https(&graph, &origin, &id, include).await?)?,
        Action::Fetch {
            origin,
            mirror: true,
            mut cursor,
            pages,
            ..
        } => {
            let mut seen = std::collections::BTreeSet::new();
            if let Some(initial) = &cursor {
                seen.insert(initial.clone());
            }
            for _ in 0..pages.unwrap_or(1) {
                let step =
                    replay::mirror_https_page(&graph, &origin, cursor.as_deref(), include).await?;
                if step.quarantined > 0 {
                    eprintln!("WARNING: quarantined evidence retained");
                }
                if let Some(next) = &step.next {
                    ensure!(seen.insert(next.clone()), "cyclic inventory cursor");
                }
                println!("{}", serde_json::to_string(&step)?);
                cursor = step.next;
                if cursor.is_none() {
                    break;
                }
            }
        }
        Action::Deposit {
            target,
            key_file,
            id,
            public: true,
        } => {
            let peer = target.address(cli.relay.clone())?;
            let endpoint = builder(cli.relay, cli.relay_only)?
                .secret_key(read_key(&key_file)?)
                .bind()
                .await?;
            replay::deposit(&graph, &endpoint, peer, &id, include).await?;
            println!("{id}");
        }
        Action::Pull {
            target, id, after, ..
        } => {
            let peer = target.address(cli.relay.clone())?;
            let endpoint = builder(cli.relay, cli.relay_only)?.bind().await?;
            if let Some(id) = id {
                report(&replay::pull(&graph, &endpoint, peer, &id, include).await?)?;
            } else {
                let step =
                    replay::mirror_page(&graph, &endpoint, peer, after.as_deref(), include).await?;
                if step.quarantined > 0 {
                    eprintln!("WARNING: quarantined evidence retained");
                }
                println!("{}", serde_json::to_string(&step)?);
            }
        }
        _ => anyhow::bail!("publication requires explicit consent"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: a deposit or query cannot implicitly opt a server into advertisements.
    #[test]
    fn test_public_directory_replay_arguments() {
        let base = ["id-replay", "--store", "db", "serve", "--key-file", "key"];
        assert!(Cli::try_parse_from(base.into_iter().chain(["--dht"])).is_err());
        assert!(
            Cli::try_parse_from(base.into_iter().chain(["--advertise", "replay:arcade"])).is_ok()
        );
    }

    // Oracle: CLI requires publication consent and exactly one replication scope.
    #[test]
    #[expect(clippy::unwrap_used)]
    fn test_replay_arguments() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(
                ["id-replay", "--store", "db"]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
        };
        assert!(parse(&["import", "--file", "obj"]).is_err());
        assert!(parse(&["import", "--file", "obj", "--public"]).is_ok());
        let fetch = |args: &[&str]| {
            Cli::try_parse_from(
                [
                    "id-replay",
                    "--store",
                    "db",
                    "fetch",
                    "--origin",
                    "https://mirror.example",
                ]
                .into_iter()
                .chain(args.iter().copied()),
            )
        };
        assert!(fetch(&["--id", "x"]).is_ok());
        assert!(fetch(&["--mirror", "--pages", "8", "--cursor", "a"]).is_ok());
        assert!(fetch(&["--mirror", "--pages", "9"]).is_err());
        assert!(fetch(&["--mirror", "--id", "x"]).is_err());
        assert!(fetch(&["--id", "x", "--cursor", "a"]).is_err());
        assert!(fetch(&["--id", "x", "--pages", "2"]).is_err());
        assert!(fetch(&[]).is_err());
        let peer = SecretKey::from_bytes(&[1; 32]).public().to_string();
        assert!(parse(&["pull", "--peer", &peer]).is_err());
        assert!(parse(&["pull", "--peer", &peer, "--mirror", "--id", "x"]).is_err());
        assert!(parse(&["pull", "--peer", &peer, "--mirror"]).is_ok());
        assert!(parse(&["--relay-only", "serve", "--key-file", "key"]).is_err());
        let strict = |args: &[&str]| {
            let mut full = vec!["--relay", "https://relay.example/", "--relay-only"];
            full.extend_from_slice(args);
            validate_transport(&parse(&full).unwrap())
        };
        assert!(strict(&["serve", "--key-file", "key"]).is_ok());
        assert!(strict(&["serve", "--key-file", "key", "--listen", "127.0.0.1:0"]).is_err());
        assert!(strict(&["pull", "--peer", &peer, "--mirror"]).is_ok());
        assert!(strict(&["pull", "--peer", &peer, "--mirror", "--addr", "127.0.0.1:1"]).is_err());
        assert!(strict(&["list"]).is_err());
    }
}

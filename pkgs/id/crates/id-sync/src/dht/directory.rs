//! Opt-in public service discovery. Mainline supplies candidates only.
//! Authenticated Iroh answers describe the answering endpoint and nothing else.
//! This module never reads the ID data store, a world or a contact list.

use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use iroh::{
    Endpoint, EndpointAddr, RelayConfig, RelayMap, RelayMode, RelayUrl, SecretKey,
    endpoint::{Builder, Connection},
    protocol::{AcceptError, ProtocolHandler, RouterBuilder},
};
use serde::Serialize;
#[cfg(feature = "dht")]
use std::net::SocketAddrV4;
use tokio::{sync::Semaphore, time::timeout};

/// One bidirectional stream per query. The request is the selector in ASCII.
/// The reply is the expiry as big-endian Unix seconds, or zero for absent.
/// No response is valid off the originating authenticated stream.
pub const ALPN: &[u8] = b"/id/public-services/1";
const MAX_SELECTOR: usize = 80;
const TTL: u64 = 60;
const DEADLINE: Duration = Duration::from_secs(10);
/// Upper bound on the number of peers probed for one query.
pub const MAX_PEERS: usize = 32;

/// Validate a public topic before any network activity. No free text, paths,
/// URLs, contact addresses, arbitrary metadata or wildcard searches.
pub fn validate(selector: &str) -> Result<()> {
    let (kind, name) = selector
        .split_once(':')
        .context("expected kind:public-name")?;
    ensure!(
        matches!(
            kind,
            "room" | "server" | "peer" | "presence" | "board" | "replay"
        ),
        "unknown public service kind"
    );
    ensure!(
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
        "expected a public name of 1–64 lowercase ASCII letters, digits, hyphens or underscores"
    );
    Ok(())
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

/// An explicit public allowlist. Restart without the selector to withdraw.
/// Dropping the publisher stops renewal, while old Mainline entries age out.
#[derive(Debug)]
pub struct Directory {
    services: BTreeSet<String>,
    slots: Semaphore,
}

impl Directory {
    /// Each entry is an independent operator declaration. Never derive these
    /// from world names or automatically register a private world.
    pub fn new(services: Vec<String>) -> Result<Self> {
        ensure!(
            (1..=32).contains(&services.len()),
            "expected 1–32 explicit public services"
        );
        for service in &services {
            validate(service)?;
        }
        Ok(Self {
            services: services.into_iter().collect(),
            slots: Semaphore::new(64),
        })
    }

    async fn reply(
        &self,
        mut send: iroh::endpoint::SendStream,
        mut recv: iroh::endpoint::RecvStream,
    ) -> Result<()> {
        let request = recv.read_to_end(MAX_SELECTOR).await?;
        let service = std::str::from_utf8(&request)?;
        validate(service)?;
        let expiry = if self.services.contains(service) {
            now()?.saturating_add(TTL)
        } else {
            0
        };
        send.write_all(&expiry.to_be_bytes()).await?;
        send.finish()?;
        let _ = send.stopped().await;
        Ok(())
    }

    /// Keep the returned guard alive with the router.
    pub async fn attach(
        self,
        router: RouterBuilder,
        key: &SecretKey,
        dht: bool,
    ) -> Result<(RouterBuilder, Announcements)> {
        ensure!(
            router.endpoint().id() == key.public(),
            "directory and endpoint keys differ"
        );
        #[cfg(feature = "dht")]
        let announcements = if dht {
            // Validate configuration now, but never put a DHT request on
            // the router startup path. The task owns all initialization.
            let network = network()?;
            let key = key.clone();
            let services = self.services.clone();
            Some(tokio::spawn(async move {
                let publisher = retry_bootstrap(|| network.announcer(key.clone())).await;
                register(publisher, &services)
            }))
        } else {
            None
        };
        #[cfg(not(feature = "dht"))]
        {
            let _ = key;
            ensure!(!dht, "public DHT services require the dht feature");
        }
        tracing::info!(count = self.services.len(), dht, "public directory enabled");
        Ok((
            router.accept(ALPN, self),
            Announcements {
                #[cfg(feature = "dht")]
                _publisher: announcements,
            },
        ))
    }

    /// Publish only validated, explicitly opted-in public service selectors.
    #[cfg(feature = "dht")]
    pub async fn publish(
        &self,
        key: &SecretKey,
        network: &crate::world_dht::Network,
    ) -> Result<crate::world_dht::WorldAnnouncer> {
        let publisher = timeout(BOOTSTRAP, network.announcer(key.clone())).await??;
        Ok(register(publisher, &self.services))
    }
}

#[cfg(feature = "dht")]
fn register(
    mut publisher: crate::world_dht::WorldAnnouncer,
    services: &BTreeSet<String>,
) -> crate::world_dht::WorldAnnouncer {
    let policy = super::DhtPolicy::from_worlds(services.iter().cloned());
    publisher.sync(&policy, services, |s| services.contains(s));
    publisher
}

// n0 can spend thirty seconds resolving its signed UDP address-index list.
// Network bootstrap and an individual live probe have different deadlines.
#[cfg(feature = "dht")]
const BOOTSTRAP: Duration = Duration::from_secs(60);

#[cfg(feature = "dht")]
async fn retry_bootstrap<T, F, Fut>(mut start: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut backoff = 5;
    loop {
        let error = match timeout(BOOTSTRAP, start()).await {
            Ok(Ok(value)) => {
                eprintln!("Mainline service index initialized");
                return value;
            }
            Ok(Err(error)) => error,
            Err(_) => anyhow::anyhow!("address-index bootstrap timed out"),
        };
        eprintln!("Mainline unavailable ({error}), retrying in {backoff}s");
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(60);
    }
}

/// Initialize the reader. Watch mode tolerates offline startup, whereas a
/// one-shot request returns the failure and never changes its destination.
#[cfg(feature = "dht")]
pub async fn reader(watch: bool) -> Result<crate::world_dht::WorldResolver> {
    let network = network()?;
    if watch {
        Ok(retry_bootstrap(|| network.resolver()).await)
    } else {
        timeout(BOOTSTRAP, network.resolver())
            .await
            .context("Mainline service index timed out")?
    }
}

impl ProtocolHandler for Directory {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        if let Ok(_slot) = self.slots.try_acquire() {
            // A watcher can reuse a live connection. Cap idle time and the
            // request count per session so slots cannot be held forever.
            for round in 0..64 {
                let idle = if round == 0 {
                    DEADLINE
                } else {
                    Duration::from_secs(45)
                };
                let Ok(Ok((send, recv))) = timeout(idle, connection.accept_bi()).await else {
                    break;
                };
                if !matches!(timeout(DEADLINE, self.reply(send, recv)).await, Ok(Ok(()))) {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// Owns renewal until the serving router exits.
#[derive(Debug, Default)]
pub struct Announcements {
    #[cfg(feature = "dht")]
    // The completed task retains its return value (the publisher) until
    // this guard is dropped. A cancelled startup must never be detached.
    _publisher: Option<tokio::task::JoinHandle<crate::world_dht::WorldAnnouncer>>,
}

#[cfg(feature = "dht")]
impl Drop for Announcements {
    fn drop(&mut self) {
        if let Some(task) = self._publisher.take() {
            task.abort();
        }
    }
}

/// Install a directory only when an operator explicitly requested one.
/// Enabling address lookup alone does not opt the server into service ads.
pub async fn install(
    router: RouterBuilder,
    key: &SecretKey,
    dht: bool,
) -> Result<(RouterBuilder, Announcements)> {
    let Some(value) = std::env::var_os("ID_PUBLIC_SERVICES") else {
        return Ok((router, Announcements::default()));
    };
    let services = value
        .to_str()
        .context("non-UTF8 public services")?
        .split(',')
        .map(str::to_owned)
        .collect();
    Directory::new(services)?.attach(router, key, dht).await
}

/// A short-lived hint, authenticated only as a statement by this endpoint.
/// Never infer ownership, player identity, official status or score validity.
#[derive(Debug, Serialize)]
pub struct Hint {
    /// Iroh identity of the responding endpoint.
    pub endpoint: String,
    /// Exact requested public selector.
    pub service: String,
    /// Unix seconds after which the hint must be discarded.
    pub expires_at: u64,
}

fn check_expiry(expiry: u64, at: u64) -> Result<bool> {
    if expiry == 0 {
        return Ok(false);
    }
    ensure!(
        expiry > at && expiry <= at.saturating_add(TTL),
        "invalid service expiry"
    );
    Ok(true)
}

/// Probe exactly one peer. A silent, stale or unavailable candidate is
/// never returned. The caller selects the endpoint's transport policy.
pub async fn probe(endpoint: &Endpoint, peer: EndpointAddr, service: &str) -> Result<Option<Hint>> {
    Ok(refresh(endpoint, peer, service, None)
        .await?
        .map(|(hint, _)| hint))
}

/// Reusable authenticated connection, scoped to its original local endpoint.
#[derive(Debug)]
pub struct Session {
    local: iroh::EndpointId,
    connection: Connection,
}

/// Recheck a live peer on a new stream or dial the exact selected identity.
/// A negative response drops the connection instead of caching stale hints.
pub async fn refresh(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    service: &str,
    prior: Option<Session>,
) -> Result<Option<(Hint, Session)>> {
    validate(service)?;
    timeout(DEADLINE, async {
        let expected = peer.id;
        let connection = match prior {
            Some(session)
                if session.local == endpoint.id()
                    && session.connection.remote_id() == expected
                    && session.connection.close_reason().is_none() =>
            {
                session.connection
            }
            _ => id_core::connectivity::connect(endpoint, peer, ALPN).await?,
        };
        let remote = connection.remote_id();
        ensure!(remote == expected, "unexpected discovery endpoint");
        let hint = query(&connection, service).await?;
        Ok(hint.map(|hint| {
            (
                hint,
                Session {
                    local: endpoint.id(),
                    connection,
                },
            )
        }))
    })
    .await
    .context("service probe timed out")?
}

async fn query(connection: &Connection, service: &str) -> Result<Option<Hint>> {
    let (mut send, mut recv) = connection.open_bi().await?;
    send.write_all(service.as_bytes()).await?;
    send.finish()?;
    let bytes = recv.read_to_end(8).await?;
    let expiry = u64::from_be_bytes(bytes.as_slice().try_into()?);
    Ok(check_expiry(expiry, now()?)?.then(|| Hint {
        endpoint: connection.remote_id().to_string(),
        service: service.to_owned(),
        expires_at: expiry,
    }))
}

/// A room and the optional services that answered on its authenticated connection.
/// These hints do not establish player counts, ownership or score validity.
#[derive(Debug, Serialize)]
pub struct RoomListing {
    /// Confirmed room selector and endpoint.
    #[serde(flatten)]
    pub room: Hint,
    /// Independently expiring services. Empty means none could be confirmed.
    pub services: Vec<Hint>,
}

impl RoomListing {
    /// Prune stale capabilities just before presenting a batch of listings.
    pub fn retain_live(&mut self, at: u64) -> bool {
        self.services.retain(|hint| hint.expires_at > at);
        self.room.expires_at > at
    }
}

/// Refresh a room and check matching services without a second discovery or dial.
/// Probe failures cannot erase a confirmed room or reuse older capability claims.
pub async fn refresh_room(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    selector: &str,
    prior: Option<Session>,
) -> Result<Option<(RoomListing, Session)>> {
    let name = selector
        .strip_prefix("room:")
        .context("expected room:name")?;
    let Some((room, session)) = refresh(endpoint, peer, selector, prior).await? else {
        return Ok(None);
    };
    let mut services = Vec::new();
    // Directory handlers accept one stream at a time. Share a single budget
    // across optional probes and keep completed replies if the rest time out.
    let _ = timeout(DEADLINE, async {
        for kind in ["presence", "board", "replay"] {
            match query(&session.connection, &format!("{kind}:{name}")).await {
                Ok(Some(hint)) => services.push(hint),
                Ok(None) => {}
                Err(_) => break,
            }
        }
    })
    .await;
    let mut listing = RoomListing { room, services };
    Ok(listing.retain_live(now()?).then_some((listing, session)))
}

/// Use just the specified TLS relay, including behind an HTTP tunnel without
/// UDP address discovery. Reject embedded credentials and query parameters.
pub fn custom_relay(builder: Builder, relay: &RelayUrl) -> Result<Builder> {
    ensure!(
        relay.scheme() == "https"
            && relay.host_str().is_some()
            && relay.username().is_empty()
            && relay.password().is_none()
            && relay.query().is_none()
            && relay.fragment().is_none()
            && relay.path() == "/",
        "expected a bare HTTPS relay origin"
    );
    let map = RelayMap::empty();
    map.insert(
        relay.clone(),
        Arc::new(RelayConfig::new(relay.clone(), None)),
    );
    Ok(builder.relay_mode(RelayMode::Custom(map)))
}

#[cfg(feature = "dht")]
fn addresses(name: &str) -> Result<Vec<SocketAddrV4>> {
    match std::env::var(name) {
        Ok(list) => list
            .split(',')
            .map(|addr| addr.parse().context("expected IPv4:port"))
            .collect(),
        Err(std::env::VarError::NotPresent) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// Optional explicit Mainline seed and UDP address-index servers.
#[cfg(feature = "dht")]
pub fn network() -> Result<crate::world_dht::Network> {
    crate::world_dht::Network::new(addresses("ID_DHT_BOOTSTRAP")?, addresses("ID_DHT_INDEX")?)
}

/// Query without advertising this client's address on Mainline.
#[cfg(feature = "dht")]
pub fn read_only_lookup(builder: Builder) -> Builder {
    builder.address_lookup(iroh_mainline_address_lookup::DhtAddressLookup::builder().no_publish())
}

/// Resolve a validated topic under a deadline, bounding subsequent dial fanout.
#[cfg(feature = "dht")]
pub async fn candidates(service: &str) -> Result<Vec<iroh::EndpointId>> {
    validate(service)?;
    let resolver = reader(false).await?;
    resolver.resolve_bounded(service, DEADLINE, MAX_PEERS).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use iroh::{endpoint::presets, protocol::Router};
    use proptest::prelude::*;

    use super::*;

    proptest! {
        // Oracle: the sole accepted interval is the next 60 seconds.
        #[test]
        fn test_public_directory_expiry(at in 1u64..u64::MAX-300, offset in 0..300u64) {
            let expiry = at + offset;
            prop_assert_eq!(check_expiry(expiry, at).ok(), (1..=TTL).contains(&offset).then_some(true));
            prop_assert_eq!(check_expiry(0, at).ok(), Some(false));
        }

        // Oracle: invalid namespaces and free text never become public topics.
        #[test]
        fn test_public_directory_names(name in "[a-z0-9_-]{1,64}") {
            for kind in ["server","presence","room","board","replay","peer"] {
                let valid = format!("{kind}:{name}");
                prop_assert!(validate(&valid).is_ok());
                for suffix in [":secret", "/", "?", "@", "\n", " "] {
                    let invalid = format!("{valid}{suffix}");
                    prop_assert!(validate(&invalid).is_err());
                }
            }
            let private = format!("private:{name}");
            prop_assert!(validate(&private).is_err());
        }
    }

    // Oracle: a stuck lookup, then an immediate failure, then recovery
    // take the bootstrap deadline plus the first two backoffs, allowing
    // up to one timer tick of rounding per scheduled wakeup.
    #[cfg(feature = "dht")]
    #[tokio::test(start_paused = true)]
    async fn test_public_directory_offline_recovery() {
        let started = tokio::time::Instant::now();
        let mut attempts = 0;
        let ready = retry_bootstrap(|| {
            attempts += 1;
            let number = attempts;
            async move {
                match number {
                    1 => std::future::pending().await,
                    2 => anyhow::bail!("no address index"),
                    _ => Ok(number),
                }
            }
        })
        .await;
        assert_eq!(ready, 3);
        let minimum = BOOTSTRAP + Duration::from_secs(15);
        assert!((minimum..=minimum + Duration::from_millis(3)).contains(&started.elapsed()));
    }

    // Oracle: dropping a serving guard cancels a pending retry before it
    // can publish anything after operator shutdown.
    #[cfg(feature = "dht")]
    #[tokio::test(start_paused = true)]
    async fn test_public_directory_cancel_bootstrap() {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _tx = tx;
            retry_bootstrap(|| std::future::pending()).await
        });
        let guard = Announcements {
            _publisher: Some(task),
        };
        tokio::task::yield_now().await;
        drop(guard);
        assert!(timeout(Duration::from_secs(1), rx).await.unwrap().is_err());
    }

    async fn local() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0".parse::<std::net::SocketAddr>().unwrap())
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    // Oracle: with no IP transports or address lookup and one configured
    // TLS relay, two fresh endpoint IDs can only exchange these probes
    // through that relay. This never reads a user key, store, profile or DHT.
    #[tokio::test]
    #[ignore = "requires an operator-selected public relay in ID_TEST_PUBLIC_RELAY"]
    async fn test_public_directory_operator_relay() -> Result<()> {
        let relay: RelayUrl = std::env::var("ID_TEST_PUBLIC_RELAY")?.parse()?;
        let fresh = || {
            custom_relay(
                Endpoint::builder(presets::Minimal).clear_ip_transports(),
                &relay,
            )
        };
        let server = fresh()?.bind().await?;
        let client = fresh()?.bind().await?;
        let service = "room:id-discovery-smoke";
        let router = Router::builder(server.clone())
            .accept(ALPN, Directory::new(vec![service.to_owned()])?)
            .spawn();
        timeout(Duration::from_secs(30), async {
            tokio::join!(server.online(), client.online());
        })
        .await
        .context("operator relay failed to register both ephemeral endpoints")?;
        let target = EndpointAddr::from(server.id()).with_relay_url(relay.clone());
        let (first, session) = refresh(&client, target.clone(), service, None)
            .await?
            .context("relay probe missing")?;
        let identity = session.connection.stable_id();
        let (second, repeated) = refresh(&client, target, service, Some(session))
            .await?
            .context("repeat relay probe missing")?;
        assert_eq!(first.endpoint, server.id().to_string());
        assert_eq!(second.endpoint, first.endpoint);
        assert_eq!(identity, repeated.connection.stable_id());
        println!(
            "relay={relay} server={} client={} authenticated_queries=2 direct=false",
            server.id(),
            client.id()
        );
        drop(repeated);
        client.close().await;
        router.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn test_public_directory_independent_peers() {
        // Oracle: only an exact opt-in on the requested endpoint answers.
        let client = local().await;
        let first = local().await;
        let second = local().await;
        let a = Router::builder(first.clone())
            .accept(
                ALPN,
                Directory::new(vec![
                    "room:arcade".into(),
                    "board:arcade".into(),
                    "presence:arcade".into(),
                ])
                .unwrap(),
            )
            .spawn();
        let b = Router::builder(second.clone())
            .accept(
                ALPN,
                Directory::new(vec!["room:arcade".into(), "replay:arcade".into()]).unwrap(),
            )
            .spawn();
        // Oracle: two independent providers of the same room must never
        // inherit one another's presence or replay capabilities.
        let (mut room, session) = refresh_room(&client, first.addr(), "room:arcade", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(room.services.len(), 2);
        assert_eq!(room.services[0].service, "presence:arcade");
        assert_eq!(room.services[1].service, "board:arcade");
        assert!(
            room.services
                .iter()
                .all(|h| h.endpoint == room.room.endpoint)
        );
        room.services[0].expires_at = 1;
        assert!(room.retain_live(1));
        assert_eq!(room.services.len(), 1);
        assert!(!room.retain_live(room.room.expires_at));
        let (other, _) = refresh_room(&client, second.addr(), "room:arcade", Some(session))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(other.services.len(), 1);
        assert_eq!(other.services[0].service, "replay:arcade");
        assert_eq!(other.services[0].endpoint, second.id().to_string());
        // Oracle: repeated reads use a fresh stream on one live connection.
        // An absent selector immediately retires the session.
        let (_, session) = refresh(&client, first.addr(), "room:arcade", None)
            .await
            .unwrap()
            .unwrap();
        let identity = session.connection.stable_id();
        let (_, same) = refresh(&client, first.addr(), "room:arcade", Some(session))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(identity, same.connection.stable_id());
        assert!(
            refresh(&client, first.addr(), "board:absent", Some(same))
                .await
                .unwrap()
                .is_none()
        );
        for server in [&first, &second] {
            let hint = probe(&client, server.addr(), "room:arcade")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(hint.endpoint, server.id().to_string());
            assert_eq!(hint.service, "room:arcade");
            assert!(
                probe(&client, server.addr(), "presence:other")
                    .await
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            probe(&client, first.addr(), "replay:arcade")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            probe(&client, second.addr(), "replay:arcade")
                .await
                .unwrap()
                .is_some()
        );
        a.shutdown().await.unwrap();
        b.shutdown().await.unwrap();
        client.close().await;
    }
}

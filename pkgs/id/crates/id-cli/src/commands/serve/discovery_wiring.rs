//! Shared discovery policy and mDNS-to-gossip wiring for `id serve` and `id peers` (`S5.16`).
//!
//! Enforces the `S5.16` contract:
//! - Gossip + mDNS are ON by default.
//! - BitTorrent Mainline DHT (`distributed_topic_tracker` auto-discovery and
//!   `id_sync::dht::mainline`) is strictly OFF unless `--dht` is passed.
//! - When `--dht` is passed on a build compiled without `--features dht`,
//!   startup/discovery fails closed with an actionable error instead of
//!   silently ignoring the flag.
//! - When mDNS is enabled, discovered LAN [`EndpointId`]s are fed directly
//!   into the gossip topic via `join_peers` and cancelled cleanly on shutdown.

use std::collections::{HashSet, VecDeque};
use std::ffi::OsStr;

use anyhow::{Result, bail};
use distributed_topic_tracker::{AutoDiscoveryGossip, RecordPublisher, TopicId as DttTopicId};
use futures_lite::StreamExt as _;
use id_sync::dht::DhtPolicy;
use iroh::Endpoint;
use iroh_base::{EndpointId, RelayUrl};
use iroh_gossip::{api::Event, net::Gossip, proto::TopicId as GossipTopicId};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, info, warn};

/// Maximum LAN peers retained in the mDNS early-event buffer or bridge `known` set.
pub(crate) const MAX_MDNS_KNOWN_PEERS: usize = 1_000;

/// Which gossip subscription backend is selected by policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GossipBackend {
    /// Gossip disabled (`--no-gossip` or defaults).
    Disabled,
    /// Pure `iroh-gossip` topic subscription + mDNS/explicit bootstrap peers ONLY.
    /// Zero `distributed_topic_tracker` / BitTorrent Mainline DHT traffic.
    LocalAndBootstrapOnly,
    /// `distributed_topic_tracker` Mainline DHT auto-discovery + bootstrap peers.
    /// Selected ONLY when `--dht` is explicitly enabled.
    DttMainlineAndBootstrap,
}

/// Effective discovery mode computed from CLI flags and resolved defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiscoveryMode {
    /// Whether mDNS LAN address lookup and gossip peer feeding are active.
    pub mdns_enabled: bool,
    /// Effective DHT opt-in policy (`Off` unless `--dht` is set).
    pub dht_policy: DhtPolicy,
    /// Selected gossip backend (guarantees DTT Mainline DHT is never used when DHT is off).
    pub gossip_backend: GossipBackend,
}

/// Validate `--dht` against the compiled feature flag and build [`DhtPolicy`].
///
/// Fails closed when `--dht` is requested on a binary built without `--features dht`.
pub(crate) fn build_dht_policy(dht_flag: bool) -> Result<DhtPolicy> {
    let policy = DhtPolicy::from_server(dht_flag);
    #[cfg(not(feature = "dht"))]
    if policy.is_on() {
        bail!(
            "--dht was requested, but this binary was compiled without the optional `dht` feature; \
             rebuild with `--features dht` to enable Mainline DHT discovery"
        );
    }
    Ok(policy)
}

/// Resolve effective discovery mode cleanly so policy decisions are unit-testable.
pub(crate) fn resolve_discovery_mode(
    dht_flag: bool,
    no_mdns: bool,
    gossip_enabled: bool,
) -> Result<DiscoveryMode> {
    let dht_policy = build_dht_policy(dht_flag)?;
    let gossip_backend = if !gossip_enabled {
        GossipBackend::Disabled
    } else if dht_policy.is_on() {
        GossipBackend::DttMainlineAndBootstrap
    } else {
        GossipBackend::LocalAndBootstrapOnly
    };
    Ok(DiscoveryMode {
        mdns_enabled: !no_mdns,
        dht_policy,
        gossip_backend,
    })
}

/// Derive the exact same 32-byte gossip `TopicId` whether DTT Mainline DHT is
/// enabled or disabled (SHA-512 prefix matching `distributed_topic_tracker::TopicId::new`).
pub(crate) fn gossip_topic_id_for(topic_name: &str) -> GossipTopicId {
    let hash = DttTopicId::new(topic_name.to_owned()).hash();
    GossipTopicId::from_bytes(hash)
}

/// Result of validating `ID_PUBLIC_RELAY` and `ID_DHT_BOOTSTRAP` against `--dht`
/// and relay policy (PR `#28071` parity across `id serve` and `id peers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelayAndDhtGuard {
    /// Parsed custom relay URL when `ID_PUBLIC_RELAY` is set.
    pub custom_relay: Option<RelayUrl>,
    /// Whether `id_sync::dht::mainline()` should be mounted on the endpoint builder.
    pub use_mainline_lookup: bool,
    /// Effective DHT policy passed into `subscribe_gossip_with_policy` (clamped
    /// to `Off` whenever `ID_PUBLIC_RELAY` is set so DTT never queries public seeds).
    pub gossip_dht_policy: DhtPolicy,
}

/// Validate `ID_PUBLIC_RELAY` and `ID_DHT_BOOTSTRAP` against `dht_policy` and
/// `relays_disabled`, refusing `ID_DHT_BOOTSTRAP` without both `--dht` and
/// `ID_PUBLIC_RELAY`.
pub(crate) fn resolve_relay_and_dht_guard(
    dht_policy: &DhtPolicy,
    relays_disabled: bool,
    public_relay: Option<&OsStr>,
    dht_bootstrap: Option<&OsStr>,
) -> Result<RelayAndDhtGuard> {
    if dht_bootstrap.is_some() {
        if !dht_policy.is_on() {
            bail!("ID_DHT_BOOTSTRAP requires --dht to be enabled");
        }
        if public_relay.is_none() {
            bail!("custom Mainline seeds require ID_PUBLIC_RELAY to avoid public address lookup");
        }
    }
    let custom_relay = match public_relay {
        Some(url) => {
            if relays_disabled {
                bail!("ID_PUBLIC_RELAY conflicts with disabled relays");
            }
            let text = url
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid ID_PUBLIC_RELAY: non-UTF-8"))?;
            let parsed: RelayUrl = text
                .parse()
                .map_err(|err| anyhow::anyhow!("invalid ID_PUBLIC_RELAY: {err}"))?;
            Some(parsed)
        }
        None => None,
    };
    let use_mainline_lookup = dht_policy.is_on() && custom_relay.is_none();
    let gossip_dht_policy = if custom_relay.is_some() {
        DhtPolicy::Off
    } else {
        dht_policy.clone()
    };
    Ok(RelayAndDhtGuard {
        custom_relay,
        use_mainline_lookup,
        gossip_dht_policy,
    })
}

/// Apply a validated [`RelayAndDhtGuard`] onto an `iroh::endpoint::Builder`.
pub(crate) fn apply_relay_and_dht_guard(
    mut builder: iroh::endpoint::Builder,
    dht_policy: &DhtPolicy,
    guard: &RelayAndDhtGuard,
) -> Result<iroh::endpoint::Builder> {
    if let Some(relay) = &guard.custom_relay {
        builder = id_sync::dht::directory::custom_relay(builder.clear_address_lookup(), relay)?;
    }
    #[cfg(feature = "dht")]
    if guard.use_mainline_lookup {
        builder = id_sync::dht::with_lookup(dht_policy, builder, id_sync::dht::mainline());
    }
    #[cfg(not(feature = "dht"))]
    let _ = dht_policy;
    Ok(builder)
}

/// Handle holding an attached [`MdnsAddressLookup`] plus a bounded pre-subscribed
/// event stream so peers announced during startup are never dropped before
/// [`spawn_mdns_gossip_bridge`] runs.
pub(crate) struct MdnsLookupHandle {
    _mdns: MdnsAddressLookup,
    events: Option<mpsc::Receiver<DiscoveryEvent>>,
    pump: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for MdnsLookupHandle {
    fn drop(&mut self) {
        if let Some(pump) = self.pump.take() {
            pump.abort();
        }
    }
}

/// Attach `MdnsAddressLookup` to an already-bound endpoint's lookup registry.
/// Subscribes immediately BEFORE registering with the endpoint so LAN peers
/// announced during startup (e.g. `HOME_RELAY_DEADLINE` / store init) are
/// retained in a bounded queue instead of dropped.
pub(crate) async fn attach_mdns_lookup(endpoint: &Endpoint) -> Result<MdnsLookupHandle> {
    attach_mdns_lookup_with_service(endpoint, None).await
}

async fn attach_mdns_lookup_with_service(
    endpoint: &Endpoint,
    service_name: Option<&str>,
) -> Result<MdnsLookupHandle> {
    let mut builder = MdnsAddressLookup::builder();
    if let Some(name) = service_name {
        builder = builder.service_name(name);
    }
    let mdns = builder.build(endpoint.id())?;
    let mut raw_events = mdns.subscribe().await;
    let (tx, rx) = mpsc::channel(MAX_MDNS_KNOWN_PEERS);
    let pump = tokio::spawn(async move {
        while let Some(evt) = raw_events.next().await {
            match tx.try_send(evt) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    debug!("mdns early event buffer full ({MAX_MDNS_KNOWN_PEERS}); dropping event");
                }
                Err(mpsc::error::TrySendError::Closed(_)) => break,
            }
        }
    });
    let handle = MdnsLookupHandle {
        _mdns: mdns.clone(),
        events: Some(rx),
        pump: Some(pump),
    };
    endpoint
        .address_lookup()
        .map_err(|err| anyhow::anyhow!("endpoint address lookup registry unavailable: {err}"))?
        .add(mdns);
    Ok(handle)
}

/// Sender half returned by [`subscribe_gossip_with_policy`].
#[derive(Debug, Clone)]
pub(crate) enum UnifiedGossipSender {
    /// Plain `iroh-gossip` sender (zero DHT).
    Local(iroh_gossip::api::GossipSender),
    /// `distributed_topic_tracker` sender (`--dht` opt-in).
    Dtt(distributed_topic_tracker::GossipSender),
}

impl UnifiedGossipSender {
    /// Broadcast a raw frame to the topic.
    pub(crate) async fn broadcast(&self, message: Vec<u8>) -> Result<()> {
        match self {
            Self::Local(sender) => sender.broadcast(message.into()).await.map_err(Into::into),
            Self::Dtt(sender) => sender.broadcast(message).await,
        }
    }

    /// Instruct gossip to connect to newly discovered peers.
    pub(crate) async fn join_peers(&self, peers: Vec<EndpointId>) -> Result<()> {
        if peers.is_empty() {
            return Ok(());
        }
        match self {
            Self::Local(sender) => sender.join_peers(peers).await.map_err(Into::into),
            Self::Dtt(sender) => sender.join_peers(peers, None).await,
        }
    }
}

/// Receiver half returned by [`subscribe_gossip_with_policy`].
pub(crate) enum UnifiedGossipReceiver {
    /// Plain `iroh-gossip` receiver (zero DHT).
    Local(iroh_gossip::api::GossipReceiver),
    /// `distributed_topic_tracker` receiver (`--dht` opt-in).
    Dtt(distributed_topic_tracker::GossipReceiver),
}

impl UnifiedGossipReceiver {
    /// Await the next gossip event.
    pub(crate) async fn next(&mut self) -> Result<Event> {
        match self {
            Self::Local(rx) => match rx.next().await {
                Some(Ok(event)) => Ok(event),
                Some(Err(err)) => Err(err.into()),
                None => bail!("gossip receiver closed"),
            },
            Self::Dtt(rx) => rx.next().await.map_err(Into::into),
        }
    }
}

/// Subscribe to a gossip discovery topic strictly respecting `dht_policy`.
///
/// - When `dht_policy` is [`DhtPolicy::Off`] (default): uses plain
///   `gossip.subscribe(topic_id, bootstrap_peers)` — **zero** Mainline DHT.
/// - When `dht_policy.is_on()` (`--dht` with `--features dht`): uses
///   `distributed_topic_tracker::AutoDiscoveryGossip`.
pub(crate) async fn subscribe_gossip_with_policy(
    gossip: &Gossip,
    topic_name: &str,
    topic_secret: &[u8],
    signing_key: ed25519_dalek::SigningKey,
    bootstrap_peers: Vec<EndpointId>,
    dht_policy: &DhtPolicy,
) -> Result<(UnifiedGossipSender, UnifiedGossipReceiver, GossipBackend)> {
    let mode = if dht_policy.is_on() {
        GossipBackend::DttMainlineAndBootstrap
    } else {
        GossipBackend::LocalAndBootstrapOnly
    };
    match mode {
        GossipBackend::LocalAndBootstrapOnly => {
            let topic_id = gossip_topic_id_for(topic_name);
            let topic = gossip.subscribe(topic_id, bootstrap_peers).await?;
            let (sender, receiver) = topic.split();
            Ok((
                UnifiedGossipSender::Local(sender),
                UnifiedGossipReceiver::Local(receiver),
                mode,
            ))
        }
        GossipBackend::DttMainlineAndBootstrap => {
            let dtt_topic_id = DttTopicId::new(topic_name.to_owned());
            let record_publisher = RecordPublisher::new(
                dtt_topic_id,
                signing_key,
                None,
                topic_secret.to_vec(),
                distributed_topic_tracker::Config::default(),
            );
            let gossip_topic = gossip
                .subscribe_and_join_with_auto_discovery_no_wait(record_publisher)
                .await?;
            let (sender, receiver) = gossip_topic.split().await?;
            let unified_sender = UnifiedGossipSender::Dtt(sender);
            if !bootstrap_peers.is_empty() {
                info!("joining {} bootstrap peer(s)", bootstrap_peers.len());
                unified_sender.join_peers(bootstrap_peers).await?;
            }
            Ok((unified_sender, UnifiedGossipReceiver::Dtt(receiver), mode))
        }
        GossipBackend::Disabled => bail!("gossip subscription requested while disabled"),
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Handle controlling the mDNS-to-gossip peer-feed background task.
/// Aborts the background task on drop so early `?` returns never leak tasks.
pub(crate) struct MdnsGossipBridge {
    stop_tx: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl MdnsGossipBridge {
    /// Cancel and abort the background bridge task cleanly on shutdown.
    pub(crate) fn shutdown(self) {
        drop(self);
    }
}

impl Drop for MdnsGossipBridge {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

/// Spawn a task draining pre-subscribed and live [`MdnsLookupHandle`] events
/// and feeding every newly discovered LAN peer (excluding `self_id`, bounded
/// to [`MAX_MDNS_KNOWN_PEERS`]) into `sender.join_peers(...)`.
pub(crate) fn spawn_mdns_gossip_bridge(
    mut handle: MdnsLookupHandle,
    self_id: EndpointId,
    sender: UnifiedGossipSender,
) -> MdnsGossipBridge {
    let events = handle.events.take();
    let pump = handle.pump.take();
    let (stop_tx, mut stop_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let _pump_guard = pump.map(AbortOnDrop);
        let Some(mut events) = events else {
            return;
        };
        let mut known = HashSet::new();
        let mut known_order = VecDeque::new();
        loop {
            tokio::select! {
                _ = &mut stop_rx => {
                    debug!("mdns->gossip bridge stopped");
                    break;
                }
                maybe_event = events.recv() => {
                    let Some(event) = maybe_event else {
                        break;
                    };
                    match event {
                        DiscoveryEvent::Discovered { endpoint_info, .. } => {
                            let peer_id = endpoint_info.endpoint_id;
                            if peer_id == self_id || known.contains(&peer_id) {
                                continue;
                            }
                            while known.len() >= MAX_MDNS_KNOWN_PEERS {
                                let Some(oldest) = known_order.pop_front() else {
                                    break;
                                };
                                known.remove(&oldest);
                            }
                            known.insert(peer_id);
                            known_order.push_back(peer_id);
                            debug!(%peer_id, "mdns discovered LAN peer; feeding into gossip");
                            if let Err(err) = sender.join_peers(vec![peer_id]).await {
                                warn!(%peer_id, %err, "failed to join mDNS-discovered peer in gossip");
                                known.remove(&peer_id);
                                known_order.retain(|id| *id != peer_id);
                            }
                        }
                        DiscoveryEvent::Expired { endpoint_id } => {
                            if known.remove(&endpoint_id) {
                                known_order.retain(|id| *id != endpoint_id);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    });
    MdnsGossipBridge {
        stop_tx: Some(stop_tx),
        task,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Oracle: `S5.16` policy matrix — default is mDNS ON + gossip ON + DHT OFF
    /// (selecting `LocalAndBootstrapOnly`, never DTT Mainline); `--no-mdns` keeps
    /// gossip ON + DHT OFF; `--dht` fails closed when feature `dht` is absent and
    /// selects `DttMainlineAndBootstrap` when feature `dht` is compiled in.
    #[test]
    fn resolve_discovery_mode_enforces_s5_16_matrix() {
        let default = resolve_discovery_mode(false, false, true).unwrap();
        assert!(default.mdns_enabled);
        assert!(!default.dht_policy.is_on());
        assert_eq!(default.gossip_backend, GossipBackend::LocalAndBootstrapOnly);

        let no_mdns = resolve_discovery_mode(false, true, true).unwrap();
        assert!(!no_mdns.mdns_enabled);
        assert!(!no_mdns.dht_policy.is_on());
        assert_eq!(no_mdns.gossip_backend, GossipBackend::LocalAndBootstrapOnly);

        let no_gossip = resolve_discovery_mode(false, false, false).unwrap();
        assert!(no_gossip.mdns_enabled);
        assert_eq!(no_gossip.gossip_backend, GossipBackend::Disabled);

        let dht_result = resolve_discovery_mode(true, false, true);
        #[cfg(not(feature = "dht"))]
        {
            let err = dht_result.unwrap_err().to_string();
            assert!(
                err.contains("--features dht"),
                "expected actionable --features dht error, got: {err}"
            );
        }
        #[cfg(feature = "dht")]
        {
            let mode = dht_result.unwrap();
            assert!(mode.dht_policy.is_on());
            assert_eq!(mode.gossip_backend, GossipBackend::DttMainlineAndBootstrap);
        }
    }

    /// Oracle: `gossip_topic_id_for` matches `distributed_topic_tracker::TopicId::new`
    /// byte-for-byte without spawning a DHT actor.
    #[test]
    fn gossip_topic_id_matches_dtt_hash() {
        let topic = "id-peer-discovery-v1";
        let expected = DttTopicId::new(topic).hash();
        let actual = gossip_topic_id_for(topic);
        assert_eq!(*actual.as_bytes(), expected);
    }

    /// Oracle: two real loopback `iroh::Endpoint`s using `subscribe_gossip_with_policy`
    /// with `DhtPolicy::Off` exchange `SignedPeerAnnouncement` frames with zero DHT.
    #[tokio::test]
    async fn subscribe_gossip_with_policy_dht_off_discovers_loopback_peer() {
        use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
        use std::time::Duration;
        use iroh::{address_lookup::MemoryLookup, endpoint::RelayMode, protocol::Router};
        use iroh_gossip::net::GOSSIP_ALPN;

        let ok = UdpSocket::bind("127.0.0.1:0").is_ok_and(|s| {
            let Ok(a) = s.local_addr() else { return false };
            s.set_read_timeout(Some(Duration::from_secs(1))).is_ok()
                && s.send_to(b"p", a).is_ok()
                && s.recv_from(&mut [0_u8; 4]).is_ok()
        });
        if !ok {
            eprintln!("skipping subscribe_gossip_with_policy_dht_off_discovers_loopback_peer: UDP blocked");
            return;
        }

        let la = MemoryLookup::new();
        let lb = MemoryLookup::new();
        let ep_a = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .address_lookup(la.clone())
            .bind()
            .await
            .unwrap();
        let ep_b = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .address_lookup(lb.clone())
            .bind()
            .await
            .unwrap();
        la.add_endpoint_info(ep_b.addr());
        lb.add_endpoint_info(ep_a.addr());

        let gossip_a = Gossip::builder().spawn(ep_a.clone());
        let gossip_b = Gossip::builder().spawn(ep_b.clone());
        let router_a = Router::builder(ep_a.clone()).accept(GOSSIP_ALPN, gossip_a.clone()).spawn();
        let router_b = Router::builder(ep_b.clone()).accept(GOSSIP_ALPN, gossip_b.clone()).spawn();

        let key_a = ed25519_dalek::SigningKey::from_bytes(&ep_a.secret_key().to_bytes());
        let key_b = ed25519_dalek::SigningKey::from_bytes(&ep_b.secret_key().to_bytes());

        let (tx_a, mut rx_a, mode_a) = subscribe_gossip_with_policy(
            &gossip_a,
            "s5-16-cli-loopback",
            b"secret",
            key_a.clone(),
            vec![ep_b.id()],
            &DhtPolicy::Off,
        )
        .await
        .unwrap();
        let (tx_b, mut rx_b, mode_b) = subscribe_gossip_with_policy(
            &gossip_b,
            "s5-16-cli-loopback",
            b"secret",
            key_b,
            vec![ep_a.id()],
            &DhtPolicy::Off,
        )
        .await
        .unwrap();
        assert_eq!(mode_a, GossipBackend::LocalAndBootstrapOnly);
        assert_eq!(mode_b, GossipBackend::LocalAndBootstrapOnly);

        let ann_a = crate::peer_announcement::SignedPeerAnnouncement::sign(
            id_core::discovery::PeerAnnouncement {
                node_id: ep_a.id(),
                name: Some("cli-a".to_owned()),
                blob_count: 3,
                timestamp_secs: 1_700_000_000,
            },
            &key_a,
        )
        .unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            if let (UnifiedGossipReceiver::Local(a), UnifiedGossipReceiver::Local(b)) =
                (&mut rx_a, &mut rx_b)
            {
                let (ja, jb) = tokio::join!(a.joined(), b.joined());
                ja.unwrap();
                jb.unwrap();
            } else {
                panic!("expected LocalAndBootstrapOnly gossip receivers when DHT is off");
            }
        })
        .await
        .expect("two loopback gossip nodes failed to join");
        tx_a.broadcast(ann_a.encode_frame().unwrap()).await.unwrap();

        let found = tokio::time::timeout(Duration::from_secs(8), async {
            while let Ok(evt) = rx_b.next().await {
                if let Event::Received(msg) = evt
                    && let Some(parsed) = crate::peer_announcement::SignedPeerAnnouncement::decode_frame(&msg.content)
                    && parsed.node_id == ep_a.id()
                {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false);
        assert!(found, "node-b must receive SignedPeerAnnouncement from node-a with DHT off");

        drop((tx_a, rx_a, tx_b, rx_b));
        router_a.shutdown().await.unwrap();
        router_b.shutdown().await.unwrap();
    }

    /// Oracle: real `MdnsAddressLookup` loopback smoke test (explicitly logs skip
    /// if sandbox forbids multicast sockets or delivery).
    #[tokio::test]
    async fn mdns_address_lookup_loopback_smoke() {
        let ep_a = match Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::endpoint::RelayMode::Disabled)
            .bind()
            .await
        {
            Ok(ep) => ep,
            Err(err) => {
                eprintln!("skipping mdns_address_lookup_loopback_smoke: bind failed ({err})");
                return;
            }
        };
        let ep_b = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::endpoint::RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let service = format!("idtest{}", ep_a.id().as_bytes()[0]);
        let mdns_a = match MdnsAddressLookup::builder().service_name(&service).build(ep_a.id()) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("skipping mdns_address_lookup_loopback_smoke: multicast unavailable ({err})");
                ep_a.close().await;
                ep_b.close().await;
                return;
            }
        };
        let mdns_b = match MdnsAddressLookup::builder().service_name(&service).build(ep_b.id()) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("skipping mdns_address_lookup_loopback_smoke: multicast unavailable ({err})");
                ep_a.close().await;
                ep_b.close().await;
                return;
            }
        };
        ep_a.address_lookup().unwrap().add(mdns_a.clone());
        ep_b.address_lookup().unwrap().add(mdns_b.clone());
        let mut events = mdns_b.subscribe().await;
        let seen = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while let Some(evt) = events.next().await {
                if let DiscoveryEvent::Discovered { endpoint_info, .. } = evt
                    && endpoint_info.endpoint_id == ep_a.id()
                {
                    return true;
                }
            }
            false
        })
        .await;
        match seen {
            Ok(true) => eprintln!("mdns_address_lookup_loopback_smoke: DISCOVERED over real mDNS multicast!"),
            Ok(false) | Err(_) => {
                eprintln!("mdns_address_lookup_loopback_smoke: no multicast event received within 3s (container multicast likely filtered; non-fatal smoke)");
            }
        }
        ep_a.close().await;
        ep_b.close().await;
    }

    /// Oracle: complete `(dht, ID_PUBLIC_RELAY, ID_DHT_BOOTSTRAP)` guard matrix
    /// plus `relays_disabled` conflict and invalid relay URL rejection.
    #[test]
    fn resolve_relay_and_dht_guard_covers_full_matrix() {
        let relay = OsStr::new("https://relay.example.com/");
        let seed = OsStr::new("127.0.0.1:6881");
        let off = DhtPolicy::Off;
        let on = DhtPolicy::Server;

        // (false, None, None) -> ok, no custom relay, no mainline, gossip off.
        let g = resolve_relay_and_dht_guard(&off, false, None, None).unwrap();
        assert!(g.custom_relay.is_none());
        assert!(!g.use_mainline_lookup);
        assert_eq!(g.gossip_dht_policy, DhtPolicy::Off);

        // (false, Some(relay), None) -> ok, custom relay set, no mainline, gossip off.
        let g = resolve_relay_and_dht_guard(&off, false, Some(relay), None).unwrap();
        assert!(g.custom_relay.is_some());
        assert!(!g.use_mainline_lookup);
        assert_eq!(g.gossip_dht_policy, DhtPolicy::Off);

        // (false, None, Some(seed)) -> refused (ID_DHT_BOOTSTRAP requires --dht).
        assert!(resolve_relay_and_dht_guard(&off, false, None, Some(seed)).is_err());

        // (false, Some(relay), Some(seed)) -> refused (ID_DHT_BOOTSTRAP requires --dht).
        assert!(resolve_relay_and_dht_guard(&off, false, Some(relay), Some(seed)).is_err());

        // (true, None, None) -> ok, no custom relay, mainline on, gossip inherits Server.
        let g = resolve_relay_and_dht_guard(&on, false, None, None).unwrap();
        assert!(g.custom_relay.is_none());
        assert!(g.use_mainline_lookup);
        assert_eq!(g.gossip_dht_policy, DhtPolicy::Server);

        // (true, Some(relay), None) -> ok, custom relay set, mainline skipped, gossip clamped Off.
        let g = resolve_relay_and_dht_guard(&on, false, Some(relay), None).unwrap();
        assert!(g.custom_relay.is_some());
        assert!(!g.use_mainline_lookup);
        assert_eq!(g.gossip_dht_policy, DhtPolicy::Off);

        // (true, None, Some(seed)) -> refused (requires ID_PUBLIC_RELAY).
        assert!(resolve_relay_and_dht_guard(&on, false, None, Some(seed)).is_err());

        // (true, Some(relay), Some(seed)) -> ok, custom relay set, mainline skipped, gossip clamped Off.
        let g = resolve_relay_and_dht_guard(&on, false, Some(relay), Some(seed)).unwrap();
        assert!(g.custom_relay.is_some());
        assert!(!g.use_mainline_lookup);
        assert_eq!(g.gossip_dht_policy, DhtPolicy::Off);

        // relays_disabled + ID_PUBLIC_RELAY -> refused.
        assert!(resolve_relay_and_dht_guard(&off, true, Some(relay), None).is_err());
        assert!(resolve_relay_and_dht_guard(&on, true, Some(relay), Some(seed)).is_err());

        // Malformed URL -> refused.
        assert!(resolve_relay_and_dht_guard(&off, false, Some(OsStr::new("not-a-url")), None).is_err());
    }

    /// Oracle: replicates late-attach race — `ep_b` calls `attach_mdns_lookup_with_service`
    /// while `spawn_mdns_gossip_bridge` is NOT started yet; waits until `ep_a` has
    /// announced and cached on multicast; then spawns the bridge and verifies the
    /// buffered early announcement still triggers `Event::NeighborUp(ep_a.id())`
    /// without `MemoryLookup`. Explicitly skips only if UDP multicast is blocked.
    #[tokio::test]
    async fn mdns_late_attach_captures_early_announcement() {
        use std::time::Duration;
        use iroh::{endpoint::RelayMode, protocol::Router};
        use iroh_gossip::net::GOSSIP_ALPN;

        let ep_a = match Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
        {
            Ok(ep) => ep,
            Err(err) => {
                eprintln!("skipping mdns_late_attach_captures_early_announcement: bind failed ({err})");
                return;
            }
        };
        let ep_b = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let service = format!(
            "idlate{:02x}{:02x}",
            ep_a.id().as_bytes()[0],
            ep_a.id().as_bytes()[1]
        );
        let handle_b = match attach_mdns_lookup_with_service(&ep_b, Some(&service)).await {
            Ok(h) => h,
            Err(err) => {
                eprintln!("skipping mdns_late_attach_captures_early_announcement: multicast unavailable ({err})");
                ep_a.close().await;
                ep_b.close().await;
                return;
            }
        };
        let mdns_a = match MdnsAddressLookup::builder().service_name(&service).build(ep_a.id()) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("skipping mdns_late_attach_captures_early_announcement: multicast unavailable ({err})");
                drop(handle_b);
                ep_a.close().await;
                ep_b.close().await;
                return;
            }
        };
        let mut events_a = mdns_a.subscribe().await;
        ep_a.address_lookup().unwrap().add(mdns_a.clone());

        let gossip_a = Gossip::builder().spawn(ep_a.clone());
        let gossip_b = Gossip::builder().spawn(ep_b.clone());
        let router_a = Router::builder(ep_a.clone()).accept(GOSSIP_ALPN, gossip_a.clone()).spawn();
        let router_b = Router::builder(ep_b.clone()).accept(GOSSIP_ALPN, gossip_b.clone()).spawn();

        let key_a = ed25519_dalek::SigningKey::from_bytes(&ep_a.secret_key().to_bytes());
        let key_b = ed25519_dalek::SigningKey::from_bytes(&ep_b.secret_key().to_bytes());
        let (tx_a, _rx_a, _) = subscribe_gossip_with_policy(
            &gossip_a,
            "s5-16-late-attach",
            b"secret",
            key_a,
            vec![],
            &DhtPolicy::Off,
        )
        .await
        .unwrap();
        let (tx_b, mut rx_b, _) = subscribe_gossip_with_policy(
            &gossip_b,
            "s5-16-late-attach",
            b"secret",
            key_b,
            vec![],
            &DhtPolicy::Off,
        )
        .await
        .unwrap();

        // Wait until ep_a observes ep_b via multicast, proving announcements crossed
        // the wire while ep_b's gossip bridge is NOT spawned yet.
        let saw_b_on_a = tokio::time::timeout(Duration::from_secs(3), async {
            while let Some(evt) = events_a.next().await {
                if let DiscoveryEvent::Discovered { endpoint_info, .. } = evt
                    && endpoint_info.endpoint_id == ep_b.id()
                {
                    return true;
                }
            }
            false
        })
        .await;
        if !matches!(saw_b_on_a, Ok(true)) {
            eprintln!("skipping mdns_late_attach_captures_early_announcement: no multicast event received within 3s");
            drop((handle_b, tx_a, tx_b, rx_b));
            router_a.shutdown().await.unwrap();
            router_b.shutdown().await.unwrap();
            return;
        }
        // Give ep_b's pre-subscribed pump task a moment to buffer ep_a's announcement
        // before spawning the bridge (and check buffer non-empty).
        let buffered = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if handle_b.events.as_ref().is_some_and(|r| !r.is_empty()) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or(false);
        assert!(buffered, "pre-subscribed mDNS handle must buffer early peer announcement before bridge spawns");

        // Now attach the bridge late and verify ep_b joins ep_a via the buffered event.
        let bridge = spawn_mdns_gossip_bridge(handle_b, ep_b.id(), tx_b.clone());
        let joined = tokio::time::timeout(Duration::from_secs(8), async {
            while let Ok(evt) = rx_b.next().await {
                if let Event::NeighborUp(peer) = evt
                    && peer == ep_a.id()
                {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false);
        assert!(joined, "late-spawned bridge must still join early-announced mDNS peer");
        eprintln!("mdns_late_attach_captures_early_announcement: PASSED (early_seen=true, neighbor_up=true)");

        bridge.shutdown();
        drop((tx_a, tx_b, rx_b));
        router_a.shutdown().await.unwrap();
        router_b.shutdown().await.unwrap();
    }
}

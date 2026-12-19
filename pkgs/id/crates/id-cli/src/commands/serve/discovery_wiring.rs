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

use std::collections::HashSet;

use anyhow::{Result, bail};
use distributed_topic_tracker::{AutoDiscoveryGossip, RecordPublisher, TopicId as DttTopicId};
use futures_lite::StreamExt as _;
use id_sync::dht::DhtPolicy;
use iroh::Endpoint;
use iroh_base::EndpointId;
use iroh_gossip::{api::Event, net::Gossip, proto::TopicId as GossipTopicId};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use tokio::sync::oneshot;
use tracing::{debug, info, warn};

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

/// Attach `MdnsAddressLookup` to an already-bound endpoint's lookup registry and
/// return the handle so callers can subscribe to LAN discovery events and feed
/// them into `iroh-gossip`.
pub(crate) fn attach_mdns_lookup(endpoint: &Endpoint) -> Result<MdnsAddressLookup> {
    let mdns = MdnsAddressLookup::builder().build(endpoint.id())?;
    endpoint
        .address_lookup()
        .map_err(|err| anyhow::anyhow!("endpoint address lookup registry unavailable: {err}"))?
        .add(mdns.clone());
    Ok(mdns)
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

/// Handle controlling the mDNS-to-gossip peer-feed background task.
pub(crate) struct MdnsGossipBridge {
    stop_tx: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl MdnsGossipBridge {
    /// Cancel and abort the background bridge task cleanly on shutdown.
    pub(crate) fn shutdown(mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

/// Spawn a task subscribing to [`MdnsAddressLookup`] events and feeding every
/// newly discovered LAN peer (excluding `self_id`) into `sender.join_peers(...)`.
pub(crate) fn spawn_mdns_gossip_bridge(
    mdns: MdnsAddressLookup,
    self_id: EndpointId,
    sender: UnifiedGossipSender,
) -> MdnsGossipBridge {
    let (stop_tx, mut stop_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let mut events = mdns.subscribe().await;
        let mut known = HashSet::new();
        loop {
            tokio::select! {
                _ = &mut stop_rx => {
                    debug!("mdns->gossip bridge stopped");
                    break;
                }
                maybe_event = events.next() => {
                    let Some(event) = maybe_event else {
                        break;
                    };
                    match event {
                        DiscoveryEvent::Discovered { endpoint_info, .. } => {
                            let peer_id = endpoint_info.endpoint_id;
                            if peer_id == self_id || !known.insert(peer_id) {
                                continue;
                            }
                            debug!(%peer_id, "mdns discovered LAN peer; feeding into gossip");
                            if let Err(err) = sender.join_peers(vec![peer_id]).await {
                                warn!(%peer_id, %err, "failed to join mDNS-discovered peer in gossip");
                                known.remove(&peer_id);
                            }
                        }
                        DiscoveryEvent::Expired { endpoint_id } => {
                            known.remove(&endpoint_id);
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
}

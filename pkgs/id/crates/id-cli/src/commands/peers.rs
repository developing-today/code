//! Peers command -- discover and list known peers.
//!
//! This module implements the `peers` command which discovers other `id`
//! servers using gossip-based networking, RPC queries, or both.
//!
//! # Discovery Modes
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────────┐
//! │                        cmd_peers                                │
//! └─────────────────────────────────────────────────────────────────┘
//!                              │
//!          ┌───────────────────┼───────────────────┐
//!          ▼                   ▼                   ▼
//! ┌─────────────────┐ ┌─────────────────┐ ┌─────────────────┐
//! │   RPC Mode      │ │  Gossip Mode    │ │   Default       │
//! │ --rpc           │ │ --gossip        │ │ (try RPC, then  │
//! │                 │ │                 │ │  fall back to   │
//! │ ListPeers via   │ │ Join topic,     │ │  gossip)        │
//! │ MetaProtocol    │ │ collect announces│ │                 │
//! └─────────────────┘ └─────────────────┘ └─────────────────┘
//! ```
//!
//! # Depth-Based Crawling
//!
//! The `--depth` flag enables recursive peer discovery:
//! - Depth 0: Only return directly known peers
//! - Depth 1: Query each known peer's peer list (default)
//! - Depth N: Recursively query up to N levels deep
//!
//! Safeguards:
//! - `--max-peers` caps total discovered peers (default: 1000)
//! - `--timeout` limits per-crawl time (default: 30s)
//! - Visited node tracking prevents cycles
//!
//! # Examples
//!
//! ```bash
//! # List peers from local serve
//! id peers
//!
//! # List peers from a remote node
//! id peers abc123...def456
//!
//! # Deep crawl up to 3 levels
//! id peers --depth 3
//!
//! # Direct gossip discovery (no serve needed)
//! id peers --gossip
//!
//! # Gossip with custom topic
//! id peers --gossip --topic my-net --topic-secret my-secret
//! ```

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};
use iroh_base::EndpointId;
use iroh_mdns_address_lookup::MdnsAddressLookup;

use crate::peer_announcement::SignedPeerAnnouncement;
use crate::protocol::{AbuseCountersRow, AbusePolicyView, MetaRequest, MetaResponse};
use crate::{CLIENT_KEY_FILE, META_ALPN, is_node_id};
use id_core::discovery::{PeerAnnouncement, PeerDiscovery, resolve_config};
use id_store::store::load_or_create_keypair;

use super::client::create_local_client_endpoint;
use super::serve::get_serve_info;
use super::text::plain_field;

/// Options for the peers command.
#[derive(Debug)]
pub struct PeersOptions {
    /// Use gossip only (join topic, collect announcements).
    pub gossip: bool,
    /// Use RPC only (query server's `ListPeers`).
    pub rpc: bool,
    /// Recursive depth for peer crawling (default 1, 0 = no crawl).
    pub depth: i32,
    /// Hard cap on total peers discovered.
    pub max_peers: usize,
    /// Per-crawl timeout in seconds.
    pub timeout_secs: u64,
    /// Comma-separated seed node IDs for gossip bootstrapping.
    pub bootstrap: Vec<String>,
    /// Gossip topic name.
    pub topic: Option<String>,
    /// Shared secret for topic access control.
    pub topic_secret: Option<String>,
    /// Skip default bootstrap nodes from `defaults.json`.
    pub no_default_bootstrap: bool,
    /// Skip default topic/secret from `defaults.json`.
    pub no_default_topic: bool,
    /// Disable relay servers.
    pub no_relay: bool,
    /// Disable mDNS local peer discovery.
    pub no_mdns: bool,
    /// Enable BitTorrent Mainline DHT peer discovery (requires `--features dht`).
    pub dht: bool,
    /// Show the local serve instance's per-peer abuse counters instead of
    /// listing peers (local serve only).
    pub abuse: bool,
}

/// Validate `ID_DHT_BOOTSTRAP` syntax locally even for local-only peer commands
/// (`--abuse`, `--rpc` without a remote node) without enforcing `--dht` when
/// DHT itself is not invoked by the local query.
pub(crate) fn validate_local_dht_bootstrap_env(
    dht_bootstrap: Option<&std::ffi::OsStr>,
) -> Result<()> {
    if let Some(raw) = dht_bootstrap {
        super::serve::discovery_wiring::validate_dht_bootstrap(raw)?;
    }
    Ok(())
}

/// Runs the peers discovery command.
///
/// Discovers peers via RPC (querying a serve instance), gossip (joining
/// a topic and collecting announcements), or both (default).
///
/// # Arguments
///
/// * `node` - Optional specific node to query (64-char hex node ID)
/// * `options` - Configuration for discovery behavior
///
/// # Output
///
/// Prints discovered peers in tab-separated format:
/// ```text
/// <node_id>\t<name>\t<blob_count>\t<timestamp>
/// ```
///
/// Peer names arrive over unsigned gossip and are stored and served verbatim,
/// so the printer is where row structure is protected: a name containing a
/// tab, CR, LF or other structure-breaking character is quoted and escaped by
/// [`plain_field`] instead of shifting a column or forging a row (#1613).
pub async fn cmd_peers(node: Option<String>, options: PeersOptions) -> Result<()> {
    if options.depth < 0 {
        bail!(
            "peer crawl depth must be non-negative, got {}",
            options.depth
        );
    }
    let dht_policy = super::serve::discovery_wiring::build_dht_policy(options.dht)?;
    validate_local_dht_bootstrap_env(std::env::var_os("ID_DHT_BOOTSTRAP").as_deref())?;

    if options.abuse {
        if options.gossip {
            bail!(
                "--abuse cannot be combined with --gossip: abuse counters come from the local serve instance only"
            );
        }
        if node.is_some() {
            bail!(
                "--abuse cannot be combined with a remote node ID: abuse counters come from the local serve instance only"
            );
        }
        let (rows, policy) = query_local_abuse_counters().await?;
        print!("{}", format_abuse_report(&rows, policy.as_ref()));
        return Ok(());
    }

    let mut all_peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();

    // Determine mode
    let use_rpc = options.rpc || !options.gossip;
    let use_gossip = options.gossip || !options.rpc;

    // Try RPC first
    if use_rpc {
        let rpc_peers = if let Some(ref node_str) = node {
            // Query specific remote node
            query_remote_peers(node_str, options.no_relay, options.no_mdns, &dht_policy).await?
        } else {
            // Try local serve
            match query_local_peers().await {
                Ok(peers) => peers,
                Err(e) => {
                    if options.rpc {
                        // User explicitly requested RPC, fail if no serve
                        return Err(e);
                    }
                    // Default mode: RPC failed, will try gossip
                    Vec::new()
                }
            }
        };

        merge_capped(
            &mut all_peers,
            rpc_peers.iter().cloned(),
            options.max_peers,
            "RPC results",
        );

        // Depth crawling via RPC
        if options.depth != 0 && !rpc_peers.is_empty() {
            let crawled = crawl_peers(
                &rpc_peers,
                options.depth,
                options.max_peers,
                options.timeout_secs,
                options.no_relay,
                options.no_mdns,
                &dht_policy,
            )
            .await?;
            merge_capped(&mut all_peers, crawled, options.max_peers, "crawl results");
        }
    }

    // Try gossip if needed
    if use_gossip && (all_peers.is_empty() || options.gossip) {
        let retained: HashSet<EndpointId> = all_peers.keys().copied().collect();
        let gossip_peers = discover_via_gossip(&options, &retained).await;
        match gossip_peers {
            Ok(peers) => {
                merge_capped(&mut all_peers, peers, options.max_peers, "gossip results");
            }
            Err(e) => {
                if options.gossip {
                    // User explicitly requested gossip, fail if it errors
                    return Err(e);
                }
                // Default mode: gossip failed, just use RPC results
                tracing::debug!("gossip discovery failed: {}", e);
            }
        }
    }

    // Output results
    if all_peers.is_empty() {
        println!("(no peers discovered)");
    } else {
        let mut peers: Vec<_> = all_peers.into_values().collect();
        peers.sort_by_key(|a| a.node_id.to_string());
        for peer in peers {
            println!("{}", format_peer_row(&peer));
        }
    }

    Ok(())
}

/// One peer as the four tab-separated fields of the `id peers` row:
/// `<node_id>\t<name>\t<blob_count>\t<timestamp>`.
///
/// The name comes from an unsigned gossip announcement and is stored and
/// served verbatim, so it is rendered through [`plain_field`]: a name holding
/// a tab, CR, LF or other structure-breaking character is quoted and escaped
/// instead of shifting columns or forging a row (#1613).
pub(crate) fn format_peer_row(peer: &PeerAnnouncement) -> String {
    let name = peer
        .name
        .as_deref()
        .map_or_else(|| "-".to_owned(), plain_field);
    format!(
        "{}\t{}\t{}\t{}",
        peer.node_id, name, peer.blob_count, peer.timestamp_secs
    )
}

/// Outcome of offering one peer to a capped collection (#1765).
#[derive(Debug, PartialEq, Eq)]
enum PeerOffer {
    /// New unique node ID, inserted; consumes one cap slot.
    Added,
    /// Known node ID: the stored announcement is refreshed in place;
    /// updates do not consume a cap slot.
    Updated,
    /// New node ID refused because the collection is already at the cap.
    Capped,
}

/// Offers `peer` to `peers`, enforcing the global `--max-peers` hard cap
/// on unique node IDs (#1765). The cap is consulted at every insertion
/// site — seeds, RPC responses, crawl merges, gossip collection, and the
/// combined-mode merge in [`cmd_peers`] — so no single oversized
/// response or announcement stream can grow a retained collection past
/// it. A cap of 0 refuses every new peer.
///
/// A duplicate never consumes a cap slot, and it only replaces the
/// stored record when it is at least as fresh: `ListPeers` serves each
/// server's independent discovery snapshot, so an older crawl snapshot
/// must not roll back a newer RPC record. Equal timestamps keep the
/// existing arrival-order behavior (the later record wins), matching
/// [`merge_capped`].
fn offer_peer(
    peers: &mut HashMap<EndpointId, PeerAnnouncement>,
    peer: PeerAnnouncement,
    max_peers: usize,
) -> PeerOffer {
    if let Some(existing) = peers.get(&peer.node_id) {
        if peer.timestamp_secs >= existing.timestamp_secs {
            peers.insert(peer.node_id, peer);
        }
        return PeerOffer::Updated;
    }
    if peers.len() >= max_peers {
        return PeerOffer::Capped;
    }
    peers.insert(peer.node_id, peer);
    PeerOffer::Added
}

/// Merges `incoming` into `peers` under the `--max-peers` cap (#1765),
/// warning once when anything was refused.
///
/// Unlike a plain `break` on the first refusal, this keeps scanning
/// after the cap is hit: a refused peer is a *new* node id, but a later
/// entry may be an *update* to a peer already retained, and dropping it
/// would make the output depend on `HashMap` iteration order. The
/// collection still never grows past `max_peers`.
fn merge_capped(
    peers: &mut HashMap<EndpointId, PeerAnnouncement>,
    incoming: impl IntoIterator<Item = PeerAnnouncement>,
    max_peers: usize,
    source: &str,
) {
    let mut capped = false;
    for peer in incoming {
        if offer_peer(peers, peer, max_peers) == PeerOffer::Capped {
            capped = true;
        }
    }
    if capped {
        tracing::warn!(
            "peers: max-peers cap ({}) reached in {}; truncating",
            max_peers,
            source
        );
    }
}

/// Queries the local serve instance for its peer list via RPC.
async fn query_local_peers() -> Result<Vec<PeerAnnouncement>> {
    let serve_info = get_serve_info()
        .await
        .ok_or_else(|| anyhow::anyhow!("no local serve running"))?;

    let (endpoint, endpoint_addr) = create_local_client_endpoint(&serve_info).await?;
    let result = async {
        let meta_conn = id_core::connectivity::connect(&endpoint, endpoint_addr, META_ALPN).await?;
        let (mut send, mut recv) = meta_conn.open_bi().await?;
        let req = postcard::to_allocvec(&MetaRequest::ListPeers)?;
        send.write_all(&req).await?;
        send.finish()?;
        let resp_buf = crate::meta_client::read_capped_response(&mut recv).await?;
        let resp: MetaResponse = crate::protocol::decode_meta_exact(&resp_buf)?;
        meta_conn.close(0u32.into(), b"done");

        match resp {
            MetaResponse::ListPeers { peers } => Ok(peers),
            _ => Err(anyhow::anyhow!("unexpected response")),
        }
    }
    .await;
    endpoint.close().await;
    result
}

/// Queries the local serve instance for its per-peer abuse counters and the
/// policy rates they were charged against.
async fn query_local_abuse_counters() -> Result<(Vec<AbuseCountersRow>, Option<AbusePolicyView>)> {
    let serve_info = get_serve_info()
        .await
        .ok_or_else(|| anyhow::anyhow!("no local serve running"))?;

    let (endpoint, endpoint_addr) = create_local_client_endpoint(&serve_info).await?;
    let result = async {
        let meta_conn = id_core::connectivity::connect(&endpoint, endpoint_addr, META_ALPN).await?;
        let (mut send, mut recv) = meta_conn.open_bi().await?;
        let req = postcard::to_allocvec(&MetaRequest::AbuseCounters)?;
        send.write_all(&req).await?;
        send.finish()?;
        let resp_buf = crate::meta_client::read_capped_response(&mut recv).await?;
        let resp: MetaResponse = postcard::from_bytes(&resp_buf)?;
        meta_conn.close(0u32.into(), b"done");

        match resp {
            MetaResponse::AbuseCounters { rows, policy } => Ok((rows, policy)),
            MetaResponse::Error { message } => Err(anyhow::anyhow!("{message}")),
            _ => Err(anyhow::anyhow!("unexpected response")),
        }
    }
    .await;
    endpoint.close().await;
    result
}

/// Renders abuse counters as the `id peers --abuse` report.
///
/// The registry sorts rows deterministically by local node then remote
/// endpoint, and rows are printed in the order received. Endpoint IDs are
/// rendered the same way `id peers` renders a peer's `node_id` (lowercase
/// hex). Each row is one line, tab-separated:
///
/// ```text
/// <local>\t<remote>\tin\t<frames>\t<bytes>\tout\t<frames>\t<bytes>\tunattributed\t<frames>\t<bytes>
/// ```
///
/// An empty registry prints exactly one line and still succeeds.
pub(crate) fn format_abuse_report(
    rows: &[AbuseCountersRow],
    policy: Option<&AbusePolicyView>,
) -> String {
    let mut out = String::new();
    if rows.is_empty() {
        out.push_str("no abuse counters recorded\n");
        return out;
    }
    out.push_str("per-peer abuse counters (frames/bytes admitted by the evaluator)\n");
    for row in rows {
        out.push_str(&format!(
            "{}\t{}\tin\t{}\t{}\tout\t{}\t{}\tunattributed\t{}\t{}\n",
            encode_endpoint(&row.local),
            encode_endpoint(&row.remote),
            row.inbound_frames,
            row.inbound_bytes,
            row.outbound_frames,
            row.outbound_bytes,
            row.unattributed_frames,
            row.unattributed_bytes,
        ));
    }
    if let Some(policy) = policy {
        out.push_str(&format!(
            "policy: authorized frames {}/s burst {}, bytes {}/s burst {}\n",
            policy.frames_per_sec, policy.frame_burst, policy.bytes_per_sec, policy.byte_burst,
        ));
    }
    out
}

/// Lowercase hex, matching `EndpointId`'s `Display` as used by the peer rows.
fn encode_endpoint(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for byte in bytes {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

async fn query_remote_peers(
    node_str: &str,
    no_relay: bool,
    no_mdns: bool,
    dht_policy: &id_sync::dht::DhtPolicy,
) -> Result<Vec<PeerAnnouncement>> {
    if !is_node_id(node_str) {
        bail!("invalid node ID: must be 64 hex characters");
    }
    let node_id: EndpointId = node_str.parse()?;
    let client_key = load_or_create_keypair(CLIENT_KEY_FILE).await?;
    let relay_policy = id_core::connectivity::RelayPolicy::from_no_relay(no_relay);
    let relays_disabled = relay_policy == id_core::connectivity::RelayPolicy::Disabled;
    let guard = super::serve::discovery_wiring::resolve_relay_and_dht_guard(
        dht_policy,
        relays_disabled,
        std::env::var_os("ID_PUBLIC_RELAY").as_deref(),
        std::env::var_os("ID_DHT_BOOTSTRAP").as_deref(),
    )?;
    let mut builder = id_core::connectivity::public_builder(relay_policy).secret_key(client_key);
    builder =
        super::serve::discovery_wiring::apply_relay_and_dht_guard(builder, dht_policy, &guard)?;
    if !no_mdns {
        builder = builder.address_lookup(MdnsAddressLookup::builder());
    }
    let endpoint = builder.bind().await?;

    let result = async {
        let meta_conn = id_core::connectivity::connect(&endpoint, node_id, META_ALPN).await?;
        let (mut send, mut recv) = meta_conn.open_bi().await?;
        let req = postcard::to_allocvec(&MetaRequest::ListPeers)?;
        send.write_all(&req).await?;
        send.finish()?;
        let resp_buf = crate::meta_client::read_capped_response(&mut recv).await?;
        let resp: MetaResponse = crate::protocol::decode_meta_exact(&resp_buf)?;
        meta_conn.close(0u32.into(), b"done");

        match resp {
            MetaResponse::ListPeers { peers } => Ok(peers),
            _ => Err(anyhow::anyhow!("unexpected response")),
        }
    }
    .await;
    endpoint.close().await;
    result
}

/// Recursively crawls peers up to the specified depth.
///
/// For each discovered peer, connects and sends `MetaRequest::ListPeers`,
/// merging results. Tracks visited nodes to avoid cycles.
async fn crawl_peers(
    initial_peers: &[PeerAnnouncement],
    depth: i32,
    max_peers: usize,
    timeout_secs: u64,
    no_relay: bool,
    no_mdns: bool,
    dht_policy: &id_sync::dht::DhtPolicy,
) -> Result<Vec<PeerAnnouncement>> {
    if depth < 0 {
        bail!("peer crawl depth must be non-negative, got {depth}");
    }

    let mut all_peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
    let mut visited: HashSet<EndpointId> = HashSet::new();
    let mut frontier: Vec<EndpointId> = Vec::new();

    // Initialize with known peers, bounded by the cap: the frontier
    // never holds more unique peers than the cap allows (#1765).
    for peer in initial_peers {
        match offer_peer(&mut all_peers, peer.clone(), max_peers) {
            PeerOffer::Added => frontier.push(peer.node_id),
            PeerOffer::Updated => {}
            PeerOffer::Capped => {
                tracing::warn!(
                    "peers: max-peers cap ({}) reached in crawl seeds; truncating",
                    max_peers
                );
                break;
            }
        }
    }

    let mut current_depth = 0;
    let timeout = tokio::time::Duration::from_secs(timeout_secs);

    while current_depth < depth && !frontier.is_empty() {
        if all_peers.len() >= max_peers {
            tracing::warn!(
                "peers: max-peers cap ({}) reached at depth {}",
                max_peers,
                current_depth
            );
            break;
        }

        let mut next_frontier: Vec<EndpointId> = Vec::new();

        for peer_id in &frontier {
            if visited.contains(peer_id) {
                continue;
            }
            visited.insert(*peer_id);

            if all_peers.len() >= max_peers {
                break;
            }

            // Try to query this peer with timeout
            let peer_id_str = peer_id.to_string();
            match tokio::time::timeout(
                timeout,
                query_remote_peers(&peer_id_str, no_relay, no_mdns, dht_policy),
            )
            .await
            {
                Ok(Ok(peers)) => {
                    let mut capped = false;
                    for peer in peers {
                        let node_id = peer.node_id;
                        match offer_peer(&mut all_peers, peer, max_peers) {
                            PeerOffer::Added => next_frontier.push(node_id),
                            PeerOffer::Updated => {}
                            PeerOffer::Capped => {
                                // New node ids stop here, including at the
                                // final depth (#1765) — but keep scanning:
                                // later entries may update peers already
                                // retained, and dropping them would make the
                                // result depend on response order.
                                capped = true;
                            }
                        }
                    }
                    if capped {
                        tracing::warn!(
                            "peers: max-peers cap ({}) reached at depth {}; truncating response",
                            max_peers,
                            current_depth
                        );
                    }
                }
                Ok(Err(e)) => {
                    tracing::debug!("failed to query peer {}: {}", peer_id, e);
                }
                Err(_) => {
                    tracing::debug!("timeout querying peer {}", peer_id);
                }
            }
        }

        frontier = next_frontier;
        current_depth += 1;
    }

    Ok(all_peers.into_values().collect())
}

/// Discovers peers via gossip by joining the discovery topic.
///
/// Creates a temporary endpoint, subscribes strictly according to `dht_policy`
/// (plain `iroh-gossip` + mDNS when DHT is off; `distributed_topic_tracker`
/// Mainline DHT only when `--dht` is set), and collects announcements.
/// Uses [`resolve_config`] to merge defaults with CLI flags.
async fn discover_via_gossip(
    options: &PeersOptions,
    retained_elsewhere: &HashSet<EndpointId>,
) -> Result<Vec<PeerAnnouncement>> {
    use iroh_gossip::net::Gossip;

    let dht_policy = super::serve::discovery_wiring::build_dht_policy(options.dht)?;
    let client_key = load_or_create_keypair(CLIENT_KEY_FILE).await?;
    let relay_policy = id_core::connectivity::RelayPolicy::from_no_relay(options.no_relay);
    let relays_disabled = relay_policy == id_core::connectivity::RelayPolicy::Disabled;
    let relay_dht_guard = super::serve::discovery_wiring::resolve_relay_and_dht_guard(
        &dht_policy,
        relays_disabled,
        std::env::var_os("ID_PUBLIC_RELAY").as_deref(),
        std::env::var_os("ID_DHT_BOOTSTRAP").as_deref(),
    )?;
    let mut builder =
        id_core::connectivity::public_builder(relay_policy).secret_key(client_key.clone());
    builder = super::serve::discovery_wiring::apply_relay_and_dht_guard(
        builder,
        &dht_policy,
        &relay_dht_guard,
    )?;
    let endpoint = builder.bind().await?;
    let mdns_handle = if !options.no_mdns {
        Some(super::serve::discovery_wiring::attach_mdns_lookup(&endpoint).await?)
    } else {
        None
    };

    let gossip = Gossip::builder().spawn(endpoint.clone());

    // Accept gossip connections on this endpoint
    // Note: Without a Router, we need to handle connections manually
    let gossip_clone = gossip.clone();
    let endpoint_clone = endpoint.clone();
    let accept_handle = tokio::spawn(async move {
        while let Some(incoming) = endpoint_clone.accept().await {
            let gossip = gossip_clone.clone();
            tokio::spawn(async move {
                if let Ok(conn) = incoming.accept()
                    && let Ok(conn) = conn.await
                {
                    let _ = gossip.handle_connection(conn).await;
                }
            });
        }
    });

    // Resolve effective config
    let config = resolve_config(
        &options.bootstrap,
        options.topic.as_deref(),
        options.topic_secret.as_deref(),
        options.no_default_bootstrap,
        options.no_default_topic,
    )?;

    let dalek_signing_key = ed25519_dalek::SigningKey::from_bytes(&client_key.to_bytes());
    let bootstrap_ids: Vec<EndpointId> = parse_bootstrap_ids(&config.bootstrap);
    let (sender, mut receiver, _backend) =
        super::serve::discovery_wiring::subscribe_gossip_with_policy(
            &gossip,
            &config.topic,
            &config.topic_secret,
            dalek_signing_key,
            bootstrap_ids,
            &relay_dht_guard.gossip_dht_policy,
        )
        .await?;
    let mdns_bridge = mdns_handle.map(|mdns| {
        super::serve::discovery_wiring::spawn_mdns_gossip_bridge(
            mdns,
            endpoint.id(),
            sender.clone(),
        )
    });

    // Collect announcements for a limited time
    let collect_timeout = tokio::time::Duration::from_secs(options.timeout_secs);
    let peers = PeerDiscovery::new();

    let _ = tokio::time::timeout(collect_timeout, async {
        while let Ok(event) = receiver.next().await {
            if let iroh_gossip::api::Event::Received(msg) = event
                && let Some(announcement) = SignedPeerAnnouncement::decode_frame(&msg.content)
            {
                if !admit_gossip_announcement_capped(&peers, announcement, options.max_peers, retained_elsewhere) {
                    tracing::warn!(
                        "peers: max-peers cap ({}) reached in gossip collection; ignoring further announcements",
                        options.max_peers
                    );
                }
            }
        }
    })
    .await;

    // Cleanup
    if let Some(bridge) = mdns_bridge {
        bridge.shutdown();
    }
    accept_handle.abort();
    endpoint.close().await;

    Ok(peers
        .peers()
        .into_iter()
        .map(|peer| peer.announcement)
        .collect())
}

/// Admit a decoded gossip announcement through the shared freshness and
/// ordering checks used by the serve-side peer table.
fn admit_gossip_announcement(peers: &PeerDiscovery, announcement: PeerAnnouncement) {
    peers.update(announcement);
}

/// Admit a gossip announcement without letting the temporary discovery
/// table exceed `--max-peers`. Existing peers may still be refreshed when
/// the collection is full; `PeerDiscovery::update` applies timestamp
/// freshness and ordering rules.
fn admit_gossip_announcement_capped(
    peers: &PeerDiscovery,
    announcement: PeerAnnouncement,
    max_peers: usize,
    retained_elsewhere: &HashSet<EndpointId>,
) -> bool {
    let table = peers.peers();
    let known = table
        .iter()
        .any(|peer| peer.announcement.node_id == announcement.node_id);
    if known || retained_elsewhere.contains(&announcement.node_id) {
        // An update to a peer already retained (in this table, or by an
        // earlier source in combined mode) never consumes a cap slot and
        // must reach the combined merge: capping it here discarded the
        // update before merge_capped could see it (Codex P2 on #3750).
        admit_gossip_announcement(peers, announcement);
        return true;
    }
    // The cap bounds peers this collection itself retains; announcements
    // carried only as updates to externally retained peers do not count.
    let own = table
        .iter()
        .filter(|peer| !retained_elsewhere.contains(&peer.announcement.node_id))
        .count();
    if own >= max_peers {
        return false;
    }
    admit_gossip_announcement(peers, announcement);
    true
}

/// Parse bootstrap node IDs with serve parity (#2016): warn per invalid
/// entry, naming the value, and keep the valid IDs. The previous
/// `filter_map(... .ok())` silently dropped typos - and when no entry
/// survived, join_peers was skipped entirely, so a bad bootstrap ID
/// surfaced only as a full-timeout "no peers" result that looked like a
/// network problem. Serve (serve.rs) and access.rs both warn-and-continue
/// on the same input; a hard error would break otherwise-working joins
/// over one stale entry in the merged defaults + config + CLI list.
fn parse_bootstrap_ids(entries: &[String]) -> Vec<EndpointId> {
    entries
        .iter()
        .filter_map(|id_str| {
            id_str.parse::<EndpointId>().ok().or_else(|| {
                tracing::warn!("invalid bootstrap node ID: {}", id_str);
                None
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_core::discovery::PeerDiscovery;
    use iroh_base::SecretKey;

    #[tokio::test]
    async fn crawl_peers_refuses_negative_depth_before_networking() {
        let err = crawl_peers(
            &[],
            -1,
            1000,
            30,
            false,
            false,
            &id_sync::dht::DhtPolicy::Off,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("depth must be non-negative"));
    }

    fn now_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn announcement(byte: u8, name: Option<&str>) -> PeerAnnouncement {
        PeerAnnouncement {
            node_id: SecretKey::from_bytes(&[byte; 32]).public(),
            name: name.map(ToOwned::to_owned),
            blob_count: 7,
            // Fresh stamp: PeerDiscovery::update refuses announcements
            // older than STALE_THRESHOLD relative to the wall clock.
            timestamp_secs: now_secs(),
        }
    }

    fn stamped(byte: u8, name: &str, timestamp_secs: u64) -> PeerAnnouncement {
        PeerAnnouncement {
            node_id: SecretKey::from_bytes(&[byte; 32]).public(),
            name: Some(name.to_owned()),
            blob_count: 7,
            timestamp_secs,
        }
    }
    #[test]
    fn gossip_collection_uses_freshness_and_monotonic_ordering() {
        let discovery = PeerDiscovery::new();
        let now = now_secs();

        let mut ancient = announcement(30, Some("ancient"));
        ancient.timestamp_secs = 1;
        admit_gossip_announcement(&discovery, ancient);

        let mut far_future = announcement(31, Some("far-future"));
        far_future.timestamp_secs = u64::MAX;
        admit_gossip_announcement(&discovery, far_future);

        let mut newer = announcement(32, Some("newer"));
        newer.timestamp_secs = now.saturating_sub(1);
        admit_gossip_announcement(&discovery, newer);

        let mut older_replay = announcement(32, Some("older replay"));
        older_replay.timestamp_secs = now.saturating_sub(2);
        admit_gossip_announcement(&discovery, older_replay);

        // A fresh, in-order control remains collectable.
        let mut fresh_control = announcement(33, Some("fresh control"));
        fresh_control.timestamp_secs = now;
        admit_gossip_announcement(&discovery, fresh_control);

        let peers = discovery.peers();
        assert_eq!(peers.len(), 2);
        assert!(
            peers
                .iter()
                .all(|peer| peer.announcement.node_id != announcement(30, None).node_id)
        );
        assert!(
            peers
                .iter()
                .all(|peer| peer.announcement.node_id != announcement(31, None).node_id)
        );
        assert!(peers.iter().any(|peer| {
            peer.announcement.node_id == announcement(32, None).node_id
                && peer.announcement.name.as_deref() == Some("newer")
        }));
        assert!(peers.iter().any(|peer| {
            peer.announcement.node_id == announcement(33, None).node_id
                && peer.announcement.name.as_deref() == Some("fresh control")
        }));
    }

    #[test]
    fn gossip_merge_does_not_replace_fresher_rpc_results() {
        let now = now_secs();

        let mut rpc_fresher = announcement(34, Some("rpc fresher"));
        rpc_fresher.timestamp_secs = now.saturating_sub(1);
        let mut gossip_older = announcement(34, Some("gossip older"));
        gossip_older.timestamp_secs = now.saturating_sub(2);

        let mut rpc_older = announcement(35, Some("rpc older"));
        rpc_older.timestamp_secs = now.saturating_sub(2);
        let mut gossip_fresher = announcement(35, Some("gossip fresher"));
        gossip_fresher.timestamp_secs = now.saturating_sub(1);

        let mut all_peers = HashMap::from([
            (rpc_fresher.node_id, rpc_fresher),
            (rpc_older.node_id, rpc_older),
        ]);
        merge_capped(&mut all_peers, [gossip_older, gossip_fresher], 10, "test");

        assert_eq!(
            all_peers[&announcement(34, None).node_id].name.as_deref(),
            Some("rpc fresher")
        );
        assert_eq!(
            all_peers[&announcement(35, None).node_id].name.as_deref(),
            Some("gossip fresher")
        );
    }

    #[test]
    fn gossip_collection_is_capped_but_keeps_updates_to_retained_peers() {
        let discovery = PeerDiscovery::new();
        let now = now_secs();
        assert!(admit_gossip_announcement_capped(
            &discovery,
            stamped(36, "first", now.saturating_sub(2)),
            1,
            &HashSet::new(),
        ));
        assert!(!admit_gossip_announcement_capped(
            &discovery,
            stamped(37, "over-cap", now.saturating_sub(1)),
            1,
            &HashSet::new(),
        ));
        // A duplicate remains eligible even at the cap, and the discovery
        // table's timestamp policy keeps its fresher update.
        assert!(admit_gossip_announcement_capped(
            &discovery,
            stamped(36, "updated", now),
            1,
            &HashSet::new(),
        ));
        let peers = discovery.peers();
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].announcement.name.as_deref(), Some("updated"));
    }

    #[test]
    fn gossip_collection_keeps_updates_to_peers_retained_by_another_source() {
        // Codex P2 on #3750: in combined mode the gossip table filled
        // with a new peer and then refused a fresher announcement for a
        // peer RPC had already retained, so the combined output kept the
        // stale RPC record. The externally retained peer stays eligible
        // regardless of the gossip cap.
        let discovery = PeerDiscovery::new();
        let now = now_secs();
        let retained: HashSet<EndpointId> = [stamped(40, "rpc", now.saturating_sub(2)).node_id]
            .into_iter()
            .collect();
        assert!(admit_gossip_announcement_capped(
            &discovery,
            stamped(41, "fills-the-cap", now.saturating_sub(1)),
            1,
            &retained,
        ));
        assert!(admit_gossip_announcement_capped(
            &discovery,
            stamped(40, "gossip-fresher", now),
            1,
            &retained,
        ));
        let peers = discovery.peers();
        let kept = peers
            .iter()
            .find(|peer| peer.announcement.node_id == stamped(40, "x", now).node_id)
            .expect("externally retained peer update admitted");
        assert_eq!(kept.announcement.name.as_deref(), Some("gossip-fresher"));
    }

    fn valid_id_string(byte: u8) -> String {
        SecretKey::from_bytes(&[byte; 32]).public().to_string()
    }

    #[test]
    fn test_parse_bootstrap_ids_keeps_valid_and_drops_invalid() {
        // Mixed input (#2016): the one real 64-hex EndpointId survives;
        // invalid entries take the warning path and are dropped.
        let valid = valid_id_string(7);
        let entries = vec![
            "not-a-node-id".to_string(),
            valid.clone(),
            "zzzz".to_string(),
        ];
        let parsed = parse_bootstrap_ids(&entries);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].to_string(), valid);
    }

    #[test]
    fn test_parse_bootstrap_ids_all_invalid_yields_empty() {
        let entries = vec!["nope".to_string(), "123".to_string(), String::new()];
        assert_eq!(
            parse_bootstrap_ids(&entries),
            [] as [iroh_base::PublicKey; 0]
        );
    }

    #[test]
    fn test_parse_bootstrap_ids_valid_parses_unchanged() {
        let valid = valid_id_string(9);
        let parsed = parse_bootstrap_ids(std::slice::from_ref(&valid));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].to_string(), valid);
    }

    fn fields(row: &str) -> Vec<&str> {
        row.split('\t').collect()
    }

    fn assert_one_row_four_fields(row: &str) {
        assert!(!row.contains('\n'), "row must be one line: {row:?}");
        assert!(!row.contains('\r'), "row must be one line: {row:?}");
        assert_eq!(fields(row).len(), 4, "row must have four fields: {row:?}");
    }

    #[test]
    fn test_peer_row_control_character_names_stay_one_row() {
        for name in [
            "a\nb",
            "a\rb",
            "a\tb",
            "a\r\nb",
            "\n",
            "\u{0}",
            "x\nforged\trow\t0",
        ] {
            let row = format_peer_row(&announcement(1, Some(name)));
            assert_one_row_four_fields(&row);
            assert!(
                !row.contains(name),
                "the raw name must not reach the row: {row:?}"
            );
        }
    }

    #[test]
    fn test_peer_row_ordinary_names_display_unchanged() {
        for name in ["my-server", "my server", "naïve-✦", "サーバー"] {
            let row = format_peer_row(&announcement(1, Some(name)));
            assert_eq!(fields(&row)[1], name, "ordinary name must be unchanged");
        }
    }

    #[test]
    fn test_peer_row_without_a_name_prints_a_dash() {
        let row = format_peer_row(&announcement(1, None));
        assert_eq!(fields(&row)[1], "-");
    }

    /// Ingest -> `ListPeers` -> both printers, for names a gossip announcement
    /// can carry verbatim (#1613).
    #[test]
    fn test_forged_names_through_ingest_and_list_peers_cannot_forge_rows() {
        let discovery = PeerDiscovery::new();
        let names = [
            Some("forged\nname\twith\ttabs"),
            Some("carriage\rreturn"),
            Some("plain-peer"),
            Some("naïve peer"),
        ];
        for (index, name) in names.iter().enumerate() {
            let announced = announcement(u8::try_from(index + 1).unwrap(), *name);
            // Gossip ingest: postcard on the wire, then stored verbatim.
            let wire = postcard::to_allocvec(&announced).unwrap();
            discovery.update(postcard::from_bytes(&wire).unwrap());
        }

        // ListPeers serving, as protocol.rs builds it from the peer table.
        let served = MetaResponse::ListPeers {
            peers: discovery
                .peers()
                .into_iter()
                .map(|info| info.announcement)
                .collect(),
        };
        // The client reads it off the wire.
        let wire = postcard::to_allocvec(&served).unwrap();
        let MetaResponse::ListPeers { peers } = postcard::from_bytes(&wire).unwrap() else {
            panic!("expected ListPeers");
        };

        assert_eq!(peers.len(), names.len());
        // Stored and served values stay verbatim; only the printers escape.
        for name in names.into_iter().flatten() {
            assert!(
                peers.iter().any(|peer| peer.name.as_deref() == Some(name)),
                "announcement for {name:?} must be served verbatim"
            );
        }

        let now = now_secs() + 120;
        let mut rows: Vec<String> = peers.iter().map(format_peer_row).collect();
        rows.extend(
            peers
                .iter()
                .map(|peer| crate::commands::repl::format_peer_line(peer, now)),
        );

        assert_eq!(rows.len(), names.len() * 2, "one row per peer per printer");
        for row in &rows {
            assert_one_row_four_fields(row);
        }
    }

    #[test]
    fn test_peers_options_defaults() {
        let options = PeersOptions {
            gossip: false,
            rpc: false,
            depth: 1,
            max_peers: 1000,
            timeout_secs: 30,
            bootstrap: Vec::new(),
            topic: None,
            topic_secret: None,
            no_default_bootstrap: false,
            no_default_topic: false,
            no_relay: false,
            no_mdns: false,
            dht: false,
            abuse: false,
        };

        // Default mode: both RPC and gossip
        assert!(!options.gossip);
        assert!(!options.rpc);
        assert_eq!(options.depth, 1);
        assert_eq!(options.max_peers, 1000);
        assert_eq!(options.timeout_secs, 30);
    }

    #[test]
    fn test_peers_options_gossip_only() {
        let options = PeersOptions {
            gossip: true,
            rpc: false,
            depth: 0,
            max_peers: 100,
            timeout_secs: 10,
            bootstrap: vec!["abc123".to_owned()],
            topic: Some("my-topic".to_owned()),
            topic_secret: Some("my-secret".to_owned()),
            no_default_bootstrap: false,
            no_default_topic: false,
            no_relay: true,
            no_mdns: false,
            dht: false,
            abuse: false,
        };

        assert!(options.gossip);
        assert!(!options.rpc);
        assert_eq!(options.bootstrap.len(), 1);
        assert_eq!(options.topic, Some("my-topic".to_owned()));
        assert_eq!(options.topic_secret, Some("my-secret".to_owned()));
    }

    #[test]
    fn test_mode_selection_default() {
        // When neither --gossip nor --rpc is set, both are used
        let (rpc, gossip) = (false, false);
        let use_rpc = rpc || !gossip;
        let use_gossip = gossip || !rpc;
        assert!(use_rpc);
        assert!(use_gossip);
    }

    #[test]
    fn test_mode_selection_rpc_only() {
        let rpc = true;
        let gossip = false;
        let use_rpc = rpc || !gossip;
        let use_gossip = gossip || !rpc;
        assert!(use_rpc);
        assert!(!use_gossip);
    }

    #[test]
    fn test_mode_selection_gossip_only() {
        let rpc = false;
        let gossip = true;
        let use_rpc = rpc || !gossip;
        let use_gossip = gossip || !rpc;
        assert!(!use_rpc);
        assert!(use_gossip);
    }

    #[test]
    fn test_mode_selection_both() {
        let rpc = true;
        let gossip = true;
        let use_rpc = rpc || !gossip;
        let use_gossip = gossip || !rpc;
        assert!(use_rpc);
        assert!(use_gossip);
    }

    #[test]
    fn test_offer_peer_over_cap_response_is_truncated() {
        // One oversized response (#1765): only the first `cap` unique
        // peers are retained, the rest are refused as Capped.
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        let mut capped = 0;
        for byte in 1..=5u8 {
            if offer_peer(&mut peers, announcement(byte, None), 3) == PeerOffer::Capped {
                capped += 1;
            }
        }
        assert_eq!(peers.len(), 3);
        assert_eq!(capped, 2);
    }

    #[test]
    fn test_offer_peer_zero_cap_refuses_every_new_peer() {
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        assert_eq!(
            offer_peer(&mut peers, announcement(1, None), 0),
            PeerOffer::Capped
        );
        assert!(peers.is_empty());
    }

    #[test]
    fn test_offer_peer_duplicate_update_at_cap_consumes_no_slot() {
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        assert_eq!(
            offer_peer(&mut peers, announcement(1, Some("old")), 1),
            PeerOffer::Added
        );
        // At the cap, a duplicate refreshes in place instead of being refused.
        assert_eq!(
            offer_peer(&mut peers, announcement(1, Some("new")), 1),
            PeerOffer::Updated
        );
        assert_eq!(peers.len(), 1);
        assert_eq!(peers.values().next().unwrap().name.as_deref(), Some("new"));
        // ...while a genuinely new peer is still refused.
        assert_eq!(
            offer_peer(&mut peers, announcement(2, None), 1),
            PeerOffer::Capped
        );
    }

    #[test]
    fn test_offer_peer_older_duplicate_does_not_roll_back_fresher_record() {
        // Codex P2 on #3750: a crawl snapshot older than the RPC record
        // must not overwrite it.
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        assert_eq!(
            offer_peer(&mut peers, stamped(1, "fresh", 100), 10),
            PeerOffer::Added
        );
        assert_eq!(
            offer_peer(&mut peers, stamped(1, "stale", 90), 10),
            PeerOffer::Updated
        );
        let kept = peers.values().next().unwrap();
        assert_eq!(kept.name.as_deref(), Some("fresh"));
        assert_eq!(kept.timestamp_secs, 100);
    }

    #[test]
    fn test_offer_peer_equal_timestamp_keeps_arrival_order() {
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        offer_peer(&mut peers, stamped(1, "first", 100), 10);
        offer_peer(&mut peers, stamped(1, "second", 100), 10);
        assert_eq!(
            peers.values().next().unwrap().name.as_deref(),
            Some("second")
        );
    }

    #[test]
    fn test_merge_capped_still_applies_updates_after_a_refusal() {
        // Codex P2 on #3750: breaking on the first refused peer dropped
        // later updates to retained peers, making output depend on
        // iteration order.
        let mut peers: HashMap<EndpointId, PeerAnnouncement> = HashMap::new();
        peers.insert(stamped(1, "a-v1", 100).node_id, stamped(1, "a-v1", 100));
        merge_capped(
            &mut peers,
            vec![
                stamped(9, "new", 100),  // refused: over cap
                stamped(1, "a-v2", 200), // update to retained peer
            ],
            1,
            "test",
        );
        assert_eq!(peers.len(), 1, "cap still holds");
        assert_eq!(peers.values().next().unwrap().name.as_deref(), Some("a-v2"));
    }

    #[tokio::test]
    async fn test_crawl_seeds_are_bounded_by_cap() {
        // Depth 0 performs no network queries; the returned set is the
        // seed set, which the cap must bound (#1765).
        let seeds: Vec<PeerAnnouncement> = (1..=5u8).map(|b| announcement(b, None)).collect();
        let crawled = crawl_peers(&seeds, 0, 3, 1, true, true, &id_sync::dht::DhtPolicy::Off)
            .await
            .expect("crawl succeeds");
        assert_eq!(crawled.len(), 3);
        let uncapped = crawl_peers(
            &seeds,
            0,
            1000,
            1,
            true,
            true,
            &id_sync::dht::DhtPolicy::Off,
        )
        .await
        .expect("crawl succeeds");
        assert_eq!(uncapped.len(), 5);
        let zero = crawl_peers(&seeds, 0, 0, 1, true, true, &id_sync::dht::DhtPolicy::Off)
            .await
            .expect("crawl succeeds");
        assert_eq!(zero, [] as [id_core::discovery::PeerAnnouncement; 0]);
    }

    fn abuse_row(local: u8, remote: u8, seed: u64) -> AbuseCountersRow {
        AbuseCountersRow {
            local: [local; 32],
            remote: [remote; 32],
            inbound_frames: seed,
            inbound_bytes: seed * 10,
            outbound_frames: seed * 100,
            outbound_bytes: seed * 1_000,
            unattributed_frames: seed * 10_000,
            unattributed_bytes: seed * 100_000,
        }
    }

    fn policy_view() -> AbusePolicyView {
        AbusePolicyView {
            frames_per_sec: 100,
            frame_burst: 180,
            bytes_per_sec: 1_048_576,
            byte_burst: 2_097_152,
        }
    }

    #[test]
    fn abuse_report_renders_rows_in_registry_order() {
        let local = 1;
        let a = abuse_row(local, 2, 1);
        let b = abuse_row(local, 3, 2);
        let report = format_abuse_report(&[a, b], None);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines[0],
            "per-peer abuse counters (frames/bytes admitted by the evaluator)"
        );
        let hex = |byte: u8| encode_endpoint(&[byte; 32]);
        let row_a = format!(
            "{}\t{}\tin\t{}\t{}\tout\t{}\t{}\tunattributed\t{}\t{}",
            hex(1),
            hex(2),
            1,
            10,
            100,
            1_000,
            10_000,
            100_000
        );
        let row_b = format!(
            "{}\t{}\tin\t{}\t{}\tout\t{}\t{}\tunattributed\t{}\t{}",
            hex(1),
            hex(3),
            2,
            20,
            200,
            2_000,
            20_000,
            200_000
        );
        assert_eq!(lines[1], row_a);
        assert_eq!(lines[2], row_b);
        assert_eq!(lines.len(), 3, "no policy line when policy is None");
    }

    #[test]
    fn abuse_report_empty_registry_prints_one_line() {
        let report = format_abuse_report(&[], None);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines, ["no abuse counters recorded"]);
    }

    #[test]
    fn abuse_report_includes_policy_when_present() {
        let report = format_abuse_report(&[abuse_row(1, 2, 1)], Some(&policy_view()));
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines.last().copied(),
            Some("policy: authorized frames 100/s burst 180, bytes 1048576/s burst 2097152")
        );
    }

    #[test]
    fn abuse_report_omits_policy_when_absent() {
        let report = format_abuse_report(&[abuse_row(1, 2, 1)], None);
        assert!(!report.contains("policy:"));
    }

    /// Oracle: local-only peer commands (`--abuse`, `--rpc` without remote node)
    /// validate `ID_DHT_BOOTSTRAP` syntax cleanly without requiring `--dht`.
    #[test]
    fn oracle_local_peers_validates_dht_bootstrap_syntax() {
        use std::ffi::OsStr;

        assert!(validate_local_dht_bootstrap_env(None).is_ok());
        assert!(validate_local_dht_bootstrap_env(Some(OsStr::new("127.0.0.1:6881"))).is_ok());
        assert!(
            validate_local_dht_bootstrap_env(Some(OsStr::new("127.0.0.1:6881,10.0.0.2:6882")))
                .is_ok()
        );
        for bad in [
            "",
            "   ",
            "bad",
            "127.0.0.1:0",
            "0.0.0.0:6881",
            "127.0.0.1:6881,",
        ] {
            assert!(
                validate_local_dht_bootstrap_env(Some(OsStr::new(bad))).is_err(),
                "expected local peers check to reject {bad:?}"
            );
        }
    }
}

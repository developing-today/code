//! Production fan-out for chained-relay deliveries (#5534, phase 3 of
//! the #2036 relay protocol).
//!
//! The [`ChainedSink`] contract has two halves: deliver the forwarded
//! message locally, then fan it out to next peers with
//! [`forward_message`]. The ingest slice wired the gate in front of an
//! arbitrary sink and the five-node `PoC` (`tests/relay_poc.rs`, #2249)
//! proved the second half works — but only with a sink written inside
//! the test. This module is that sink as production code, so a host
//! builder can attach automatic fan-out without copying the `PoC`.
//!
//! [`ForwardingSink`] hands each forwarded message to its [`LocalSink`],
//! then spawns one [`forward_message`] per visible neighbour, excluding
//! this relay itself and the neighbour the message arrived from. The
//! arrival neighbour is read off the hop chain: the previous hop of this
//! relay's own (last) hop, or the origin for a direct delivery. Both
//! exclusions are what stops an echo straight back and a self-delivery;
//! cycles further round the graph are cut by the gate's duplicate
//! suppression, because the fan-out reuses the message ID unchanged.
//!
//! Neighbour visibility is not group authorization: a discovered peer
//! is not thereby a member of the envelope's group (§4.2: a gossip
//! topic ID is not a group credential). A sink built with
//! [`ForwardingSink::with_group_frontier`] additionally drops every
//! target the frontier does not authorize for the envelope's group, so
//! group payloads never fan out to non-members (#15912). The frontier
//! is read on every delivery, so a member removed from the group stops
//! receiving forwards as soon as the removal is in the relay's state.
//!
//! Delivery must not block the accepting connection, so forwarding runs
//! on spawned tasks; [`deliver`](ChainedSink::deliver) returns after the
//! local delivery and the task launches. A failed forward is logged and
//! dropped: chained relay is best-effort at each live hop, and the
//! origin's outbox owns retries.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use iroh::{Endpoint, EndpointAddr};

use crate::chained_message::RelayedMessage;
use crate::envelope_outbox::Outcome;
use crate::relay_gate::MembershipFrontier;
use crate::relay_ingest::{ChainedSink, RelayBoundaryGate, forward_message};

/// Where a [`ForwardingSink`] hands each message it delivers locally.
///
/// Kept separate from the fan-out so the local half stays a plain,
/// synchronous hand-off (an event channel, a recorder, or
/// [`DropLocal`]); the trait deliberately does not allow blocking work.
pub trait LocalSink: Send + Sync {
    /// The relay gate forwarded `forwarded`; take it as a local delivery.
    fn deliver(&self, forwarded: &RelayedMessage);
}

/// A [`LocalSink`] that keeps nothing.
///
/// For relays whose local delivery is observed elsewhere, or not at all
/// in this process; the fan-out half still runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct DropLocal;

impl LocalSink for DropLocal {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

/// The peers a relay forwards to: its view of the visibility graph.
///
/// Read on every delivery, so an implementation backed by live
/// membership state can change the fan-out without rebuilding the sink.
pub trait NextPeers: Send + Sync {
    /// Relay IDs, each with the dialable address that reaches it.
    fn next_peers(&self) -> Vec<(String, EndpointAddr)>;
}

/// A neighbour set fixed when the relay starts.
///
/// The simple backing for [`NextPeers`]: the hosts that know their
/// neighbours at start-up pass the vector straight to
/// [`ForwardingSink::new`].
impl NextPeers for Vec<(String, EndpointAddr)> {
    fn next_peers(&self) -> Vec<(String, EndpointAddr)> {
        self.clone()
    }
}

/// The production [`ChainedSink`]: deliver locally, then fan out.
///
/// Build one per relay with the relay's own ID (the hex of its Ed25519
/// key, as it appears in a [`HopRecord`](crate::chained_message::HopRecord)),
/// its Iroh [`Endpoint`], the neighbours to forward to, and where local
/// deliveries go. Wrap it in
/// [`ChainedRelayProtocol::new`](crate::relay_ingest::ChainedRelayProtocol::new)
/// behind a [`RelayGate`](crate::relay_gate::RelayGate) to serve the
/// chained-relay ALPN.
///
/// Needs a Tokio runtime when it delivers: the fan-out tasks are spawned
/// with [`tokio::spawn`], which the gate's accepting connection already
/// provides in a served relay.
/// Lock-free snapshot of [`ForwardingSink`] local and fan-out delivery counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForwardingMetrics {
    /// Messages handed to the local sink.
    pub local_delivered: u64,
    /// Fan-out batches blocked by the outbound boundary gate.
    pub boundary_refused: u64,
    /// Outbound per-peer fan-out tasks spawned.
    pub fanout_spawned: u64,
    /// Outbound fan-out forwards that returned [`Outcome::Delivered`].
    pub fanout_delivered: u64,
    /// Outbound fan-out forwards that returned refusal or retry outcomes.
    pub fanout_failed: u64,
}

impl ForwardingMetrics {
    /// Whether no local deliveries or fan-out attempts have been observed yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.local_delivered == 0
            && self.boundary_refused == 0
            && self.fanout_spawned == 0
            && self.fanout_delivered == 0
            && self.fanout_failed == 0
    }

    /// Saturating per-counter delta since an `earlier` snapshot.
    #[must_use]
    pub const fn delta_since(&self, earlier: &Self) -> Self {
        Self {
            local_delivered: self.local_delivered.saturating_sub(earlier.local_delivered),
            boundary_refused: self
                .boundary_refused
                .saturating_sub(earlier.boundary_refused),
            fanout_spawned: self.fanout_spawned.saturating_sub(earlier.fanout_spawned),
            fanout_delivered: self
                .fanout_delivered
                .saturating_sub(earlier.fanout_delivered),
            fanout_failed: self.fanout_failed.saturating_sub(earlier.fanout_failed),
        }
    }
}

#[derive(Default)]
struct ForwardingCounters {
    local_delivered: AtomicU64,
    boundary_refused: AtomicU64,
    fanout_spawned: AtomicU64,
    fanout_delivered: AtomicU64,
    fanout_failed: AtomicU64,
}

impl ForwardingCounters {
    fn snapshot(&self) -> ForwardingMetrics {
        ForwardingMetrics {
            local_delivered: self.local_delivered.load(Ordering::Relaxed),
            boundary_refused: self.boundary_refused.load(Ordering::Relaxed),
            fanout_spawned: self.fanout_spawned.load(Ordering::Relaxed),
            fanout_delivered: self.fanout_delivered.load(Ordering::Relaxed),
            fanout_failed: self.fanout_failed.load(Ordering::Relaxed),
        }
    }
}

#[derive(Clone)]
pub struct ForwardingSink {
    self_id: String,
    endpoint: Endpoint,
    peers: Arc<dyn NextPeers>,
    local: Arc<dyn LocalSink>,
    boundary_gate: Option<Arc<dyn RelayBoundaryGate>>,
    group_frontier: Option<Arc<dyn MembershipFrontier>>,
    counters: Arc<ForwardingCounters>,
}

impl ForwardingSink {
    /// A sink that delivers locally to `local` and fans out to `peers`.
    pub fn new(
        self_id: impl Into<String>,
        endpoint: Endpoint,
        peers: impl NextPeers + 'static,
        local: impl LocalSink + 'static,
    ) -> Self {
        Self {
            self_id: self_id.into(),
            endpoint,
            peers: Arc::new(peers),
            local: Arc::new(local),
            boundary_gate: None,
            group_frontier: None,
            counters: Arc::new(ForwardingCounters::default()),
        }
    }

    /// Install the serving app's shared boundary evaluator adapter for
    /// outbound relay transit.
    #[must_use]
    pub fn with_boundary_gate(mut self, gate: Arc<dyn RelayBoundaryGate>) -> Self {
        self.boundary_gate = Some(gate);
        self
    }

    /// Install the group-membership frontier fan-out targets are
    /// authorized against: a discovered or configured peer receives a
    /// forward only if the frontier authorizes it for the envelope's
    /// group (#15912). Read on every delivery, so membership changes
    /// (including removals) take effect without rebuilding the sink.
    /// Without one, fan-out goes to every visible neighbour — only
    /// sound for neighbour sets the host itself scoped to the group.
    #[must_use]
    pub fn with_group_frontier(mut self, frontier: Arc<dyn MembershipFrontier>) -> Self {
        self.group_frontier = Some(frontier);
        self
    }

    /// A sink that fans out and keeps no local copy ([`DropLocal`]).
    pub fn fanning_out(
        self_id: impl Into<String>,
        endpoint: Endpoint,
        peers: impl NextPeers + 'static,
    ) -> Self {
        Self::new(self_id, endpoint, peers, DropLocal)
    }

    /// Lock-free snapshot of local delivery and outbound fan-out counters.
    #[must_use]
    pub fn metrics(&self) -> ForwardingMetrics {
        self.counters.snapshot()
    }

    /// This relay's configured identity string.
    #[must_use]
    pub fn self_id(&self) -> &str {
        &self.self_id
    }

    /// Whether an outbound boundary evaluator gate is installed.
    #[must_use]
    pub fn has_boundary_gate(&self) -> bool {
        self.boundary_gate.is_some()
    }

    /// Whether a group-membership frontier is installed for target filtering.
    #[must_use]
    pub fn has_group_frontier(&self) -> bool {
        self.group_frontier.is_some()
    }

    /// The neighbours this delivery goes on to: every configured peer
    /// except this relay and the neighbour the message arrived from,
    /// and — when a group frontier is installed — except peers the
    /// frontier does not authorize for the envelope's group.
    fn next_targets(&self, forwarded: &RelayedMessage) -> Vec<(String, EndpointAddr)> {
        filter_next_targets(
            &self.self_id,
            self.peers.next_peers(),
            self.group_frontier.as_deref(),
            forwarded,
        )
    }

    fn check_boundary(&self, origin: &str) -> Option<Outcome> {
        let gate = self.boundary_gate.as_ref()?;
        let outcome = gate.check_relay(origin);
        if outcome.is_allow() {
            None
        } else {
            Some(Outcome::Refused(format!(
                "relay boundary refused ({})",
                outcome.name()
            )))
        }
    }

    async fn forward_to(&self, target: EndpointAddr, msg: &RelayedMessage) -> Outcome {
        if let Some(refused) = self.check_boundary(&msg.envelope.origin) {
            return refused;
        }
        forward_message(&self.endpoint, target, msg).await
    }
}

/// Pure target-selection filter backing [`ForwardingSink::next_targets`].
fn filter_next_targets(
    self_id: &str,
    peers: Vec<(String, EndpointAddr)>,
    group_frontier: Option<&dyn MembershipFrontier>,
    forwarded: &RelayedMessage,
) -> Vec<(String, EndpointAddr)> {
    // This relay's own hop is last; its previous hop is the arrival
    // neighbour. A direct delivery (no hops, or this relay's first
    // hop) arrived from the origin.
    let arrival = forwarded
        .hops
        .last()
        .and_then(|hop| hop.previous_hop.as_deref())
        .unwrap_or(forwarded.envelope.origin.as_str());
    peers
        .into_iter()
        .filter(|(relay, _)| relay.as_str() != arrival && relay.as_str() != self_id)
        .filter(|(relay, _)| {
            group_frontier
                .is_none_or(|frontier| frontier.is_authorized(relay, &forwarded.envelope.group))
        })
        .collect()
}

impl std::fmt::Debug for ForwardingSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardingSink")
            .field("self_id", &self.self_id)
            .finish_non_exhaustive()
    }
}

impl ChainedSink for ForwardingSink {
    fn deliver(&self, forwarded: &RelayedMessage) {
        self.local.deliver(forwarded);
        self.counters
            .local_delivered
            .fetch_add(1, Ordering::Relaxed);
        let targets = self.next_targets(forwarded);
        if targets.is_empty() {
            return;
        }
        if let Some(refused) = self.check_boundary(&forwarded.envelope.origin) {
            self.counters
                .boundary_refused
                .fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                origin = %forwarded.envelope.origin,
                target_count = targets.len(),
                outcome = ?refused,
                "chained relay fan-out refused by boundary gate"
            );
            return;
        }
        let msg = Arc::new(forwarded.clone());
        for (relay, addr) in targets {
            let msg = Arc::clone(&msg);
            let endpoint = self.endpoint.clone();
            let counters = Arc::clone(&self.counters);
            counters.fanout_spawned.fetch_add(1, Ordering::Relaxed);
            tokio::spawn(async move {
                let outcome = forward_message(&endpoint, addr, &msg).await;
                match outcome {
                    Outcome::Delivered => {
                        counters.fanout_delivered.fetch_add(1, Ordering::Relaxed);
                    }
                    other => {
                        counters.fanout_failed.fetch_add(1, Ordering::Relaxed);
                        tracing::warn!(
                            relay = %relay,
                            outcome = ?other,
                            "chained relay fan-out did not deliver"
                        );
                    }
                }
            });
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::chained_message::{ChainedContent, ChainedEnvelope, HopRecord};
    use crate::hex::hex_encode;
    use ed25519_dalek::SigningKey;
    use iroh::endpoint::{RelayMode, presets};

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn key_id(seed: u8) -> String {
        hex_encode(&key(seed).verifying_key().to_bytes())
    }

    async fn endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }

    fn addr_of(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                iroh::TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
            }),
        )
    }

    struct DenyRelayBoundary;

    impl RelayBoundaryGate for DenyRelayBoundary {
        fn check_relay(&self, _: &str) -> id_core::boundary_surfaces::FrameworkOutcome {
            id_core::boundary_surfaces::FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            }
        }
    }

    #[tokio::test]
    async fn boundary_denial_stops_outbound_relay_before_transport_send() {
        // Oracle: a denied RelayTransit outcome returns a permanent refusal
        // before forward_message attempts to open the destination connection.
        let ep = endpoint().await;
        let sink = ForwardingSink::fanning_out(key_id(7), ep.clone(), Vec::new())
            .with_boundary_gate(Arc::new(DenyRelayBoundary));
        let msg = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(7, None)],
        };

        let result = sink.forward_to(addr_of(&ep), &msg).await;
        assert_eq!(
            result,
            crate::envelope_outbox::Outcome::Refused("relay boundary refused (deny)".to_owned())
        );
    }

    fn envelope() -> ChainedEnvelope {
        ChainedEnvelope::signed(
            &key(1),
            "group-1",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: b"hello".to_vec(),
            },
            1_000,
        )
        .unwrap()
    }

    fn hop(relay_seed: u8, previous: Option<u8>) -> HopRecord {
        HopRecord {
            relay: key_id(relay_seed),
            previous_hop: previous.map(key_id),
            received_at: 1_000,
            signature: String::new(),
        }
    }

    /// Oracle: the fan-out set is every peer minus the arrival neighbour
    /// and the relay itself (the #2036 §4.1 "in the same manner" rule and
    /// the #2249 `PoC`'s exclusion, stated as a pure function so the
    /// exclusion needs no network timing).
    #[tokio::test]
    async fn next_targets_excludes_arrival_and_self() {
        let ep = endpoint().await;
        let peers = vec![
            (key_id(7), addr_of(&ep)), // this relay
            (key_id(1), addr_of(&ep)), // origin / arrival
            (key_id(2), addr_of(&ep)), // next peer
            (key_id(3), addr_of(&ep)), // next peer
        ];
        let sink = ForwardingSink::fanning_out(key_id(7), ep, peers);

        // A direct delivery arrived from the origin.
        let direct = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(7, None)],
        };
        let targets = sink.next_targets(&direct);
        assert_eq!(
            targets.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec![key_id(2), key_id(3)]
        );

        // A relayed delivery arrived from seed 3, which is also a
        // configured peer: it must not be echoed back to.
        let relayed = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(3, None), hop(7, Some(3))],
        };
        let targets = sink.next_targets(&relayed);
        assert_eq!(
            targets.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec![key_id(1), key_id(2)]
        );
    }

    /// A membership frontier a test can mutate between deliveries, so
    /// fan-out reads the membership state current at each delivery.
    #[derive(Default)]
    struct TestFrontier {
        members:
            std::sync::Mutex<std::collections::HashMap<String, std::collections::HashSet<String>>>,
    }

    impl TestFrontier {
        fn allow(&self, group: &str, member: &str) {
            self.members
                .lock()
                .unwrap()
                .entry(group.to_owned())
                .or_default()
                .insert(member.to_owned());
        }

        fn revoke(&self, group: &str, member: &str) {
            if let Some(members) = self.members.lock().unwrap().get_mut(group) {
                members.remove(member);
            }
        }
    }

    impl MembershipFrontier for TestFrontier {
        fn is_authorized(&self, origin: &str, group: &str) -> bool {
            self.members
                .lock()
                .unwrap()
                .get(group)
                .is_some_and(|members| members.contains(origin))
        }
    }

    /// Oracle: #15912 — a discovered peer that is not a member of the
    /// envelope's group must not be a fan-out target, while an
    /// authorized member still is. Arrival/self exclusions are
    /// unaffected (the origin is the arrival neighbour here).
    #[tokio::test]
    async fn next_targets_with_group_frontier_exclude_non_members() {
        let ep = endpoint().await;
        let frontier = Arc::new(TestFrontier::default());
        frontier.allow("group-1", &key_id(1));
        frontier.allow("group-1", &key_id(2));
        let peers = vec![
            (key_id(7), addr_of(&ep)), // this relay
            (key_id(1), addr_of(&ep)), // origin / arrival, a member
            (key_id(2), addr_of(&ep)), // a member
            (key_id(3), addr_of(&ep)), // discovered non-member
        ];
        let sink = ForwardingSink::fanning_out(key_id(7), ep, peers).with_group_frontier(frontier);

        let direct = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(7, None)],
        };
        let targets = sink.next_targets(&direct);
        assert_eq!(
            targets.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec![key_id(2)]
        );
    }

    /// Oracle: #15912 — membership is read per delivery, so a member
    /// removed from the group is excluded from subsequent fan-out
    /// without rebuilding the sink.
    #[tokio::test]
    async fn next_targets_with_group_frontier_track_member_removal() {
        let ep = endpoint().await;
        let frontier = Arc::new(TestFrontier::default());
        frontier.allow("group-1", &key_id(2));
        frontier.allow("group-1", &key_id(3));
        let peers = vec![(key_id(2), addr_of(&ep)), (key_id(3), addr_of(&ep))];
        let sink = ForwardingSink::fanning_out(key_id(7), ep, peers)
            .with_group_frontier(Arc::clone(&frontier) as Arc<dyn MembershipFrontier>);

        let direct = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(7, None)],
        };
        let targets = sink.next_targets(&direct);
        assert_eq!(
            targets.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec![key_id(2), key_id(3)]
        );

        frontier.revoke("group-1", &key_id(3));
        let targets = sink.next_targets(&direct);
        assert_eq!(
            targets.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec![key_id(2)]
        );
    }

    struct CountingDenyBoundary(Arc<std::sync::atomic::AtomicUsize>);

    impl RelayBoundaryGate for CountingDenyBoundary {
        fn check_relay(&self, _: &str) -> id_core::boundary_surfaces::FrameworkOutcome {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            id_core::boundary_surfaces::FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            }
        }
    }

    #[tokio::test]
    async fn deliver_evaluates_boundary_gate_once_across_fanout_targets() {
        let ep = endpoint().await;
        let checks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let peers = vec![(key_id(2), addr_of(&ep)), (key_id(3), addr_of(&ep))];
        let sink = ForwardingSink::fanning_out(key_id(7), ep, peers)
            .with_boundary_gate(Arc::new(CountingDenyBoundary(Arc::clone(&checks))));
        let msg = RelayedMessage {
            envelope: envelope(),
            hops: vec![hop(7, None)],
        };

        sink.deliver(&msg);
        assert_eq!(checks.load(std::sync::atomic::Ordering::SeqCst), 1);
        let m = sink.metrics();
        assert_eq!(m.local_delivered, 1);
        assert_eq!(m.boundary_refused, 1);
        assert_eq!(m.fanout_spawned, 0);
        assert!(!m.is_empty());
        assert!(sink.has_boundary_gate());
        assert!(!sink.has_group_frontier());
        assert_eq!(sink.self_id(), key_id(7));
        let delta = m.delta_since(&ForwardingMetrics::default());
        assert_eq!(delta, m);
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;
    use iroh::EndpointAddr;
    use iroh_base::SecretKey;
    use proptest::prelude::*;

    use super::{DropLocal, LocalSink, NextPeers, filter_next_targets};
    use crate::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
    use crate::hex::hex_encode;
    use crate::relay_gate::MembershipFrontier;

    struct SetFrontier {
        group: String,
        allowed: BTreeSet<String>,
    }

    impl MembershipFrontier for SetFrontier {
        fn is_authorized(&self, actor: &str, group: &str) -> bool {
            group == self.group && self.allowed.contains(actor)
        }
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn key_id(seed: u8) -> String {
        hex_encode(&key(seed).verifying_key().to_bytes())
    }

    fn dummy_addr(seed: u8) -> EndpointAddr {
        EndpointAddr::from(SecretKey::from_bytes(&[seed; 32]).public())
    }

    fn make_envelope(origin_seed: u8, group: &str) -> ChainedEnvelope {
        ChainedEnvelope::signed(
            &key(origin_seed),
            group,
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: b"ping".to_vec(),
            },
            1_000,
        )
        .unwrap()
    }

    proptest! {
        #[test]
        fn filter_next_targets_excludes_self_and_origin_on_direct_delivery(
            self_seed in 1u8..=16,
            origin_seed in 1u8..=16,
            peer_seeds in proptest::collection::vec(1u8..=16, 0..=16),
            with_direct_hop in any::<bool>(),
        ) {
            let self_id = key_id(self_seed);
            let origin_id = key_id(origin_seed);
            let peers: Vec<(String, EndpointAddr)> = peer_seeds
                .iter()
                .map(|&s| (key_id(s), dummy_addr(s)))
                .collect();
            let hops = if with_direct_hop {
                vec![HopRecord {
                    relay: self_id.clone(),
                    previous_hop: None,
                    received_at: 1_000,
                    signature: String::new(),
                }]
            } else {
                Vec::new()
            };
            let msg = RelayedMessage {
                envelope: make_envelope(origin_seed, "group-direct"),
                hops,
            };

            let targets = filter_next_targets(&self_id, peers.clone(), None, &msg);
            let expected: Vec<String> = peers
                .iter()
                .filter(|(id, _)| id != &self_id && id != &origin_id)
                .map(|(id, _)| id.clone())
                .collect();
            let actual: Vec<String> = targets.iter().map(|(id, _)| id.clone()).collect();

            prop_assert_eq!(actual, expected);
            prop_assert!(!targets.iter().any(|(id, _)| id == &self_id || id == &origin_id));
        }

        #[test]
        fn filter_next_targets_excludes_last_previous_hop_on_multihop_delivery(
            self_seed in 1u8..=16,
            origin_seed in 1u8..=16,
            arrival_seed in 1u8..=16,
            peer_seeds in proptest::collection::vec(1u8..=16, 0..=16),
        ) {
            let self_id = key_id(self_seed);
            let arrival_id = key_id(arrival_seed);
            let peers: Vec<(String, EndpointAddr)> = peer_seeds
                .iter()
                .map(|&s| (key_id(s), dummy_addr(s)))
                .collect();
            let msg = RelayedMessage {
                envelope: make_envelope(origin_seed, "group-hop"),
                hops: vec![
                    HopRecord {
                        relay: arrival_id.clone(),
                        previous_hop: None,
                        received_at: 1_000,
                        signature: String::new(),
                    },
                    HopRecord {
                        relay: self_id.clone(),
                        previous_hop: Some(arrival_id.clone()),
                        received_at: 1_001,
                        signature: String::new(),
                    },
                ],
            };

            let targets = filter_next_targets(&self_id, peers.clone(), None, &msg);
            let expected: Vec<String> = peers
                .iter()
                .filter(|(id, _)| id != &self_id && id != &arrival_id)
                .map(|(id, _)| id.clone())
                .collect();
            let actual: Vec<String> = targets.iter().map(|(id, _)| id.clone()).collect();

            prop_assert_eq!(actual, expected);
            prop_assert!(!targets.iter().any(|(id, _)| id == &self_id || id == &arrival_id));
        }

        #[test]
        fn filter_next_targets_enforces_group_frontier_authorization(
            self_seed in 1u8..=12,
            origin_seed in 1u8..=12,
            peer_seeds in proptest::collection::vec(1u8..=12, 0..=12),
            allowed_seeds in proptest::collection::btree_set(1u8..=12, 0..=12),
        ) {
            let self_id = key_id(self_seed);
            let origin_id = key_id(origin_seed);
            let peers: Vec<(String, EndpointAddr)> = peer_seeds
                .iter()
                .map(|&s| (key_id(s), dummy_addr(s)))
                .collect();
            let frontier = SetFrontier {
                group: "group-auth".to_owned(),
                allowed: allowed_seeds.iter().map(|&s| key_id(s)).collect(),
            };
            let msg = RelayedMessage {
                envelope: make_envelope(origin_seed, "group-auth"),
                hops: Vec::new(),
            };

            let targets = filter_next_targets(&self_id, peers, Some(&frontier), &msg);
            for (id, _) in &targets {
                prop_assert_ne!(id, &self_id);
                prop_assert_ne!(id, &origin_id);
                prop_assert!(frontier.is_authorized(id, "group-auth"));
            }
        }

        #[test]
        fn drop_local_and_vec_next_peers_preserve_contract(
            peer_seeds in proptest::collection::vec(1u8..=16, 0..=8),
            origin_seed in 1u8..=16,
        ) {
            let peers: Vec<(String, EndpointAddr)> = peer_seeds
                .iter()
                .map(|&s| (key_id(s), dummy_addr(s)))
                .collect();
            prop_assert_eq!(peers.next_peers(), peers);

            let msg = RelayedMessage::new(make_envelope(origin_seed, "group-drop"));
            DropLocal.deliver(&msg);
        }
    }
}

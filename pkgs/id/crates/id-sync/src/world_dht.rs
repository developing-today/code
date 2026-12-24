//! Per-world Mainline DHT discovery for public worlds (#18519, adapt of
//! the #2263 investigation).
//!
//! The endpoint address lookup in [`crate::dht`] answers "where is this
//! endpoint ID". This module answers the earlier question: "who serves
//! this public world at all". A server announces **one infohash per
//! opted-in public world** — never per blob — derived as
//! `SHA-1(BLAKE3("id-world-dht-v1" || world_id))`. A reader who knows
//! only the world id derives the same infohash, asks Mainline for its
//! peers, and turns each peer socket into a signed endpoint identity
//! through an address-index server (`iroh-mainline-endpoint-discovery`).
//! The endpoint IDs it gets back are dialed through normal iroh
//! discovery and then asked the in-world holder query (#2260); this
//! module stops at the endpoint IDs.
//!
//! Registration is checked at registration time, on every pass: a world
//! is announced only while it is both opted in (the [`DhtPolicy`] set)
//! and public. A membership-gated (private) world is refused, and a
//! world that turns private or opts out is removed from the announced
//! set on the next [`WorldAnnouncer::sync`] pass. Mainline has no
//! un-announce: removal stops the renewal, and the stale announcement
//! expires from the DHT on its own TTL.
//!
//! Node sharing: the endpoint-discovery crate is built on
//! `n0-mainline` 0.8, while the address lookup in [`crate::dht`] is
//! built on `n0-mainline` 0.7 (through `iroh-mainline-address-lookup`
//! 0.6), so the two cannot share one `Dht` value today. World discovery
//! therefore runs a second, small Mainline client node: one extra UDP
//! socket and routing table per server that enables it, and nothing at
//! all while the `dht` feature or the policy is off — with the feature
//! off this module does not exist, and with the policy off no announcer
//! is constructed. The node can be shared between the announcer and the
//! resolver on the same server, and the two uses below take it by clone
//! for exactly that.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddrV4;
use std::time::Duration;

use futures_lite::StreamExt;

use iroh_base::EndpointId;
use iroh_mainline_endpoint_discovery::{AddrIndex, Publisher, Resolver};
use n0_mainline::{Dht, Id};

use crate::dht::DhtPolicy;

pub mod index;
mod pkarr_fallback;

/// Configuration for the Mainline service index, separate from Iroh address
/// lookup. An explicit bootstrap list replaces the default Mainline seeds.
#[derive(Debug, Clone, Default)]
pub struct Network {
    seeds: Vec<SocketAddrV4>,
    indexes: Vec<SocketAddrV4>,
}

impl Network {
    /// Use public defaults only when no seeds or indexes were supplied.
    pub fn new(seeds: Vec<SocketAddrV4>, indexes: Vec<SocketAddrV4>) -> anyhow::Result<Self> {
        anyhow::ensure!(
            seeds.is_empty() || !indexes.is_empty(),
            "explicit Mainline seeds require an address index"
        );
        anyhow::ensure!(
            seeds.len() <= 16
                && indexes.len() <= 16
                && seeds
                    .iter()
                    .chain(&indexes)
                    .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified()),
            "expected at most 16 nonzero UDP addresses per list"
        );
        Ok(Self { seeds, indexes })
    }

    async fn open(&self) -> anyhow::Result<(Dht, AddrIndex)> {
        let mut builder = Dht::builder();
        if !self.seeds.is_empty() {
            builder.bootstrap(&self.seeds);
        }
        let node = builder.build()?;
        let index = if self.indexes.is_empty() {
            pkarr_fallback::discover(node.clone()).await?
        } else {
            index_with_servers(node.clone(), &self.indexes).await?
        };
        Ok((node, index))
    }

    /// Construct a publisher without registering any service yet.
    pub async fn announcer(&self, secret: iroh_base::SecretKey) -> anyhow::Result<WorldAnnouncer> {
        let (node, index) = self.open().await?;
        Ok(WorldAnnouncer::new(secret, node, index))
    }

    /// Construct an independent reader.
    pub async fn resolver(&self) -> anyhow::Result<WorldResolver> {
        let (node, index) = self.open().await?;
        Ok(WorldResolver::new(node, index))
    }
}

/// The domain prefix of the per-world infohash input:
/// `BLAKE3(WORLD_INFOHASH_DOMAIN || world_id)`, then `SHA-1` of that
/// digest is the Mainline infohash. Versioned (`v1`) so a future
/// derivation can coexist under a new prefix.
pub const WORLD_INFOHASH_DOMAIN: &str = "id-world-dht-v1";

/// The Mainline infohash announced for `world_id`:
/// `SHA-1(BLAKE3("id-world-dht-v1" || world_id))`.
///
/// The oracle is the derivation itself, pinned by known-answer tests
/// below (computed independently with `b3sum` + `sha1sum`).
#[must_use]
pub fn world_infohash(world_id: &str) -> Id {
    let mut hasher = blake3::Hasher::new();
    hasher.update(WORLD_INFOHASH_DOMAIN.as_bytes());
    hasher.update(world_id.as_bytes());
    Id::from(iroh_mainline_endpoint_discovery::infohash_from_blake3(
        &hasher.finalize(),
    ))
}

/// Why a world was not registered for announcement.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegisterRefusal {
    /// The world is membership-gated. Announcing it would publish its
    /// existence and a serving endpoint to the whole DHT.
    #[error("world {0} is private (membership-gated); refusing to announce it on the DHT")]
    PrivateWorld(String),
}

/// The outcome of one [`WorldAnnouncer::sync`] pass, in world-name
/// order. The oracle for a pass is the policy plus the public check:
/// exactly the opted-in public worlds are announced afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Worlds whose infohash this pass newly registered.
    pub added: Vec<String>,
    /// Worlds whose infohash this pass removed (opted out, turned
    /// private, or no longer served).
    pub removed: Vec<String>,
    /// Opted-in worlds this pass refused to register, with the reason.
    pub refused: Vec<(String, RegisterRefusal)>,
}

/// The announcement half of world discovery: the set of infohashes a
/// server currently keeps announced on Mainline.
///
/// The sink is the crate's `Publisher` in production; the trait exists
/// so the registry rules (refusal, reconciliation) are testable without
/// a DHT.
pub trait AnnounceSink {
    /// Registers an infohash for announcement; returns whether it was
    /// newly inserted.
    fn add_infohash(&self, infohash: Id) -> bool;
    /// Stops renewing an infohash; returns whether it was registered.
    fn remove_infohash(&self, infohash: &Id) -> bool;
    /// The infohashes currently registered for announcement.
    fn infohashes(&self) -> Vec<Id>;
}

impl AnnounceSink for Publisher {
    fn add_infohash(&self, infohash: Id) -> bool {
        Publisher::add_infohash(self, infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        Publisher::remove_infohash(self, infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        Publisher::infohashes(self)
    }
}

/// The per-world announcement registry. Owns no network state of its
/// own: the sink keeps the announcements current, and this registry
/// decides which worlds may be in it.
#[derive(Debug)]
pub struct WorldAnnouncer<S: AnnounceSink = Publisher> {
    sink: S,
    /// World name -> its infohash, for every world currently announced.
    worlds: BTreeMap<String, Id>,
}

impl WorldAnnouncer<Publisher> {
    /// An announcer publishing `secret`'s endpoint record through
    /// `index`, announcing on the Mainline node `dht`. Publishing runs
    /// in the publisher's background task; nothing is announced until
    /// the first [`WorldAnnouncer::sync`] registers a world.
    pub fn new(secret: iroh_base::SecretKey, dht: Dht, index: AddrIndex) -> Self {
        Self::with_sink(Publisher::new(secret, dht, index))
    }

    /// The endpoint identity this announcer publishes.
    pub fn endpoint_id(&self) -> EndpointId {
        self.sink.id()
    }
}

impl<S: AnnounceSink> WorldAnnouncer<S> {
    /// An announcer over an existing sink (the publisher in production,
    /// a fake in tests).
    pub fn with_sink(sink: S) -> Self {
        Self {
            sink,
            worlds: BTreeMap::new(),
        }
    }

    /// The sink, for inspection (the announced infohashes).
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// Registers one world for announcement, checked at registration
    /// time: the world must be public. Returns whether it was newly
    /// registered. A private world is refused and never reaches the
    /// sink, even if it was announced by an earlier pass — refusal also
    /// removes a stale registration.
    pub fn register(&mut self, world_id: &str, public: bool) -> Result<bool, RegisterRefusal> {
        if !public {
            self.unregister(world_id);
            return Err(RegisterRefusal::PrivateWorld(world_id.to_string()));
        }
        let infohash = world_infohash(world_id);
        let inserted = self.sink.add_infohash(infohash);
        self.worlds.insert(world_id.to_string(), infohash);
        Ok(inserted)
    }

    /// Stops announcing `world_id` (opt-out, or the world is gone).
    /// Returns whether it was registered. The announcement itself
    /// expires from the DHT on its TTL; nothing renews it after this.
    pub fn unregister(&mut self, world_id: &str) -> bool {
        match self.worlds.remove(world_id) {
            Some(infohash) => self.sink.remove_infohash(&infohash),
            None => false,
        }
    }

    /// One reconciliation pass over the served worlds: registers
    /// exactly the worlds that are opted in under `policy` **and**
    /// public under `is_public`, and removes every other world this
    /// registry currently announces. `is_public` is consulted on every
    /// pass, so a world that turns private stops being announced on
    /// the next pass after the change.
    ///
    /// Under a server-wide policy (`DhtPolicy::Server`) the opted-in
    /// set is every served world, so the caller passes the served set
    /// as `served`; under an endpoint policy the opted-in set is the
    /// policy's own world set and `served` is ignored for membership
    /// (it still bounds nothing — the policy set is authoritative).
    pub fn sync(
        &mut self,
        policy: &DhtPolicy,
        served: &BTreeSet<String>,
        is_public: impl Fn(&str) -> bool,
    ) -> SyncReport {
        let opted_in: BTreeSet<String> = match policy {
            DhtPolicy::Off => BTreeSet::new(),
            DhtPolicy::Server => served.clone(),
            DhtPolicy::Endpoint(worlds) => worlds.clone(),
        };
        let mut report = SyncReport::default();
        // Remove first: a world that left the set, or turned private,
        // stops being renewed before anything new is added.
        let current: Vec<String> = self.worlds.keys().cloned().collect();
        for world in current {
            if !opted_in.contains(&world) || !is_public(&world) {
                if self.unregister(&world) {
                    report.removed.push(world);
                }
            }
        }
        for world in &opted_in {
            if self.worlds.contains_key(world) {
                continue;
            }
            match self.register(world, is_public(world)) {
                Ok(true) => report.added.push(world.clone()),
                Ok(false) => {}
                Err(refusal) => report.refused.push((world.clone(), refusal)),
            }
        }
        report
    }

    /// The worlds currently announced, in name order.
    pub fn announced_worlds(&self) -> impl Iterator<Item = &str> {
        self.worlds.keys().map(String::as_str)
    }

    /// The infohashes currently registered with the sink.
    pub fn announced_infohashes(&self) -> Vec<Id> {
        self.sink.infohashes()
    }
}

/// The resolution half of world discovery: world id -> the endpoint
/// IDs that announced serving it.
#[derive(Debug, Clone)]
pub struct WorldResolver {
    resolver: Resolver,
}

impl WorldResolver {
    /// A resolver asking Mainline through `dht` and turning peer
    /// sockets into endpoint identities through `index`. Share the
    /// `dht` node with the announcer when both run on one server.
    pub fn new(dht: Dht, index: AddrIndex) -> Self {
        Self {
            resolver: Resolver::new(dht, index),
        }
    }

    /// Resolves `world_id` to the endpoint IDs that announced it,
    /// sorted, with duplicates removed. An empty result means the DHT
    /// has no live announcement for the world (never announced, opted
    /// out and expired, or private — private worlds are never
    /// announced, so they resolve to nothing by construction).
    pub async fn resolve(&self, world_id: &str) -> anyhow::Result<Vec<EndpointId>> {
        self.resolver
            .resolve(world_infohash(world_id))
            .await
            .map_err(|err| anyhow::anyhow!("world DHT resolve for {world_id}: {err}"))
    }

    /// Bound both fanout and latency. Retain candidates already resolved
    /// even when another Mainline node or index fails to answer.
    pub async fn resolve_bounded(
        &self,
        topic: &str,
        budget: Duration,
        limit: usize,
    ) -> anyhow::Result<Vec<EndpointId>> {
        let mut stream = self.resolver.resolve_stream(world_infohash(topic));
        let mut ids = BTreeSet::new();
        let outcome = tokio::time::timeout(budget, async {
            while ids.len() < limit {
                let Some(id) = stream.next().await else { break };
                ids.insert(id);
            }
        })
        .await;
        anyhow::ensure!(
            outcome.is_ok() || !ids.is_empty(),
            "service lookup timed out"
        );
        Ok(ids.into_iter().collect())
    }

    /// The underlying resolver, for streaming resolution
    /// (`resolve_stream` / `resolve_continuously`) behind a caller's
    /// own deadline.
    pub fn resolver(&self) -> &Resolver {
        &self.resolver
    }
}

/// An address index naming `servers` explicitly — the operator
/// configuration surface. Each server is asked on the Mainline node's
/// own UDP socket. For n0's public servers, build the index with
/// `AddrIndex::discover` instead and pass it to the constructors above.
pub async fn index_with_servers(dht: Dht, servers: &[SocketAddrV4]) -> anyhow::Result<AddrIndex> {
    let mut builder = AddrIndex::builder(dht);
    for server in servers {
        builder = builder.server(*server);
    }
    builder
        .build()
        .await
        .map_err(|err| anyhow::anyhow!("address index build: {err}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use super::*;

    /// An in-memory sink: the registry rules' oracle is the set of
    /// infohashes it holds after each call.
    #[derive(Debug, Default)]
    struct FakeSink {
        hashes: RefCell<HashSet<Id>>,
    }

    impl AnnounceSink for FakeSink {
        fn add_infohash(&self, infohash: Id) -> bool {
            self.hashes.borrow_mut().insert(infohash)
        }

        fn remove_infohash(&self, infohash: &Id) -> bool {
            self.hashes.borrow_mut().remove(infohash)
        }

        fn infohashes(&self) -> Vec<Id> {
            let mut hashes: Vec<Id> = self.hashes.borrow().iter().copied().collect();
            hashes.sort();
            hashes
        }
    }

    fn announcer() -> WorldAnnouncer<FakeSink> {
        WorldAnnouncer::with_sink(FakeSink::default())
    }

    /// Known-answer vectors, computed independently of this crate:
    /// `printf 'id-world-dht-v1world-a' | b3sum` is
    /// `1820e7f4…6d72c`, and `SHA-1` of that digest is the infohash.
    #[test]
    fn test_world_infohash_known_answers() {
        assert_eq!(
            world_infohash("world-a"),
            Id::from([
                0x7b, 0x27, 0xf8, 0x04, 0xb8, 0x34, 0xeb, 0xfe, 0x2d, 0xc2, 0x2f, 0x07, 0x01, 0x8d,
                0x39, 0x7d, 0xea, 0xf2, 0x93, 0x66,
            ])
        );
        assert_eq!(
            world_infohash("world-b"),
            Id::from([
                0x4b, 0x30, 0x13, 0xf7, 0x33, 0xb4, 0x0e, 0xbc, 0x2c, 0xa1, 0x6b, 0xaf, 0xa4, 0xc5,
                0x6e, 0x83, 0xe4, 0xea, 0xe1, 0x3f,
            ])
        );
    }

    #[test]
    fn test_world_infohash_is_per_world() {
        assert_ne!(world_infohash("world-a"), world_infohash("world-b"));
        assert_eq!(world_infohash("world-a"), world_infohash("world-a"));
    }

    #[test]
    fn test_register_public_world_announces_its_infohash() {
        let mut announcer = announcer();
        assert_eq!(announcer.register("world-a", true), Ok(true));
        // Registering again is not new, and the set stays one entry.
        assert_eq!(announcer.register("world-a", true), Ok(false));
        assert_eq!(
            announcer.announced_infohashes(),
            vec![world_infohash("world-a")]
        );
        assert_eq!(
            announcer.announced_worlds().collect::<Vec<_>>(),
            ["world-a"]
        );
    }

    /// The private-world acceptance shape: a membership-gated world is
    /// refused at registration time and nothing reaches the sink.
    #[test]
    fn test_private_world_is_refused_at_registration() {
        let mut announcer = announcer();
        assert_eq!(
            announcer.register("secret-world", false),
            Err(RegisterRefusal::PrivateWorld("secret-world".to_string()))
        );
        assert!(announcer.announced_infohashes().is_empty());
        assert_eq!(announcer.announced_worlds().count(), 0);
    }

    /// A world that turns private stops being announced on the next
    /// pass: the refusal also clears a live registration.
    #[test]
    fn test_world_that_turns_private_is_removed_on_next_pass() {
        let mut announcer = announcer();
        announcer.register("world-a", true).unwrap();
        let policy = DhtPolicy::from_worlds(["world-a"]);
        let report = announcer.sync(&policy, &BTreeSet::new(), |_| false);
        assert_eq!(report.removed, ["world-a"]);
        assert!(announcer.announced_infohashes().is_empty());
    }

    /// The opt-out acceptance shape: opting out removes the infohash
    /// from the announced set.
    #[test]
    fn test_opt_out_removes_the_infohash() {
        let mut announcer = announcer();
        announcer.register("world-a", true).unwrap();
        assert!(announcer.unregister("world-a"));
        assert!(!announcer.unregister("world-a"));
        assert!(announcer.announced_infohashes().is_empty());
    }

    #[test]
    fn test_sync_registers_exactly_the_opted_in_public_worlds() {
        let mut announcer = announcer();
        let policy = DhtPolicy::from_worlds(["world-a", "world-b", "secret-world"]);
        let report = announcer.sync(&policy, &BTreeSet::new(), |world| world != "secret-world");
        assert_eq!(report.added, ["world-a", "world-b"]);
        assert_eq!(
            report.refused,
            [(
                "secret-world".to_string(),
                RegisterRefusal::PrivateWorld("secret-world".to_string())
            )]
        );
        assert_eq!(
            announcer.announced_worlds().collect::<Vec<_>>(),
            ["world-a", "world-b"]
        );
        // A second identical pass adds and removes nothing; the private
        // world is refused again, because the check runs on every pass.
        let report = announcer.sync(&policy, &BTreeSet::new(), |world| world != "secret-world");
        assert!(report.added.is_empty());
        assert!(report.removed.is_empty());
        assert_eq!(report.refused.len(), 1);
    }

    #[test]
    fn test_sync_with_policy_off_announces_nothing() {
        let mut announcer = announcer();
        announcer.register("world-a", true).unwrap();
        let report = announcer.sync(&DhtPolicy::Off, &BTreeSet::new(), |_| true);
        assert_eq!(report.removed, ["world-a"]);
        assert!(announcer.announced_infohashes().is_empty());
    }

    #[test]
    fn test_sync_server_wide_uses_the_served_set() {
        let mut announcer = announcer();
        let served: BTreeSet<String> = ["world-a".to_string()].into_iter().collect();
        let report = announcer.sync(&DhtPolicy::Server, &served, |_| true);
        assert_eq!(report.added, ["world-a"]);
        assert_eq!(
            announcer.announced_infohashes(),
            vec![world_infohash("world-a")]
        );
    }

    mod proptests {
        use std::net::Ipv4Addr;

        use proptest::prelude::*;

        use super::*;

        proptest! {
            #[test]
            fn world_infohash_is_deterministic_and_matches_concat_digest(
                a in ".{0,64}",
                b in ".{0,64}",
            ) {
                let h_a = world_infohash(&a);
                prop_assert_eq!(h_a, world_infohash(&a));
                if a != b {
                    prop_assert_ne!(h_a, world_infohash(&b));
                }

                let mut concat = Vec::new();
                concat.extend_from_slice(WORLD_INFOHASH_DOMAIN.as_bytes());
                concat.extend_from_slice(a.as_bytes());
                let expected = Id::from(
                    iroh_mainline_endpoint_discovery::infohash_from_blake3(&blake3::hash(&concat)),
                );
                prop_assert_eq!(h_a, expected);
            }

            #[test]
            fn network_new_enforces_seed_index_and_address_bounds(
                seeds in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=20),
                indexes in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=20),
            ) {
                let seed_addrs: Vec<SocketAddrV4> = seeds
                    .into_iter()
                    .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
                    .collect();
                let index_addrs: Vec<SocketAddrV4> = indexes
                    .into_iter()
                    .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
                    .collect();

                let expected_ok = (seed_addrs.is_empty() || !index_addrs.is_empty())
                    && seed_addrs.len() <= 16
                    && index_addrs.len() <= 16
                    && seed_addrs
                        .iter()
                        .chain(&index_addrs)
                        .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified());

                let res = Network::new(seed_addrs, index_addrs);
                prop_assert_eq!(res.is_ok(), expected_ok);
            }

            #[test]
            fn world_announcer_sync_matches_opted_in_public_intersection(
                served in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=8),
                endpoint_worlds in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=8),
                public_worlds in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=8),
                policy_kind in 0u8..3u8,
            ) {
                let policy = match policy_kind {
                    0 => DhtPolicy::Off,
                    1 => DhtPolicy::Server,
                    _ => DhtPolicy::Endpoint(endpoint_worlds.clone()),
                };
                let opted_in: BTreeSet<String> = match &policy {
                    DhtPolicy::Off => BTreeSet::new(),
                    DhtPolicy::Server => served.clone(),
                    DhtPolicy::Endpoint(worlds) => worlds.clone(),
                };

                let mut announcer = announcer();
                let report = announcer.sync(&policy, &served, |w| public_worlds.contains(w));

                let expected_announced: Vec<String> = opted_in
                    .iter()
                    .filter(|w| public_worlds.contains(*w))
                    .cloned()
                    .collect();
                let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
                    .iter()
                    .filter(|w| !public_worlds.contains(*w))
                    .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
                    .collect();
                let mut expected_hashes: Vec<Id> = expected_announced
                    .iter()
                    .map(|w| world_infohash(w))
                    .collect();
                expected_hashes.sort();

                let actual_announced: Vec<String> = announcer
                    .announced_worlds()
                    .map(str::to_owned)
                    .collect();
                prop_assert_eq!(actual_announced, expected_announced);
                prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);
                prop_assert_eq!(report.refused, expected_refused);

                // Second identical pass must be idempotent for added/removed.
                let second = announcer.sync(&policy, &served, |w| public_worlds.contains(w));
                prop_assert!(second.added.is_empty());
                prop_assert!(second.removed.is_empty());
            }
        }
    }
}

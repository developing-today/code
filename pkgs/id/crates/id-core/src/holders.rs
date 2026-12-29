//! Holder discovery for blob hashes (Follow-up A of #2050, issue #2260).
//!
//! `pkgs/id` can discover *servers* (see [`crate::discovery`]) but not
//! *content*: nothing says which blob hashes a peer holds. This module adds
//! the missing piece — a provider table mapping a blob hash to the set of
//! holders that carry it, plus the gossip announcement shape used to populate
//! it and the staleness rules that keep it honest.
//!
//! Design notes (issue #2260, Drew's answer "design-mill on the private-world
//! protocol + public-world implementation in parallel"):
//!
//! - This module implements the **public-world** half only. A holder announces
//!   its full hash set for a world it considers public; membership-gated
//!   (private) worlds are intentionally NOT announced here, because doing so
//!   on the shared public discovery topic would leak their holdings. The
//!   private-world protocol is deferred to the design-mill track and will
//!   plug into the same [`ProviderTable`] / [`HolderAnnouncement`] shapes.
//! - Staleness reuses the discovery plane's announce/stale cadence
//!   ([`crate::discovery::ANNOUNCE_INTERVAL`] / [`STALE_THRESHOLD`]) so a
//!   holder that goes silent expires on the same shape as a peer.
//! - Held-range summaries are coarse on purpose (complete / ranges / unknown)
//!   so an announcement stays small; the multi-provider scheduler (#2261) is
//!   the consumer and asks for exact ranges only when it actually fetches.
//!
//! Compact vs. full announcements: small worlds announce the full exact
//! set; large worlds announce an exact prefix capped at
//! [`HOLDER_ANNOUNCEMENT_CAP`]. [`HolderAnnouncement::truncated`] marks the
//! omission; readers use rendezvous for the rest. V1 does not carry a
//! Bloom filter. A future negotiated hint is considered in
//! `doc/2026-12-12_id-holder-bloom-tail/README.md` (#22340).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh_base::EndpointId;
use iroh_blobs::Hash;
use serde::{Deserialize, Serialize};

/// How many hashes a single announcement carries before it is marked
/// truncated.
///
/// Worlds smaller than this announce everything; larger ones
/// announce a prefix and rely on the rendezvous (public server) query for
/// the rest. 256 keeps a postcard frame well under a typical gossip
/// message size while covering the common small-world case.
pub const HOLDER_ANNOUNCEMENT_CAP: usize = 256;

/// Coarse held-range summary for one blob on one holder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldRanges {
    /// The holder has the whole blob.
    Complete,
    /// The holder has some verified ranges, given as `(start, end)` byte
    /// offsets (half-open).
    Ranges(Vec<(u64, u64)>),
    /// The holder's held ranges are not known (e.g. learned from a
    /// presence-only announcement).
    Unknown,
}

/// One row of the provider table: a single holder of a single hash.
#[derive(Debug, Clone)]
pub struct HolderEntry {
    /// The holder's endpoint identity.
    pub endpoint: EndpointId,
    /// Coarse held-range summary.
    pub ranges: HeldRanges,
    /// Local monotonic instant when this entry was last refreshed.
    pub last_seen: Instant,
    /// The world this holding belongs to, when scoped. `None` means an
    /// unscoped (global/public-aggregate) holding.
    pub world: Option<String>,
}

/// Gossip announcement shape for holder discovery.
///
/// Carried on the existing discovery plane. `world` is `Some` for a
/// per-world announcement (the only kind a public-world holder makes) and
/// `None` for a node-wide aggregate. `truncated` signals that `hashes`
/// contains only the first [`HOLDER_ANNOUNCEMENT_CAP`] entries.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HolderAnnouncement {
    /// The announcing node's identity.
    pub node_id: EndpointId,
    /// World scope, if any. Public worlds only in this implementation.
    pub world: Option<String>,
    /// Held blob hashes (full set for small worlds, prefix for large).
    pub hashes: Vec<Hash>,
    /// Held-range summaries for a subset of `hashes`, as `(hash, ranges)`
    /// pairs (issue #2262). A hash with no pair here is recorded as
    /// [`HeldRanges::Unknown`]. `#[serde(default)]` keeps announcements
    /// serialized before this field existed parsing unchanged.
    #[serde(default)]
    pub ranges: Vec<(Hash, HeldRanges)>,
    /// Whether `hashes` was truncated to [`HOLDER_ANNOUNCEMENT_CAP`].
    pub truncated: bool,
    /// Unix timestamp (seconds) when this announcement was created.
    pub timestamp_secs: u64,
}

impl HolderAnnouncement {
    /// Build an announcement from a set of held hashes, applying the cap.
    pub fn new(
        node_id: EndpointId,
        world: Option<String>,
        held: impl IntoIterator<Item = Hash>,
        timestamp_secs: u64,
    ) -> Self {
        let mut hashes: Vec<Hash> = held.into_iter().collect();
        let truncated = hashes.len() > HOLDER_ANNOUNCEMENT_CAP;
        if truncated {
            hashes.truncate(HOLDER_ANNOUNCEMENT_CAP);
        }
        Self {
            node_id,
            world,
            hashes,
            ranges: Vec::new(),
            truncated,
            timestamp_secs,
        }
    }

    /// Build an announcement from `(hash, ranges)` pairs, applying the cap.
    ///
    /// The pair list is the source of truth: `hashes` is derived from it,
    /// so the two never disagree, and both truncate together at
    /// [`HOLDER_ANNOUNCEMENT_CAP`].
    pub fn new_with_ranges(
        node_id: EndpointId,
        world: Option<String>,
        held: impl IntoIterator<Item = (Hash, HeldRanges)>,
        timestamp_secs: u64,
    ) -> Self {
        let mut ranges: Vec<(Hash, HeldRanges)> = held.into_iter().collect();
        let truncated = ranges.len() > HOLDER_ANNOUNCEMENT_CAP;
        if truncated {
            ranges.truncate(HOLDER_ANNOUNCEMENT_CAP);
        }
        let hashes: Vec<Hash> = ranges.iter().map(|(h, _)| *h).collect();
        Self {
            node_id,
            world,
            hashes,
            ranges,
            truncated,
            timestamp_secs,
        }
    }
}

/// world (Option) -> hash -> endpoint -> entry.
type WorldTable = HashMap<Option<String>, HashMap<Hash, HashMap<EndpointId, HolderEntry>>>;

/// The locked table state: the world table plus a reverse index from
/// `(world, endpoint)` to the hashes that endpoint currently holds there.
///
/// The index exists so a complete announcement replaces exactly the
/// announcer's previous holdings. Without it, replacement scanned every
/// hash in the world — O(hashes in world) per announcement, however few
/// hashes the announcer itself held (Bolt, #16659).
#[derive(Debug, Default)]
struct Tables {
    worlds: WorldTable,
    by_holder: HashMap<(Option<String>, EndpointId), HashSet<Hash>>,
}

/// Thread-safe in-memory provider table: hash -> (endpoint -> holder entry).
///
/// Cheaply cloneable (backed by `Arc`), safe to share across async tasks.
/// Mirrors [`crate::discovery::PeerDiscovery`] in shape so callers familiar
/// with the peer table feel at home.
#[derive(Debug, Clone)]
pub struct ProviderTable {
    entries: Arc<RwLock<Tables>>,
}

impl ProviderTable {
    /// Create an empty provider table.
    pub fn new() -> Self {
        Self {
            entries: Arc::new(RwLock::new(Tables::default())),
        }
    }

    /// Read access to the table. The table is a plain cache with no
    /// cross-entry invariant, so a writer that panicked mid-update cannot
    /// leave it inconsistent: recover the guard instead of panicking.
    fn read_entries(&self) -> RwLockReadGuard<'_, Tables> {
        self.entries.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write access to the table; poison is recovered as in [`Self::read_entries`].
    fn write_entries(&self) -> RwLockWriteGuard<'_, Tables> {
        self.entries.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Record (or refresh) a holder for `(world, hash)`.
    pub fn record(
        &self,
        world: Option<String>,
        hash: Hash,
        endpoint: EndpointId,
        ranges: HeldRanges,
        now: Instant,
    ) {
        let mut guard = self.write_entries();
        guard
            .by_holder
            .entry((world.clone(), endpoint))
            .or_default()
            .insert(hash);
        let world_map = guard.worlds.entry(world.clone()).or_default();
        let hash_map = world_map.entry(hash).or_default();
        hash_map.insert(
            endpoint,
            HolderEntry {
                endpoint,
                ranges,
                last_seen: now,
                world: world,
            },
        );
    }

    /// Record a whole announcement into the table.
    pub fn apply_announcement(&self, ann: &HolderAnnouncement, now: Instant) {
        let mut guard = self.write_entries();

        // A complete announcement replaces this endpoint's holdings for the
        // world. A truncated announcement is only a prefix, so omitted hashes
        // must remain until a complete snapshot or stale cleanup removes them.
        // Replacement removes exactly the announcer's indexed hashes rather
        // than scanning every hash in the world (Bolt, #16659).
        let previous = if ann.truncated {
            None
        } else {
            guard.by_holder.remove(&(ann.world.clone(), ann.node_id))
        };
        if let Some(previous) = previous {
            let world_map = guard.worlds.entry(ann.world.clone()).or_default();
            // Drop only the hash maps this removal emptied — a
            // retain over the whole world would keep the pass
            // O(hashes in world) and defeat the index.
            let mut emptied: Vec<Hash> = Vec::new();
            for hash in &previous {
                if let Some(hash_map) = world_map.get_mut(hash) {
                    hash_map.remove(&ann.node_id);
                    if hash_map.is_empty() {
                        emptied.push(*hash);
                    }
                }
            }
            for hash in emptied {
                world_map.remove(&hash);
            }
        }

        {
            let world_map = guard.worlds.entry(ann.world.clone()).or_default();
            let summaries: HashMap<&Hash, &HeldRanges> =
                ann.ranges.iter().map(|(h, r)| (h, r)).collect();
            for h in &ann.hashes {
                let ranges = summaries
                    .get(h)
                    .map_or(HeldRanges::Unknown, |r| (*r).clone());
                let hash_map = world_map.entry(*h).or_default();
                hash_map.insert(
                    ann.node_id,
                    HolderEntry {
                        endpoint: ann.node_id,
                        ranges,
                        last_seen: now,
                        world: ann.world.clone(),
                    },
                );
            }
        }
        if !ann.hashes.is_empty() {
            guard
                .by_holder
                .entry((ann.world.clone(), ann.node_id))
                .or_default()
                .extend(ann.hashes.iter().copied());
        }
        guard.worlds.retain(|_, world_map| !world_map.is_empty());
    }

    /// Snapshot of holders for `(world, hash)`, freshest first.
    pub fn holders(&self, world: Option<&str>, hash: &Hash) -> Vec<HolderEntry> {
        let guard = self.read_entries();
        let world_key = world.map(std::borrow::ToOwned::to_owned);
        guard
            .worlds
            .get(&world_key)
            .and_then(|m| m.get(hash))
            .map(|hm| {
                let mut v: Vec<HolderEntry> = hm.values().cloned().collect();
                v.sort_by_key(|a| std::cmp::Reverse(a.last_seen));
                v
            })
            .unwrap_or_default()
    }

    /// Number of distinct hashes tracked for a world.
    pub fn hash_count(&self, world: Option<&str>) -> usize {
        let guard = self.read_entries();
        let world_key = world.map(std::borrow::ToOwned::to_owned);
        guard
            .worlds
            .get(&world_key)
            .map_or(0, std::collections::HashMap::len)
    }

    /// Remove entries older than `max_age`. Returns the number removed.
    pub fn remove_stale(&self, max_age: Duration) -> usize {
        let mut guard = self.write_entries();
        let mut removed = 0usize;
        let mut pruned: Vec<(Option<String>, EndpointId, Hash)> = Vec::new();
        for (world, world_map) in &mut guard.worlds {
            for (hash, hash_map) in world_map.iter_mut() {
                let before = hash_map.len();
                let doomed: Vec<EndpointId> = hash_map
                    .iter()
                    .filter(|(_, e)| e.last_seen.elapsed() > max_age)
                    .map(|(endpoint, _)| *endpoint)
                    .collect();
                for endpoint in doomed {
                    hash_map.remove(&endpoint);
                    pruned.push((world.clone(), endpoint, *hash));
                }
                removed += before - hash_map.len();
            }
            // drop empty hash maps
            world_map.retain(|_, hm| !hm.is_empty());
        }
        guard.worlds.retain(|_, wm| !wm.is_empty());
        // Keep the reverse index exact: a pruned row must not be
        // "replaced" again by a later complete announcement.
        for (world, endpoint, hash) in pruned {
            let key = (world, endpoint);
            if let Some(hashes) = guard.by_holder.get_mut(&key) {
                hashes.remove(&hash);
                if hashes.is_empty() {
                    guard.by_holder.remove(&key);
                }
            }
        }
        removed
    }

    /// Total number of (world, hash, holder) rows.
    pub fn len(&self) -> usize {
        let guard = self.read_entries();
        guard
            .worlds
            .values()
            .map(|wm| {
                wm.values()
                    .map(std::collections::HashMap::len)
                    .sum::<usize>()
            })
            .sum()
    }

    /// Whether no holder rows are currently tracked.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for ProviderTable {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience: current unix timestamp in seconds.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Build a holder announcement for a public world from a set of held hashes.
pub fn announce(
    node_id: EndpointId,
    world: Option<String>,
    held: impl IntoIterator<Item = Hash>,
) -> HolderAnnouncement {
    HolderAnnouncement::new(node_id, world, held, now_secs())
}

/// Whether a world should be announced publicly.
///
/// Membership-gated (private)
/// worlds must never be announced on the shared plane; only worlds the caller
/// has classified as public are eligible. The caller is responsible for that
/// classification — this helper just documents the contract.
pub fn is_public_world(world: &str) -> bool {
    // A world is treated as public when its name begins with the public
    // prefix convention used elsewhere in id. Conservative default: only
    // explicitly-prefixed worlds are public; everything else is treated as
    // potentially membership-gated and must not be announced.
    world.starts_with("public:") || world == "public"
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use iroh_base::SecretKey;

    fn node(n: u8) -> EndpointId {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn h(n: u8) -> Hash {
        // Hash::from_bytes expects [u8; 32]
        Hash::from([n; 32])
    }

    #[test]
    fn record_and_query() {
        let t = ProviderTable::new();
        let n = node(1);
        t.record(None, h(1), n, HeldRanges::Complete, Instant::now());
        let hs = t.holders(None, &h(1));
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].endpoint, n);
    }

    #[test]
    fn world_scoping() {
        let t = ProviderTable::new();
        let n = node(2);
        t.record(
            Some("w1".into()),
            h(1),
            n,
            HeldRanges::Complete,
            Instant::now(),
        );
        // different world bucket -> not found
        assert!(t.holders(Some("w2"), &h(1)).is_empty());
        assert_eq!(t.holders(Some("w1"), &h(1)).len(), 1);
    }

    #[test]
    fn apply_announcement() {
        let t = ProviderTable::new();
        let n = node(3);
        let ann = HolderAnnouncement::new(n, Some("public".into()), vec![h(1), h(2)], 1);
        t.apply_announcement(&ann, Instant::now());
        assert_eq!(t.holders(Some("public"), &h(1)).len(), 1);
        assert_eq!(t.holders(Some("public"), &h(2)).len(), 1);
    }

    #[test]
    fn complete_announcement_replaces_only_that_endpoint_in_that_world() {
        let t = ProviderTable::new();
        let endpoint = node(30);
        let other_endpoint = node(31);
        let now = Instant::now();
        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public:a".into()), vec![h(1), h(2)], 1),
            now,
        );
        t.record(
            Some("public:a".into()),
            h(2),
            other_endpoint,
            HeldRanges::Complete,
            now,
        );
        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public:b".into()), vec![h(2)], 2),
            now,
        );

        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public:a".into()), vec![h(1)], 3),
            now,
        );

        assert!(
            t.holders(Some("public:a"), &h(2))
                .iter()
                .all(|e| e.endpoint != endpoint)
        );
        assert_eq!(t.holders(Some("public:a"), &h(2)).len(), 1);
        assert_eq!(t.holders(Some("public:a"), &h(1)).len(), 1);
        assert_eq!(t.holders(Some("public:b"), &h(2)).len(), 1);
    }

    #[test]
    fn truncated_announcement_retains_omitted_hashes() {
        let t = ProviderTable::new();
        let endpoint = node(32);
        let now = Instant::now();
        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public".into()), vec![h(1), h(2)], 1),
            now,
        );
        let mut truncated = HolderAnnouncement::new(endpoint, Some("public".into()), vec![h(1)], 2);
        truncated.truncated = true;
        t.apply_announcement(&truncated, now);

        assert_eq!(t.holders(Some("public"), &h(2)).len(), 1);
    }

    #[test]
    fn empty_complete_announcement_clears_endpoint_holdings() {
        let t = ProviderTable::new();
        let endpoint = node(33);
        let now = Instant::now();
        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public".into()), vec![h(1)], 1),
            now,
        );
        t.apply_announcement(
            &HolderAnnouncement::new(endpoint, Some("public".into()), Vec::new(), 2),
            now,
        );

        assert!(t.holders(Some("public"), &h(1)).is_empty());
        assert!(t.is_empty());
    }

    #[test]
    fn complete_announcement_replaces_recorded_holdings() {
        // Oracle: replacement covers holdings written by record(), not
        // only holdings from earlier announcements — the reverse index
        // is maintained on both write paths (Bolt, #16659).
        let t = ProviderTable::new();
        let n = node(50);
        let now = Instant::now();
        t.record(Some("public".into()), h(1), n, HeldRanges::Complete, now);
        t.record(Some("public".into()), h(2), n, HeldRanges::Complete, now);
        t.apply_announcement(
            &HolderAnnouncement::new(n, Some("public".into()), vec![h(2)], 2),
            now,
        );
        assert!(t.holders(Some("public"), &h(1)).is_empty());
        assert_eq!(t.holders(Some("public"), &h(2)).len(), 1);
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn stale_pruned_holdings_stay_pruned() {
        // Oracle: remove_stale prunes the reverse index too, so a later
        // complete announcement starts from the pruned state and the
        // table stays consistent (Bolt, #16659).
        let t = ProviderTable::new();
        let n = node(51);
        let now = Instant::now();
        t.record(Some("public".into()), h(1), n, HeldRanges::Complete, now);
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(t.remove_stale(Duration::ZERO), 1);
        t.apply_announcement(
            &HolderAnnouncement::new(n, Some("public".into()), vec![h(2)], 2),
            Instant::now(),
        );
        assert!(t.holders(Some("public"), &h(1)).is_empty());
        assert_eq!(t.holders(Some("public"), &h(2)).len(), 1);
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn announcement_json_with_ranges_survives_apply() {
        // Oracle: issue #2262 — a partial holder's announced held-ranges
        // summary is what the provider table must record. An announcement
        // carrying `ranges` on the wire must not degrade to Unknown.
        let n = node(40);
        let hash = h(7);
        let ann = HolderAnnouncement::new(n, Some("public".into()), vec![hash], 1);
        let mut wire = serde_json::to_value(&ann).expect("announcement serializes");
        wire["ranges"] = serde_json::json!([[hash, { "Ranges": [[0, 10]] }]]);
        let decoded: HolderAnnouncement =
            serde_json::from_value(wire).expect("announcement with ranges parses");
        let t = ProviderTable::new();
        t.apply_announcement(&decoded, Instant::now());
        let hs = t.holders(Some("public"), &hash);
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].ranges, HeldRanges::Ranges(vec![(0, 10)]));
    }

    #[test]
    fn announcement_json_without_ranges_records_unknown() {
        // Oracle: pre-#2262 payloads carry no `ranges` field; they must
        // still parse and record Unknown, exactly as before.
        let n = node(41);
        let hash = h(8);
        let ann = HolderAnnouncement::new(n, Some("public".into()), vec![hash], 1);
        let wire = serde_json::to_value(&ann).expect("announcement serializes");
        let decoded: HolderAnnouncement =
            serde_json::from_value(wire).expect("legacy announcement parses");
        let t = ProviderTable::new();
        t.apply_announcement(&decoded, Instant::now());
        let hs = t.holders(Some("public"), &hash);
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].ranges, HeldRanges::Unknown);
    }

    #[test]
    fn announcement_with_ranges_records_summaries() {
        // Oracle: issue #2262 — summaries carried by an announcement are
        // recorded per hash; hashes without a pair stay Unknown.
        let t = ProviderTable::new();
        let n = node(42);
        let ann = HolderAnnouncement::new_with_ranges(
            n,
            Some("public".into()),
            vec![
                (h(1), HeldRanges::Ranges(vec![(0, 10)])),
                (h(2), HeldRanges::Complete),
            ],
            1,
        );
        t.apply_announcement(&ann, Instant::now());
        assert_eq!(
            t.holders(Some("public"), &h(1))[0].ranges,
            HeldRanges::Ranges(vec![(0, 10)])
        );
        assert_eq!(
            t.holders(Some("public"), &h(2))[0].ranges,
            HeldRanges::Complete
        );
    }

    #[test]
    fn announcement_ranges_serde_round_trip() {
        let n = node(43);
        let ann = HolderAnnouncement::new_with_ranges(
            n,
            Some("public".into()),
            vec![(h(3), HeldRanges::Ranges(vec![(5, 9), (20, 30)]))],
            7,
        );
        let decoded: HolderAnnouncement =
            serde_json::from_str(&serde_json::to_string(&ann).expect("serializes"))
                .expect("round-trip parses");
        assert_eq!(decoded, ann);
    }

    #[test]
    fn ranges_cap_matches_hash_cap() {
        let n = node(44);
        let many: Vec<(Hash, HeldRanges)> = (0..300u16)
            .map(|x| (h(x.to_le_bytes()[0]), HeldRanges::Complete))
            .collect();
        let ann = HolderAnnouncement::new_with_ranges(n, None, many, 1);
        assert!(ann.truncated);
        assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
        assert_eq!(ann.ranges.len(), HOLDER_ANNOUNCEMENT_CAP);
    }

    #[test]
    fn truncated_cap() {
        let n = node(4);
        let many: Vec<Hash> = (0..300u16).map(|x| h(x.to_le_bytes()[0])).collect();
        let ann = HolderAnnouncement::new(n, None, many, 1);
        assert!(ann.truncated);
        assert_eq!(ann.hashes.len(), HOLDER_ANNOUNCEMENT_CAP);
    }

    #[test]
    fn remove_stale() {
        let t = ProviderTable::new();
        let n = node(5);
        // record with an instant far in the past by using elapsed check:
        // remove_stale uses last_seen.elapsed(); record now then sleep not needed;
        // instead test count stays when fresh.
        t.record(None, h(9), n, HeldRanges::Complete, Instant::now());
        assert_eq!(t.len(), 1);
        // nothing stale yet
        assert_eq!(t.remove_stale(Duration::from_secs(3600)), 0);
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn holders_sorted_freshest_first() {
        let t = ProviderTable::new();
        let a = node(6);
        let b = node(7);
        let now = Instant::now();
        t.record(None, h(3), a, HeldRanges::Complete, now);
        // b recorded slightly later
        t.record(
            None,
            h(3),
            b,
            HeldRanges::Complete,
            now + Duration::from_secs(1),
        );
        let hs = t.holders(None, &h(3));
        assert_eq!(hs[0].endpoint, b);
    }

    #[test]
    fn serde_rejects_unknown_fields_on_holder_announcement() {
        let ann = HolderAnnouncement::new(node(8), None, [h(1)], 1_700_000_000);
        let mut val = serde_json::to_value(&ann).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<HolderAnnouncement>(val).is_err());
    }
}

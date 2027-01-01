//! Property-based integration tests for `id_sync::world_dht` (`dht` feature).
//!
//! Verifies `world_infohash` determinism and distinctness, `Network::new`
//! seed/index/port/unspecified-IP bounds, `WorldAnnouncer` register/unregister
//! idempotence and stale-registration eviction when a world turns private, and
//! multi-step `WorldAnnouncer::sync` transition reports (`added`, `removed`,
//! `refused`).
//!
//! Refs #18519, #2263.

#![cfg(feature = "dht")]
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, SyncReport, WORLD_INFOHASH_DOMAIN, WorldAnnouncer,
    world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemSink {
    hashes: RefCell<HashSet<Id>>,
}

impl AnnounceSink for MemSink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.hashes.borrow_mut().insert(infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.hashes.borrow_mut().remove(infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        let mut out: Vec<Id> = self.hashes.borrow().iter().copied().collect();
        out.sort();
        out
    }
}

fn opted_in_set(policy: &DhtPolicy, served: &BTreeSet<String>) -> BTreeSet<String> {
    match policy {
        DhtPolicy::Off => BTreeSet::new(),
        DhtPolicy::Server => served.clone(),
        DhtPolicy::Endpoint(worlds) => worlds.clone(),
    }
}

fn make_policy(kind: u8, endpoint_worlds: &BTreeSet<String>) -> DhtPolicy {
    match kind {
        0 => DhtPolicy::Off,
        1 => DhtPolicy::Server,
        _ => DhtPolicy::Endpoint(endpoint_worlds.clone()),
    }
}

fn debug_name_is_network(value: &Network) -> bool {
    format!("{value:?}").contains("Network")
}

proptest! {
    #[test]
    fn world_infohash_is_deterministic_and_separates_distinct_worlds(
        a in ".{0,64}",
        b in ".{0,64}",
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha = world_infohash(&a);
        let ha2 = world_infohash(&a);
        prop_assert_eq!(ha, ha2);
        if a != b {
            prop_assert_ne!(ha, world_infohash(&b));
        }
    }

    #[test]
    fn network_new_enforces_cardinality_and_address_validity(
        seeds in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=18),
        indexes in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=18),
    ) {
        let seed_addrs: Vec<SocketAddrV4> = seeds
            .into_iter()
            .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
            .collect();
        let index_addrs: Vec<SocketAddrV4> = indexes
            .into_iter()
            .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
            .collect();

        let valid_pair = seed_addrs.is_empty() || !index_addrs.is_empty();
        let valid_len = seed_addrs.len() <= 16 && index_addrs.len() <= 16;
        let valid_addrs = seed_addrs
            .iter()
            .chain(&index_addrs)
            .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified());

        let res = Network::new(seed_addrs, index_addrs);
        prop_assert_eq!(res.is_ok(), valid_pair && valid_len && valid_addrs);

        let default_net = Network::default();
        prop_assert!(debug_name_is_network(&default_net));
        prop_assert!(Network::new(Vec::new(), Vec::new()).is_ok());
    }

    #[test]
    fn world_announcer_register_unregister_and_privacy_eviction(
        world in "[a-z0-9_-]{1,24}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(
            announcer.announced_worlds().collect::<Vec<_>>(),
            vec![world.as_str()]
        );
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Re-registering as private must refuse and evict the stale registration.
        let refusal = announcer.register(&world, false);
        prop_assert_eq!(refusal.clone(), Err(RegisterRefusal::PrivateWorld(world.clone())));
        if let Err(err) = refusal {
            let msg = err.to_string();
            prop_assert!(msg.contains(&world));
            prop_assert!(msg.contains("private"));
        }
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(!announcer.unregister(&world));

        // Register again then explicitly unregister.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert!(announcer.unregister(&world));
        prop_assert!(!announcer.unregister(&world));
        prop_assert!(announcer.sink().infohashes().is_empty());
    }

    #[test]
    fn world_announcer_multi_step_sync_transitions_and_report_accuracy(
        served1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        ep1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        pub1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        kind1 in 0u8..3u8,
        served2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        ep2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        pub2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=8),
        kind2 in 0u8..3u8,
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());

        let policy1 = make_policy(kind1, &ep1);
        let opted1 = opted_in_set(&policy1, &served1);
        let active1: BTreeSet<String> = opted1.intersection(&pub1).cloned().collect();
        let refused1: Vec<(String, RegisterRefusal)> = opted1
            .difference(&pub1)
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();

        let r1 = announcer.sync(&policy1, &served1, |w| pub1.contains(w));
        prop_assert_eq!(r1.added, active1.iter().cloned().collect::<Vec<_>>());
        prop_assert!(r1.removed.is_empty());
        prop_assert_eq!(r1.refused, refused1);

        let policy2 = make_policy(kind2, &ep2);
        let opted2 = opted_in_set(&policy2, &served2);
        let active2: BTreeSet<String> = opted2.intersection(&pub2).cloned().collect();
        let expected_added2: Vec<String> = active2.difference(&active1).cloned().collect();
        let expected_removed2: Vec<String> = active1.difference(&active2).cloned().collect();
        let expected_refused2: Vec<(String, RegisterRefusal)> = opted2
            .difference(&pub2)
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();

        let r2 = announcer.sync(&policy2, &served2, |w| pub2.contains(w));
        prop_assert_eq!(r2.added, expected_added2);
        prop_assert_eq!(r2.removed, expected_removed2);
        prop_assert_eq!(&r2.refused, &expected_refused2);

        let mut expected_hashes: Vec<Id> = active2.iter().map(|w| world_infohash(w)).collect();
        expected_hashes.sort();
        prop_assert_eq!(
            announcer.announced_worlds().map(str::to_owned).collect::<Vec<_>>(),
            active2.iter().cloned().collect::<Vec<_>>()
        );
        prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);

        // Third pass with identical inputs is idempotent for added and removed.
        let r3 = announcer.sync(&policy2, &served2, |w| pub2.contains(w));
        prop_assert_eq!(
            r3,
            SyncReport {
                added: Vec::new(),
                removed: Vec::new(),
                refused: r2.refused,
            }
        );
    }
}

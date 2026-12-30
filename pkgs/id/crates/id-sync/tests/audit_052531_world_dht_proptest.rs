#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::world_dht`] (Run 121).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Covers
//! `Network::new` seed/index pairing, 16-entry cap, and nonzero address
//! validation; `world_infohash` determinism and domain separation;
//! `WorldAnnouncer::register` / `unregister` private-world refusal and stale
//! eviction; and multi-pass `WorldAnnouncer::sync` reconciliation and
//! idempotence across `DhtPolicy::{Off, Server, Endpoint}`.
//!
//! Refs #18519, #2263, #2260.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct RecordingSink {
    hashes: RefCell<HashSet<Id>>,
}

impl AnnounceSink for RecordingSink {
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

fn policy_from(kind: u8, worlds: &BTreeSet<String>) -> DhtPolicy {
    match kind {
        0 => DhtPolicy::Off,
        1 => DhtPolicy::Server,
        _ => DhtPolicy::Endpoint(worlds.clone()),
    }
}

fn opted_in_set(policy: &DhtPolicy, served: &BTreeSet<String>) -> BTreeSet<String> {
    match policy {
        DhtPolicy::Off => BTreeSet::new(),
        DhtPolicy::Server => served.clone(),
        DhtPolicy::Endpoint(worlds) => worlds.clone(),
    }
}

proptest! {
    #[test]
    fn network_new_enforces_pairing_cap_and_nonzero_addr_invariants(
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

        let result = Network::new(seed_addrs, index_addrs);
        prop_assert_eq!(result.is_ok(), expected_ok);
    }

    #[test]
    fn world_infohash_is_deterministic_distinct_and_domain_separated(
        a in "[a-zA-Z0-9._-]{0,48}",
        b in "[a-zA-Z0-9._-]{0,48}",
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha = world_infohash(&a);
        prop_assert_eq!(ha, world_infohash(&a));
        if a != b {
            prop_assert_ne!(ha, world_infohash(&b));
        }
        let prefixed = format!("{WORLD_INFOHASH_DOMAIN}{a}");
        prop_assert_ne!(ha, world_infohash(&prefixed));
    }

    #[test]
    fn register_and_unregister_enforce_private_refusal_and_eviction(
        world_id in "[a-z0-9_-]{1,24}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        // Refusing a private world before any registration leaves sink empty.
        prop_assert_eq!(
            announcer.register(&world_id, false),
            Err(RegisterRefusal::PrivateWorld(world_id.clone()))
        );
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert!(!announcer.unregister(&world_id));

        // Registering public succeeds once, then idempotently returns Ok(false).
        prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
        prop_assert_eq!(announcer.register(&world_id, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world_id)]);

        // Re-registering as private refuses AND evicts the stale announcement.
        prop_assert_eq!(
            announcer.register(&world_id, false),
            Err(RegisterRefusal::PrivateWorld(world_id.clone()))
        );
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);

        // Re-registering public then explicitly unregistering clears state cleanly.
        prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
        prop_assert!(announcer.unregister(&world_id));
        prop_assert!(!announcer.unregister(&world_id));
        prop_assert!(announcer.announced_infohashes().is_empty());
    }

    #[test]
    fn sync_reconciles_two_pass_transitions_and_is_idempotent(
        served_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        endpoint_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        public_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        kind_1 in 0u8..3u8,
        served_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        endpoint_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        public_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        kind_2 in 0u8..3u8,
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        let p1 = policy_from(kind_1, &endpoint_1);
        let opt1 = opted_in_set(&p1, &served_1);
        let rep1 = announcer.sync(&p1, &served_1, |w| public_1.contains(w));

        let expected_1: BTreeSet<String> = opt1.intersection(&public_1).cloned().collect();
        let expected_refused_1: Vec<(String, RegisterRefusal)> = opt1
            .difference(&public_1)
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();
        prop_assert_eq!(rep1.added, expected_1.iter().cloned().collect::<Vec<_>>());
        prop_assert!(rep1.removed.is_empty());
        prop_assert_eq!(rep1.refused, expected_refused_1);

        // Second pass with independent policy, served set, and visibility.
        let p2 = policy_from(kind_2, &endpoint_2);
        let opt2 = opted_in_set(&p2, &served_2);
        let rep2 = announcer.sync(&p2, &served_2, |w| public_2.contains(w));

        let expected_2: BTreeSet<String> = opt2.intersection(&public_2).cloned().collect();
        let expected_added_2: Vec<String> = expected_2.difference(&expected_1).cloned().collect();
        let expected_removed_2: Vec<String> = expected_1.difference(&expected_2).cloned().collect();
        let expected_refused_2: Vec<(String, RegisterRefusal)> = opt2
            .difference(&public_2)
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();
        let mut expected_hashes_2: Vec<Id> = expected_2.iter().map(|w| world_infohash(w)).collect();
        expected_hashes_2.sort();

        prop_assert_eq!(rep2.added, expected_added_2);
        prop_assert_eq!(rep2.removed, expected_removed_2);
        prop_assert_eq!(&rep2.refused, &expected_refused_2);
        prop_assert_eq!(
            announcer.announced_worlds().map(str::to_owned).collect::<Vec<_>>(),
            expected_2.iter().cloned().collect::<Vec<_>>()
        );
        prop_assert_eq!(announcer.announced_infohashes(), expected_hashes_2);

        // Repeating pass 2 is idempotent for added/removed, while still refusing private opted-in worlds.
        let rep3 = announcer.sync(&p2, &served_2, |w| public_2.contains(w));
        prop_assert!(rep3.added.is_empty());
        prop_assert!(rep3.removed.is_empty());
        prop_assert_eq!(&rep3.refused, &rep2.refused);
    }
}

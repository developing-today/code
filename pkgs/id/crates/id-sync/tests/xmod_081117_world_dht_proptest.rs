//! Property-based tests for `world_dht` network config validation,
//! infohash derivation, `WorldAnnouncer` registration/refusal, and
//! `DhtPolicy` reconciliation invariants.
//!
//! Refs #18519, #4406.

#![cfg(feature = "dht")]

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
struct MemSink {
    announced: RefCell<HashSet<Id>>,
}

impl AnnounceSink for MemSink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.announced.borrow_mut().insert(infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.announced.borrow_mut().remove(infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.announced.borrow().iter().copied().collect()
    }
}

fn arb_valid_addr() -> impl Strategy<Value = SocketAddrV4> {
    (
        prop::array::uniform4(any::<u8>())
            .prop_map(Ipv4Addr::from)
            .prop_filter("non-unspecified IPv4", |ip| !ip.is_unspecified()),
        1_u16..=u16::MAX,
    )
        .prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

fn arb_world_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "alpha".to_owned(),
        "beta".to_owned(),
        "delta".to_owned(),
        "epsilon".to_owned(),
        "gamma".to_owned(),
        "omega".to_owned(),
        "sigma".to_owned(),
        "zeta".to_owned(),
    ])
}

fn arb_world_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_world_name(), 0..=8)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_network_validation_enforces_seeds_indexes_bounds_and_nonzero_addrs(
        seeds in prop::collection::vec(arb_valid_addr(), 0..=16),
        indexes in prop::collection::vec(arb_valid_addr(), 0..=16),
        sample_addr in arb_valid_addr(),
    ) {
        let should_succeed = seeds.is_empty() || !indexes.is_empty();
        prop_assert_eq!(Network::new(seeds.clone(), indexes.clone()).is_ok(), should_succeed);

        // Over 16 entries in either list must be rejected.
        let mut too_many_indexes = vec![sample_addr; 17];
        prop_assert!(Network::new(Vec::new(), too_many_indexes.clone()).is_err());
        too_many_indexes.truncate(1);
        let too_many_seeds = vec![sample_addr; 17];
        prop_assert!(Network::new(too_many_seeds, too_many_indexes.clone()).is_err());

        // Port 0 and unspecified IPv4 must be rejected in both seeds and indexes.
        let zero_port = SocketAddrV4::new(*sample_addr.ip(), 0);
        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, sample_addr.port());
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());
        prop_assert!(Network::new(Vec::new(), vec![unspec_ip]).is_err());
        prop_assert!(Network::new(vec![zero_port], too_many_indexes.clone()).is_err());
        prop_assert!(Network::new(vec![unspec_ip], too_many_indexes).is_err());
    }

    #[test]
    fn prop_world_infohash_deterministic_and_distinct_for_distinct_ids(
        a in "[a-z0-9._-]{1,32}",
        b in "[a-z0-9._-]{1,32}",
    ) {
        prop_assert_eq!(world_infohash(&a), world_infohash(&a));
        if a != b {
            prop_assert_ne!(world_infohash(&a), world_infohash(&b));
        }
    }

    #[test]
    fn prop_announcer_register_unregister_and_private_refusal_clears_stale(
        world_id in "[a-z0-9._-]{1,24}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());

        prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
        prop_assert_eq!(announcer.register(&world_id, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes().len(), 1);
        prop_assert_eq!(announcer.announced_infohashes()[0], world_infohash(&world_id));

        // Marking the same world private refuses AND removes the stale registration.
        prop_assert_eq!(
            announcer.register(&world_id, false),
            Err(RegisterRefusal::PrivateWorld(world_id.clone()))
        );
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);

        // Unregistering an absent world returns false; registering then unregistering returns true then false.
        prop_assert!(!announcer.unregister(&world_id));
        prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
        prop_assert!(announcer.unregister(&world_id));
        prop_assert!(!announcer.unregister(&world_id));
    }

    #[test]
    fn prop_announcer_sync_reconciles_server_endpoint_and_off_policies(
        served in arb_world_set(),
        endpoint_set in arb_world_set(),
        public_set in arb_world_set(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());

        // 1. DhtPolicy::Server announces exactly served ∩ public_set.
        let rep1 = announcer.sync(&DhtPolicy::Server, &served, |w| public_set.contains(w));
        let expected_server: BTreeSet<String> = served.intersection(&public_set).cloned().collect();
        let expected_refused: Vec<(String, RegisterRefusal)> = served
            .difference(&public_set)
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();
        let actual_announced: BTreeSet<String> = announcer
            .announced_worlds()
            .map(ToOwned::to_owned)
            .collect();
        prop_assert_eq!(&actual_announced, &expected_server);
        prop_assert_eq!(announcer.announced_infohashes().len(), expected_server.len());
        prop_assert_eq!(rep1.added, expected_server.iter().cloned().collect::<Vec<_>>());
        prop_assert!(rep1.removed.is_empty());
        prop_assert_eq!(rep1.refused, expected_refused);

        // 2. Repeating the same Server sync pass is idempotent on added/removed.
        let rep2 = announcer.sync(&DhtPolicy::Server, &served, |w| public_set.contains(w));
        prop_assert!(rep2.added.is_empty());
        prop_assert!(rep2.removed.is_empty());

        // 3. DhtPolicy::Endpoint announces exactly endpoint_set ∩ public_set regardless of served.
        let rep3 = announcer.sync(
            &DhtPolicy::Endpoint(endpoint_set.clone()),
            &BTreeSet::new(),
            |w| public_set.contains(w),
        );
        let expected_ep: BTreeSet<String> =
            endpoint_set.intersection(&public_set).cloned().collect();
        let actual_ep: BTreeSet<String> = announcer
            .announced_worlds()
            .map(ToOwned::to_owned)
            .collect();
        prop_assert_eq!(&actual_ep, &expected_ep);
        prop_assert_eq!(announcer.announced_infohashes().len(), expected_ep.len());
        let expected_removed: Vec<String> = expected_server
            .difference(&expected_ep)
            .cloned()
            .collect();
        prop_assert_eq!(rep3.removed, expected_removed);

        // 4. DhtPolicy::Off clears every announced world and refuses nothing.
        let rep4 = announcer.sync(&DhtPolicy::Off, &served, |w| public_set.contains(w));
        prop_assert!(rep4.added.is_empty());
        prop_assert!(rep4.refused.is_empty());
        prop_assert_eq!(rep4.removed, expected_ep.iter().cloned().collect::<Vec<_>>());
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
    }

    #[test]
    fn prop_announcer_sync_world_turning_private_is_removed_and_refused(
        served in prop::collection::btree_set(arb_world_name(), 1..=8),
        turned_private in prop::collection::btree_set(arb_world_name(), 1..=4),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());
        let _ = announcer.sync(&DhtPolicy::Server, &served, |_| true);
        prop_assert_eq!(announcer.announced_worlds().count(), served.len());

        let rep = announcer.sync(&DhtPolicy::Server, &served, |w| !turned_private.contains(w));
        let flipped: Vec<String> = served.intersection(&turned_private).cloned().collect();
        let expected_refused: Vec<(String, RegisterRefusal)> = flipped
            .iter()
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();
        prop_assert!(rep.added.is_empty());
        prop_assert_eq!(rep.removed, flipped);
        prop_assert_eq!(rep.refused, expected_refused);
        prop_assert_eq!(
            announcer.announced_worlds().count(),
            served.difference(&turned_private).count()
        );
    }
}

#[test]
fn world_infohash_domain_is_versioned_and_refusal_displays_world_name() {
    assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    let refusal = RegisterRefusal::PrivateWorld("secret-world".to_owned());
    assert!(refusal.to_string().contains("secret-world"));
}

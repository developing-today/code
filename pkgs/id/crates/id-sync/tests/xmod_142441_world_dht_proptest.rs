//! Cross-module property tests for `id_sync::world_dht` x `id_sync::dht`
//! (run 20261226-142441, Refs #18519, Refs #2263, Refs #2260).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Exercises:
//! - `Network::new` seed/index pairing, 16-entry cap, and nonzero IP/port checks
//! - `world_infohash` determinism and collision isolation under `WORLD_INFOHASH_DOMAIN`
//! - `WorldAnnouncer::register` private-world refusal and stale-registration eviction
//! - `WorldAnnouncer::sync` exact oracle across `DhtPolicy::{{Off, Server, Endpoint}}`
//! - `WorldAnnouncer::sync` idempotence on repeated identical passes
//! - Public-to-private transition reporting (both `removed` and `refused`)

#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
struct MemSink(RefCell<HashSet<Id>>);

impl AnnounceSink for MemSink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.0.borrow_mut().insert(infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.0.borrow_mut().remove(infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.0.borrow().iter().copied().collect()
    }
}

fn valid_addr_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (
        1_u8..=223_u8,
        any::<u8>(),
        any::<u8>(),
        1_u8..=254_u8,
        1_u16..=u16::MAX,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "alpha".to_owned(),
        "bravo".to_owned(),
        "charlie".to_owned(),
        "delta".to_owned(),
        "echo".to_owned(),
        "foxtrot".to_owned(),
        "golf".to_owned(),
        "hotel".to_owned(),
    ])
}

fn world_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(world_name_strategy(), 0..=8)
}

fn policy_strategy() -> impl Strategy<Value = DhtPolicy> {
    prop_oneof![
        Just(DhtPolicy::Off),
        Just(DhtPolicy::Server),
        world_set_strategy().prop_map(DhtPolicy::Endpoint),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_network_new_enforces_seed_index_pairing_and_16_limit(
        seeds in prop::collection::vec(valid_addr_strategy(), 0..=20),
        indexes in prop::collection::vec(valid_addr_strategy(), 0..=20),
    ) {
        let should_succeed = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16;
        let res = Network::new(seeds, indexes);
        prop_assert_eq!(res.is_ok(), should_succeed);
    }

    #[test]
    fn prop_network_new_rejects_zero_port_and_unspecified_ip(
        valid in valid_addr_strategy(),
        zero_port_in_seed in any::<bool>(),
        port in 1_u16..=u16::MAX,
    ) {
        let zero_port = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);

        if zero_port_in_seed {
            prop_assert!(Network::new(vec![zero_port], vec![valid]).is_err());
            prop_assert!(Network::new(vec![unspec_ip], vec![valid]).is_err());
        } else {
            prop_assert!(Network::new(vec![], vec![zero_port]).is_err());
            prop_assert!(Network::new(vec![], vec![unspec_ip]).is_err());
        }
    }

    #[test]
    fn prop_world_infohash_deterministic_and_distinct_for_distinct_worlds(
        a in "[a-z0-9._:/-]{0,48}",
        b in "[a-z0-9._:/-]{0,48}",
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha1 = world_infohash(&a);
        let ha2 = world_infohash(&a);
        prop_assert_eq!(ha1, ha2);
        if a != b {
            prop_assert_ne!(ha1, world_infohash(&b));
        }
    }

    #[test]
    fn prop_announcer_register_private_refuses_and_evicts_stale_registration(
        world in "[a-z0-9._-]{1,32}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());

        let first = announcer.register(&world, false);
        prop_assert_eq!(first, Err(RegisterRefusal::PrivateWorld(world.clone())));
        prop_assert!(announcer.announced_infohashes().is_empty());

        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes().len(), 1);

        let flip = announcer.register(&world, false);
        prop_assert_eq!(flip, Err(RegisterRefusal::PrivateWorld(world)));
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
    }

    #[test]
    fn prop_announcer_sync_exact_oracle_across_all_dht_policies(
        policy in policy_strategy(),
        served in world_set_strategy(),
        public_set in world_set_strategy(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());
        let report = announcer.sync(&policy, &served, |w| public_set.contains(w));

        let opted_in: BTreeSet<String> = match &policy {
            DhtPolicy::Off => BTreeSet::new(),
            DhtPolicy::Server => served.clone(),
            DhtPolicy::Endpoint(worlds) => worlds.clone(),
        };
        let expected_announced: Vec<String> = opted_in
            .iter()
            .filter(|w| public_set.contains(*w))
            .cloned()
            .collect();
        let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
            .iter()
            .filter(|w| !public_set.contains(*w))
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();

        let actual_announced: Vec<String> = announcer
            .announced_worlds()
            .map(str::to_owned)
            .collect();
        prop_assert_eq!(&actual_announced, &expected_announced);
        prop_assert_eq!(&report.added, &expected_announced);
        prop_assert!(report.removed.is_empty());
        prop_assert_eq!(&report.refused, &expected_refused);

        let expected_hashes: HashSet<Id> = expected_announced
            .iter()
            .map(|w| world_infohash(w))
            .collect();
        let actual_hashes: HashSet<Id> = announcer.announced_infohashes().into_iter().collect();
        prop_assert_eq!(actual_hashes, expected_hashes);

        // Second identical sync pass is idempotent on announced set (zero adds/removes).
        let second = announcer.sync(&policy, &served, |w| public_set.contains(w));
        prop_assert!(second.added.is_empty());
        prop_assert!(second.removed.is_empty());
        prop_assert_eq!(&second.refused, &expected_refused);
    }

    #[test]
    fn prop_announcer_sync_public_to_private_transition_evicts_and_refuses(
        worlds in prop::collection::btree_set(world_name_strategy(), 1..=8),
        make_private_mask in any::<u8>(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemSink::default());
        let policy = DhtPolicy::Endpoint(worlds.clone());

        let initial = announcer.sync(&policy, &worlds, |_| true);
        prop_assert_eq!(initial.added.len(), worlds.len());
        prop_assert!(initial.refused.is_empty());

        let mut staying_public = BTreeSet::new();
        let mut turned_private = Vec::new();
        for (idx, w) in worlds.iter().enumerate() {
            if ((make_private_mask >> (idx % 8)) & 1) == 1 {
                turned_private.push(w.clone());
            } else {
                staying_public.insert(w.clone());
            }
        }

        let transition = announcer.sync(&policy, &worlds, |w| staying_public.contains(w));
        prop_assert!(transition.added.is_empty());
        prop_assert_eq!(&transition.removed, &turned_private);
        let expected_refused: Vec<(String, RegisterRefusal)> = turned_private
            .iter()
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();
        prop_assert_eq!(&transition.refused, &expected_refused);

        let remaining: BTreeSet<String> = announcer
            .announced_worlds()
            .map(str::to_owned)
            .collect();
        prop_assert_eq!(remaining, staying_public);
    }
}

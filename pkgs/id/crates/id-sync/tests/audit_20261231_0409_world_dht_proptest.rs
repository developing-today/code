#![cfg(feature = "dht")]
//! Property-based tests for `id_sync::world_dht` (`world_infohash`, `Network::new`,
//! and `WorldAnnouncer` registration, private-world refusal, and `sync` reconciliation).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Default)]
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

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn valid_socket_v4_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (
        1u8..=254u8,
        any::<u8>(),
        any::<u8>(),
        1u8..=254u8,
        1u16..=u16::MAX,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

proptest! {
    #[test]
    fn world_infohash_is_deterministic_and_distinct(
        a in world_name_strategy(),
        b in world_name_strategy(),
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        prop_assert_eq!(world_infohash(&a), world_infohash(&a));
        if a != b {
            prop_assert_ne!(world_infohash(&a), world_infohash(&b));
        }
    }

    #[test]
    fn network_new_enforces_seed_index_and_address_bounds(
        seeds in prop::collection::vec(valid_socket_v4_strategy(), 0..=16),
        indexes in prop::collection::vec(valid_socket_v4_strategy(), 1..=16),
        extra_addr in valid_socket_v4_strategy(),
    ) {
        // Default empty seeds and indexes are accepted.
        prop_assert!(Network::new(Vec::new(), Vec::new()).is_ok());

        // Valid seeds (0..=16) paired with non-empty valid indexes (1..=16) are accepted.
        prop_assert!(Network::new(seeds.clone(), indexes.clone()).is_ok());

        // Non-empty seeds with empty indexes are rejected.
        if !seeds.is_empty() {
            prop_assert!(Network::new(seeds.clone(), Vec::new()).is_err());
        }

        // Over-limit index list (>16) is rejected.
        let mut over_indexes = vec![extra_addr; 17];
        prop_assert!(Network::new(Vec::new(), over_indexes.clone()).is_err());

        // Over-limit seed list (>16) is rejected even with valid indexes.
        let over_seeds = vec![extra_addr; 17];
        prop_assert!(Network::new(over_seeds, indexes.clone()).is_err());

        // Port 0 and unspecified IPv4 addresses are rejected.
        let zero_port = SocketAddrV4::new(*extra_addr.ip(), 0);
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());

        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, extra_addr.port());
        prop_assert!(Network::new(Vec::new(), vec![unspec_ip]).is_err());

        over_indexes.truncate(1);
        prop_assert!(Network::new(vec![zero_port], over_indexes).is_err());
    }

    #[test]
    fn announcer_register_unregister_and_private_transition(
        world in world_name_strategy(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());

        // First public registration inserts; second is idempotent.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(
            announcer.announced_worlds().collect::<Vec<_>>(),
            vec![world.as_str()]
        );
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Turning private refuses and removes the prior announcement from the sink.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());

        // Subsequent unregister is a no-op returning false.
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn announcer_sync_matches_opted_in_public_oracle(
        served in prop::collection::btree_set(world_name_strategy(), 0..=8),
        endpoint_worlds in prop::collection::btree_set(world_name_strategy(), 0..=8),
        public_worlds in prop::collection::btree_set(world_name_strategy(), 0..=8),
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
        let expected_public: BTreeSet<String> = opted_in
            .iter()
            .filter(|w| public_worlds.contains(*w))
            .cloned()
            .collect();
        let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
            .iter()
            .filter(|w| !public_worlds.contains(*w))
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();

        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let first = announcer.sync(&policy, &served, |w| public_worlds.contains(w));

        let expected_vec: Vec<String> = expected_public.iter().cloned().collect();
        prop_assert_eq!(first.added, expected_vec.clone());
        prop_assert!(first.removed.is_empty());
        prop_assert_eq!(first.refused, expected_refused.clone());

        let announced: Vec<String> = announcer.announced_worlds().map(str::to_owned).collect();
        prop_assert_eq!(announced, expected_vec.clone());

        let mut expected_hashes: Vec<Id> = expected_public.iter().map(|w| world_infohash(w)).collect();
        expected_hashes.sort();
        prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);

        // Second identical pass is idempotent on announced state.
        let second = announcer.sync(&policy, &served, |w| public_worlds.contains(w));
        prop_assert!(second.added.is_empty());
        prop_assert!(second.removed.is_empty());
        prop_assert_eq!(second.refused, expected_refused);

        // Switching policy to Off removes every announced world.
        let off = announcer.sync(&DhtPolicy::Off, &served, |w| public_worlds.contains(w));
        prop_assert!(off.added.is_empty());
        prop_assert_eq!(off.removed, expected_vec);
        prop_assert!(off.refused.is_empty());
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());
    }
}

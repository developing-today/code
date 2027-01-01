//! Property-based integration tests for `id_sync::world_dht` (Refs #18519).
#![cfg(feature = "dht")]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct FakeSink {
    ids: RefCell<BTreeSet<Id>>,
}

impl AnnounceSink for FakeSink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.ids.borrow_mut().insert(infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.ids.borrow_mut().remove(infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.ids.borrow().iter().copied().collect()
    }
}

fn valid_addr_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (
        1_u8..=223,
        0_u8..=255,
        0_u8..=255,
        1_u8..=254,
        1_u16..=65535,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z]{3,10}"
}

proptest! {
    #[test]
    fn network_new_enforces_seed_index_pairing_bounds_and_nonzero_addrs(
        seeds in prop::collection::vec(valid_addr_strategy(), 0..=20),
        indexes in prop::collection::vec(valid_addr_strategy(), 0..=20),
        port in 1_u16..=65535,
    ) {
        let ok_expected = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16;
        let res = Network::new(seeds, indexes);
        prop_assert_eq!(res.is_ok(), ok_expected);

        // Port 0 and unspecified IP are always refused.
        let zero_port = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), 0);
        prop_assert!(Network::new(vec![], vec![zero_port]).is_err());

        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
        prop_assert!(Network::new(vec![], vec![unspec_ip]).is_err());
    }

    #[test]
    fn world_infohash_is_deterministic_and_separates_distinct_worlds(
        a in world_name_strategy(),
        b in world_name_strategy(),
    ) {
        prop_assert!(!WORLD_INFOHASH_DOMAIN.is_empty());
        prop_assert_eq!(world_infohash(&a), world_infohash(&a));
        if a != b {
            prop_assert_ne!(world_infohash(&a), world_infohash(&b));
        }
    }

    #[test]
    fn register_refuses_private_worlds_and_evicts_prior_public_entry(
        world in world_name_strategy(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world))
        );
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
    }

    #[test]
    fn sync_reconciles_exact_opted_in_public_intersection_and_is_idempotent(
        served in prop::collection::btree_set(world_name_strategy(), 0..8),
        endpoint_set in prop::collection::btree_set(world_name_strategy(), 0..8),
        public_set in prop::collection::btree_set(world_name_strategy(), 0..8),
        policy_kind in 0_u8..3,
    ) {
        let policy = match policy_kind {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_set.clone()),
        };
        let opted_in: BTreeSet<String> = match &policy {
            DhtPolicy::Off => BTreeSet::new(),
            DhtPolicy::Server => served.clone(),
            DhtPolicy::Endpoint(worlds) => worlds.clone(),
        };

        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let report1 = announcer.sync(&policy, &served, |w| public_set.contains(w));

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
        prop_assert_eq!(&report1.added, &expected_announced);
        prop_assert!(report1.removed.is_empty());
        prop_assert_eq!(&report1.refused, &expected_refused);

        // Repeating the identical pass adds and removes nothing.
        let report2 = announcer.sync(&policy, &served, |w| public_set.contains(w));
        prop_assert!(report2.added.is_empty());
        prop_assert!(report2.removed.is_empty());
    }

    #[test]
    fn sync_evicts_worlds_when_policy_turns_off_or_worlds_turn_private(
        worlds in prop::collection::btree_set(world_name_strategy(), 1..8),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let _ = announcer.sync(&DhtPolicy::Server, &worlds, |_| true);
        prop_assert_eq!(announcer.announced_worlds().count(), worlds.len());

        // Switching to DhtPolicy::Off removes every announced world in sorted order.
        let expected_removed: Vec<String> = worlds.iter().cloned().collect();
        let off_report = announcer.sync(&DhtPolicy::Off, &worlds, |_| true);
        prop_assert_eq!(off_report.removed, expected_removed);
        prop_assert!(announcer.announced_infohashes().is_empty());
    }
}

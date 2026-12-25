//! Property-based tests for `id_sync::world_dht` (`--features dht`).
//!
//! Complementary to `xmod_000728_world_dht_proptest`: covers `Network::new`
//! seed/index count, non-zero port, and non-unspecified IPv4 validation
//! boundaries; `SyncReport` sorted-order and exact set-delta invariants across
//! multi-step policy transitions; `WorldAnnouncer::unregister` subset removal
//! and `RegisterRefusal` formatting; and arbitrary UTF-8 `world_infohash`
//! determinism and distinctness.

#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct RecordingSink {
    ids: RefCell<BTreeSet<Id>>,
}

impl AnnounceSink for RecordingSink {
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

fn world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}".prop_map(String::from)
}

fn any_socket_addr_v4() -> impl Strategy<Value = SocketAddrV4> {
    let ip = prop_oneof![
        1 => Just(Ipv4Addr::UNSPECIFIED),
        4 => any::<[u8; 4]>().prop_map(Ipv4Addr::from),
    ];
    let port = prop_oneof![
        1 => Just(0u16),
        4 => 1u16..=u16::MAX,
    ];
    (ip, port).prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

fn valid_socket_addr_v4() -> impl Strategy<Value = SocketAddrV4> {
    (
        any::<[u8; 4]>()
            .prop_map(Ipv4Addr::from)
            .prop_filter("non-unspecified IPv4", |ip| !ip.is_unspecified()),
        1u16..=u16::MAX,
    )
        .prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

proptest! {
    #[test]
    fn network_new_enforces_exact_seed_index_count_and_addr_contract(
        seeds in prop::collection::vec(any_socket_addr_v4(), 0..=20),
        indexes in prop::collection::vec(any_socket_addr_v4(), 0..=20),
    ) {
        let should_succeed = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16
            && seeds
                .iter()
                .chain(&indexes)
                .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified());

        let result = Network::new(seeds, indexes);
        prop_assert_eq!(result.is_ok(), should_succeed);
    }

    #[test]
    fn network_new_rejects_explicit_seeds_without_indexes_and_oversized_lists(
        seeds_ok in prop::collection::vec(valid_socket_addr_v4(), 1..=16),
        indexes_ok in prop::collection::vec(valid_socket_addr_v4(), 1..=16),
        extra_seed in valid_socket_addr_v4(),
    ) {
        // Public defaults (both empty) always succeed.
        prop_assert!(Network::new(Vec::new(), Vec::new()).is_ok());

        // Non-empty seeds with empty indexes always fail.
        prop_assert!(Network::new(seeds_ok.clone(), Vec::new()).is_err());

        // Valid non-empty seeds + indexes up to 16 always succeed.
        prop_assert!(Network::new(seeds_ok, indexes_ok.clone()).is_ok());

        // 17 valid indexes always fail even with empty seeds.
        let mut oversized = vec![extra_seed; 17];
        oversized[0] = indexes_ok[0];
        prop_assert!(Network::new(Vec::new(), oversized).is_err());
    }

    #[test]
    fn sync_report_deltas_are_sorted_disjoint_and_match_exact_set_differences(
        served_1 in prop::collection::btree_set(world_name(), 0..=10),
        served_2 in prop::collection::btree_set(world_name(), 0..=10),
        endpoint_1 in prop::collection::btree_set(world_name(), 0..=10),
        endpoint_2 in prop::collection::btree_set(world_name(), 0..=10),
        public_1 in prop::collection::btree_set(world_name(), 0..=10),
        public_2 in prop::collection::btree_set(world_name(), 0..=10),
        kind_1 in 0u8..=2,
        kind_2 in 0u8..=2,
    ) {
        let p1 = match kind_1 {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_1),
        };
        let p2 = match kind_2 {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_2),
        };

        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        let r1 = announcer.sync(&p1, &served_1, |w| public_1.contains(w));
        prop_assert!(r1.removed.is_empty());
        prop_assert!(r1.added.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(r1.refused.windows(2).all(|w| w[0].0 < w[1].0));

        let after_1: BTreeSet<String> = announcer.announced_worlds().map(str::to_owned).collect();
        let added_1: BTreeSet<String> = r1.added.iter().cloned().collect();
        prop_assert_eq!(&added_1, &after_1);

        let r2 = announcer.sync(&p2, &served_2, |w| public_2.contains(w));
        prop_assert!(r2.added.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(r2.removed.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(r2.refused.windows(2).all(|w| w[0].0 < w[1].0));

        let after_2: BTreeSet<String> = announcer.announced_worlds().map(str::to_owned).collect();
        let expected_added: BTreeSet<String> = after_2.difference(&after_1).cloned().collect();
        let expected_removed: BTreeSet<String> = after_1.difference(&after_2).cloned().collect();
        let actual_added: BTreeSet<String> = r2.added.iter().cloned().collect();
        let actual_removed: BTreeSet<String> = r2.removed.iter().cloned().collect();

        prop_assert_eq!(&actual_added, &expected_added);
        prop_assert_eq!(&actual_removed, &expected_removed);
        prop_assert!(actual_added.is_disjoint(&actual_removed));

        for (w, refusal) in &r2.refused {
            prop_assert!(!actual_added.contains(w));
            prop_assert_eq!(refusal, &RegisterRefusal::PrivateWorld(w.clone()));
            prop_assert!(refusal.to_string().contains(w));
        }
    }

    #[test]
    fn unregister_subset_preserves_remaining_worlds_and_is_idempotent(
        initial in prop::collection::btree_set(world_name(), 0..=12),
        to_remove in prop::collection::btree_set(world_name(), 0..=12),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());
        for w in &initial {
            prop_assert_eq!(announcer.register(w, true), Ok(true));
        }

        for w in &to_remove {
            let was_present = initial.contains(w);
            prop_assert_eq!(announcer.unregister(w), was_present);
            prop_assert!(!announcer.unregister(w));
        }

        let remaining: BTreeSet<String> = initial.difference(&to_remove).cloned().collect();
        let actual_worlds: BTreeSet<String> = announcer.announced_worlds().map(str::to_owned).collect();
        prop_assert_eq!(&actual_worlds, &remaining);

        let expected_hashes: BTreeSet<Id> = remaining.iter().map(|w| world_infohash(w)).collect();
        let sink_hashes: BTreeSet<Id> = announcer.sink().infohashes().into_iter().collect();
        prop_assert_eq!(sink_hashes, expected_hashes);
    }

    #[test]
    fn world_infohash_handles_arbitrary_utf8_deterministically(
        a in any::<String>(),
        b in any::<String>(),
    ) {
        let ha = world_infohash(&a);
        let hb = world_infohash(&b);
        prop_assert_eq!(ha, world_infohash(&a));
        if a != b {
            prop_assert_ne!(ha, hb);
        }
    }
}

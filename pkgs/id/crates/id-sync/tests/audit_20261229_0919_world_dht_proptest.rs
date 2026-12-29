#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for [`id_sync::world_dht`] (Crate Audit 1A,
//! Run 0919, Refs #4406, #25105).
//!
//! Verifies:
//! - Deterministic domain-separated infohash derivation (`world_infohash`).
//! - `Network::new` input validation (index requirement when seeds are given,
//!   nonzero ports, non-unspecified IPv4 addresses, and the 16-entry cap).
//! - `WorldAnnouncer::register` / `unregister` privacy enforcement, idempotence,
//!   and stale-registration eviction when a world becomes private.
//! - `WorldAnnouncer::sync` exact-oracle reconciliation across `DhtPolicy::Off`,
//!   `DhtPolicy::Server`, and `DhtPolicy::Endpoint` under arbitrary visibility
//!   and membership transitions.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, SyncReport, WORLD_INFOHASH_DOMAIN, WorldAnnouncer,
    world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct FakeSink {
    announced: RefCell<BTreeSet<Id>>,
}

impl AnnounceSink for FakeSink {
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

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9][a-z0-9._-]{0,20}").expect("valid regex")
}

fn valid_socket_v4() -> impl Strategy<Value = SocketAddrV4> {
    (
        1u8..=254u8,
        any::<u8>(),
        any::<u8>(),
        1u8..=254u8,
        1u16..=u16::MAX,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

#[derive(Clone, Debug)]
enum PolicySpec {
    Off,
    Server,
    Endpoint(BTreeSet<String>),
}

impl PolicySpec {
    fn to_policy(&self) -> DhtPolicy {
        match self {
            Self::Off => DhtPolicy::Off,
            Self::Server => DhtPolicy::Server,
            Self::Endpoint(set) => DhtPolicy::Endpoint(set.clone()),
        }
    }
}

fn policy_spec_strategy() -> impl Strategy<Value = PolicySpec> {
    let universe = prop::collection::btree_set(
        prop::sample::select(vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "gamma".to_owned(),
            "delta".to_owned(),
            "epsilon".to_owned(),
            "zeta".to_owned(),
        ]),
        0..=6,
    );
    prop_oneof![
        Just(PolicySpec::Off),
        Just(PolicySpec::Server),
        universe.prop_map(PolicySpec::Endpoint),
    ]
}

fn world_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "gamma".to_owned(),
            "delta".to_owned(),
            "epsilon".to_owned(),
            "zeta".to_owned(),
        ]),
        0..=6,
    )
}

proptest! {
    #[test]
    fn world_infohash_is_deterministic_and_separates_distinct_worlds(
        a in world_name_strategy(),
        b in world_name_strategy(),
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let hash_a_first = world_infohash(&a);
        let hash_a_second = world_infohash(&a);
        prop_assert_eq!(hash_a_first, hash_a_second);
        if a != b {
            prop_assert_ne!(hash_a_first, world_infohash(&b));
        }
    }

    #[test]
    fn network_new_accepts_valid_lists_and_rejects_boundary_violations(
        seeds in prop::collection::vec(valid_socket_v4(), 0..=16),
        indexes in prop::collection::vec(valid_socket_v4(), 0..=16),
        bad_port_ip in (1u8..=254u8, any::<u8>(), any::<u8>(), 1u8..=254u8),
        good_port in 1u16..=u16::MAX,
    ) {
        // Explicit seeds without any address index must fail.
        if !seeds.is_empty() && indexes.is_empty() {
            prop_assert!(Network::new(seeds.clone(), Vec::new()).is_err());
        } else {
            prop_assert!(Network::new(seeds.clone(), indexes.clone()).is_ok());
        }

        // Port 0 in indexes must fail.
        let zero_port = SocketAddrV4::new(
            Ipv4Addr::new(bad_port_ip.0, bad_port_ip.1, bad_port_ip.2, bad_port_ip.3),
            0,
        );
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());

        // Unspecified IPv4 (0.0.0.0) in indexes or seeds must fail.
        let unspecified = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, good_port);
        prop_assert!(Network::new(Vec::new(), vec![unspecified]).is_err());
        prop_assert!(Network::new(vec![unspecified], vec![SocketAddrV4::new(Ipv4Addr::LOCALHOST, good_port)]).is_err());

        // Exceeding the 16-address bound must fail.
        let over_limit = vec![SocketAddrV4::new(Ipv4Addr::LOCALHOST, good_port); 17];
        prop_assert!(Network::new(Vec::new(), over_limit.clone()).is_err());
        prop_assert!(Network::new(over_limit, vec![SocketAddrV4::new(Ipv4Addr::LOCALHOST, good_port)]).is_err());
    }

    #[test]
    fn register_refuses_private_worlds_and_evicts_stale_announcements(
        world in world_name_strategy(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());

        // Private world is refused before reaching the sink.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());

        // Public registration succeeds once, then is idempotent.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(
            announcer.announced_worlds().collect::<Vec<_>>(),
            vec![world.as_str()]
        );
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Turning private via register refuses AND clears the stale announcement.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn sync_reconciles_to_exact_opted_in_public_oracle_across_transitions(
        steps in prop::collection::vec(
            (policy_spec_strategy(), world_subset_strategy(), world_subset_strategy()),
            1..=8
        ),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let mut prev_announced: BTreeSet<String> = BTreeSet::new();

        for (policy_spec, served, public_set) in steps {
            let policy = policy_spec.to_policy();
            let opted_in: BTreeSet<String> = match &policy {
                DhtPolicy::Off => BTreeSet::new(),
                DhtPolicy::Server => served.clone(),
                DhtPolicy::Endpoint(worlds) => worlds.clone(),
            };
            let expected_announced: BTreeSet<String> = opted_in
                .iter()
                .filter(|w| public_set.contains(*w))
                .cloned()
                .collect();
            let expected_added: Vec<String> = expected_announced
                .difference(&prev_announced)
                .cloned()
                .collect();
            let expected_removed: Vec<String> = prev_announced
                .difference(&expected_announced)
                .cloned()
                .collect();
            let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
                .iter()
                .filter(|w| !public_set.contains(*w))
                .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
                .collect();

            let report = announcer.sync(&policy, &served, |w| public_set.contains(w));
            prop_assert_eq!(
                report,
                SyncReport {
                    added: expected_added,
                    removed: expected_removed,
                    refused: expected_refused.clone(),
                }
            );

            let actual_worlds: Vec<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected_worlds_vec: Vec<String> = expected_announced.iter().cloned().collect();
            prop_assert_eq!(actual_worlds, expected_worlds_vec);

            let actual_hashes: BTreeSet<Id> = announcer.announced_infohashes().into_iter().collect();
            let expected_hashes: BTreeSet<Id> = expected_announced
                .iter()
                .map(|w| world_infohash(w))
                .collect();
            prop_assert_eq!(actual_hashes, expected_hashes);

            // Re-running sync with unchanged inputs is idempotent for added/removed.
            let repeat = announcer.sync(&policy, &served, |w| public_set.contains(w));
            prop_assert!(repeat.added.is_empty());
            prop_assert!(repeat.removed.is_empty());
            prop_assert_eq!(repeat.refused, expected_refused);

            prev_announced = expected_announced;
        }
    }
}

#![cfg(feature = "dht")]

//! Property-based tests for `id_sync::world_dht` (Run 220 audit).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Covers:
//! - `world_infohash` determinism, pinned KAT vectors, domain-constant stability,
//!   and collision resistance across arbitrary UTF-8 world identifiers.
//! - `Network::new` validation invariants: 16-entry caps on seeds and indexes,
//!   seed-requires-index pairing, port-zero rejection, and unspecified IPv4
//!   (`0.0.0.0`) rejection.
//! - `WorldAnnouncer::register` / `unregister` private-world refusal, stale
//!   eviction on privacy downgrade, and sink-state bijection.
//! - `WorldAnnouncer::sync` policy-transition invariants across `DhtPolicy::Off`,
//!   `DhtPolicy::Server`, and `DhtPolicy::Endpoint`, including idempotence and
//!   full teardown on `DhtPolicy::Off`.
//!
//! Refs #18519, #2260, #2263, #4406.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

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
        let mut out: Vec<Id> = self.hashes.borrow().iter().copied().collect();
        out.sort();
        out
    }
}

fn valid_socket_v4() -> impl Strategy<Value = SocketAddrV4> {
    (
        (1u8..=255u8, any::<u8>(), any::<u8>(), any::<u8>()),
        1u16..=u16::MAX,
    )
        .prop_map(|((a, b, c, d), port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

#[derive(Debug, Clone)]
enum PolicyChoice {
    Off,
    Server,
    Endpoint(BTreeSet<String>),
}

impl PolicyChoice {
    fn into_policy(self) -> DhtPolicy {
        match self {
            Self::Off => DhtPolicy::Off,
            Self::Server => DhtPolicy::Server,
            Self::Endpoint(worlds) => DhtPolicy::Endpoint(worlds),
        }
    }
}

fn policy_choice_strategy() -> impl Strategy<Value = PolicyChoice> {
    prop_oneof![
        Just(PolicyChoice::Off),
        Just(PolicyChoice::Server),
        prop::collection::btree_set(world_name_strategy(), 0..=8).prop_map(PolicyChoice::Endpoint),
    ]
}

#[test]
fn world_infohash_domain_and_pinned_kats() {
    assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    let expected_a: [u8; 20] = [
        0x7b, 0x27, 0xf8, 0x04, 0xb8, 0x34, 0xeb, 0xfe, 0x2d, 0xc2, 0x2f, 0x07, 0x01, 0x8d, 0x39,
        0x7d, 0xea, 0xf2, 0x93, 0x66,
    ];
    let expected_b: [u8; 20] = [
        0x4b, 0x30, 0x13, 0xf7, 0x33, 0xb4, 0x0e, 0xbc, 0x2c, 0xa1, 0x6b, 0xaf, 0xa4, 0xc5, 0x6e,
        0x83, 0xe4, 0xea, 0xe1, 0x3f,
    ];
    assert_eq!(world_infohash("world-a").as_bytes(), &expected_a);
    assert_eq!(world_infohash("world-b").as_bytes(), &expected_b);
}

proptest! {
    #[test]
    fn world_infohash_deterministic_and_distinct(
        a in ".*",
        b in ".*",
    ) {
        let ha1 = world_infohash(&a);
        let ha2 = world_infohash(&a);
        prop_assert_eq!(ha1, ha2);
        if a != b {
            prop_assert_ne!(ha1, world_infohash(&b));
        }
    }

    #[test]
    fn network_new_accepts_valid_bounded_configs(
        seeds in prop::collection::vec(valid_socket_v4(), 0..=16),
        indexes in prop::collection::vec(valid_socket_v4(), 0..=16),
    ) {
        let expect_ok = seeds.is_empty() || !indexes.is_empty();
        let res = Network::new(seeds, indexes);
        prop_assert_eq!(res.is_ok(), expect_ok);
    }

    #[test]
    fn network_new_rejects_oversized_seed_or_index_lists(
        extra in 1usize..=8,
        seed_overflow in any::<bool>(),
        base in valid_socket_v4(),
    ) {
        if seed_overflow {
            let seeds = vec![base; 16 + extra];
            let indexes = vec![base];
            prop_assert!(Network::new(seeds, indexes).is_err());
        } else {
            let seeds = vec![base];
            let indexes = vec![base; 16 + extra];
            prop_assert!(Network::new(seeds, indexes).is_err());
        }
    }

    #[test]
    fn network_new_rejects_port_zero_or_unspecified_ip(
        octets in (1u8..=255u8, any::<u8>(), any::<u8>(), any::<u8>()),
        port in 1u16..=u16::MAX,
        in_seeds in any::<bool>(),
        zero_port in any::<bool>(),
    ) {
        let good = SocketAddrV4::new(Ipv4Addr::new(octets.0, octets.1, octets.2, octets.3), port);
        let bad = if zero_port {
            SocketAddrV4::new(Ipv4Addr::new(octets.0, octets.1, octets.2, octets.3), 0)
        } else {
            SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)
        };
        let res = if in_seeds {
            Network::new(vec![bad], vec![good])
        } else {
            Network::new(vec![], vec![bad])
        };
        prop_assert!(res.is_err());
    }

    #[test]
    fn announcer_register_unregister_private_eviction_and_sink_bijection(
        ops in prop::collection::vec((world_name_strategy(), 0u8..3u8), 1..=40),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for (world, kind) in ops {
            match kind {
                0 => {
                    let expected_new = model.insert(world.clone());
                    let actual = announcer.register(&world, true);
                    prop_assert_eq!(actual, Ok(expected_new));
                }
                1 => {
                    model.remove(&world);
                    let actual = announcer.register(&world, false);
                    prop_assert_eq!(actual, Err(RegisterRefusal::PrivateWorld(world.clone())));
                }
                _ => {
                    let expected_removed = model.remove(&world);
                    let actual = announcer.unregister(&world);
                    prop_assert_eq!(actual, expected_removed);
                }
            }

            let announced: BTreeSet<String> =
                announcer.announced_worlds().map(str::to_owned).collect();
            prop_assert_eq!(&announced, &model);

            let mut expected_hashes: Vec<Id> = model.iter().map(|w| world_infohash(w)).collect();
            expected_hashes.sort();
            expected_hashes.dedup();
            let mut actual_hashes = announcer.announced_infohashes();
            actual_hashes.sort();
            prop_assert_eq!(actual_hashes, expected_hashes);
        }
    }

    #[test]
    fn announcer_sync_policy_transitions_and_idempotence(
        steps in prop::collection::vec(
            (
                policy_choice_strategy(),
                prop::collection::btree_set(world_name_strategy(), 0..=8),
                prop::collection::btree_map(world_name_strategy(), any::<bool>(), 0..=12),
            ),
            1..=12,
        ),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());

        for (choice, served, public_map) in steps {
            let policy = choice.into_policy();
            let is_public = |w: &str| public_map.get(w).copied().unwrap_or(false);

            let target: BTreeSet<String> = match &policy {
                DhtPolicy::Off => BTreeSet::new(),
                DhtPolicy::Server => served.clone(),
                DhtPolicy::Endpoint(opted) => opted.clone(),
            };
            let expected_announced: BTreeSet<String> = target
                .iter()
                .filter(|w| is_public(w))
                .cloned()
                .collect();
            let expected_refused: BTreeSet<String> = target
                .iter()
                .filter(|w| !is_public(w))
                .cloned()
                .collect();

            let report = announcer.sync(&policy, &served, is_public);
            let actual_announced: BTreeSet<String> =
                announcer.announced_worlds().map(str::to_owned).collect();
            prop_assert_eq!(&actual_announced, &expected_announced);

            let refused_worlds: BTreeSet<String> = report
                .refused
                .iter()
                .map(|(w, reason)| {
                    assert_eq!(reason, &RegisterRefusal::PrivateWorld(w.clone()));
                    w.clone()
                })
                .collect();
            prop_assert_eq!(refused_worlds, expected_refused);

            // Second identical sync must be a steady-state no-op for added/removed.
            let repeat = announcer.sync(&policy, &served, is_public);
            prop_assert!(repeat.added.is_empty());
            prop_assert!(repeat.removed.is_empty());
        }

        // Final teardown under DhtPolicy::Off clears all announcements and sink entries.
        let empty_served: BTreeSet<String> = BTreeSet::new();
        let empty_map: BTreeMap<String, bool> = BTreeMap::new();
        let off_report = announcer.sync(&DhtPolicy::Off, &empty_served, |w| {
            empty_map.get(w).copied().unwrap_or(false)
        });
        prop_assert!(off_report.added.is_empty());
        prop_assert!(off_report.refused.is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(announcer.announced_infohashes().is_empty());
    }
}

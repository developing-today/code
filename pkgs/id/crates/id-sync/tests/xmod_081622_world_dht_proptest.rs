#![forbid(unsafe_code)]
#![cfg(feature = "dht")]

//! Cross-module integration property tests for [`id_sync::world_dht`].
//!
//! Supplements the inline single-pass `world_dht` tests with multi-step
//! `register`/`unregister` state-machine transitions (including stale-entry
//! eviction on private refusal), multi-pass `sync` delta invariants across
//! changing policies and visibility sets, `Network::new` exact boundary checks,
//! `RegisterRefusal` formatting, and `world_infohash` determinism (Refs #18519).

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

#[derive(Clone, Debug)]
enum RegOp {
    Register { world: String, public: bool },
    Unregister { world: String },
}

#[derive(Clone, Debug)]
struct SyncStep {
    policy_kind: u8,
    endpoint_worlds: BTreeSet<String>,
    served: BTreeSet<String>,
    public_worlds: BTreeSet<String>,
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "alpha".to_string(),
        "beta".to_string(),
        "gamma".to_string(),
        "delta".to_string(),
        "epsilon".to_string(),
        "zeta".to_string(),
    ])
}

fn reg_op_strategy() -> impl Strategy<Value = RegOp> {
    prop_oneof![
        (world_name_strategy(), any::<bool>())
            .prop_map(|(world, public)| RegOp::Register { world, public }),
        world_name_strategy().prop_map(|world| RegOp::Unregister { world }),
    ]
}

fn world_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(world_name_strategy(), 0..=6)
}

fn sync_step_strategy() -> impl Strategy<Value = SyncStep> {
    (
        0u8..3u8,
        world_set_strategy(),
        world_set_strategy(),
        world_set_strategy(),
    )
        .prop_map(
            |(policy_kind, endpoint_worlds, served, public_worlds)| SyncStep {
                policy_kind,
                endpoint_worlds,
                served,
                public_worlds,
            },
        )
}

fn valid_addr_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (
        1u8..=223u8,
        any::<u8>(),
        any::<u8>(),
        1u8..=254u8,
        1u16..=u16::MAX,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Arbitrary `register`/`unregister` sequences match a `BTreeSet` oracle,
    /// including idempotence and immediate eviction of stale registrations
    /// when a previously public world is re-registered as private.
    #[test]
    fn register_unregister_sequence_matches_model(
        ops in prop::collection::vec(reg_op_strategy(), 0..=48),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for op in ops {
            match op {
                RegOp::Register { world, public } => {
                    let res = announcer.register(&world, public);
                    if public {
                        let expected_new = model.insert(world);
                        prop_assert_eq!(res, Ok(expected_new));
                    } else {
                        model.remove(&world);
                        prop_assert_eq!(res, Err(RegisterRefusal::PrivateWorld(world)));
                    }
                }
                RegOp::Unregister { world } => {
                    let expected_removed = model.remove(&world);
                    prop_assert_eq!(announcer.unregister(&world), expected_removed);
                }
            }

            let actual_worlds: Vec<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected_worlds: Vec<String> = model.iter().cloned().collect();
            prop_assert_eq!(&actual_worlds, &expected_worlds);

            let mut expected_hashes: Vec<Id> = model
                .iter()
                .map(|w| world_infohash(w))
                .collect();
            expected_hashes.sort();
            prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);
            prop_assert_eq!(announcer.sink().infohashes(), announcer.announced_infohashes());
        }
    }

    /// Multi-pass `sync` transitions across changing policies (`Off`, `Server`,
    /// `Endpoint`), served sets, and visibility predicates produce exact sorted
    /// `added`, `removed`, and `refused` deltas on every pass.
    #[test]
    fn multi_pass_sync_deltas_match_set_difference_model(
        steps in prop::collection::vec(sync_step_strategy(), 1..=12),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());
        let mut prev_announced: BTreeSet<String> = BTreeSet::new();

        for step in steps {
            let policy = match step.policy_kind {
                0 => DhtPolicy::Off,
                1 => DhtPolicy::Server,
                _ => DhtPolicy::Endpoint(step.endpoint_worlds.clone()),
            };
            let opted_in: BTreeSet<String> = match &policy {
                DhtPolicy::Off => BTreeSet::new(),
                DhtPolicy::Server => step.served.clone(),
                DhtPolicy::Endpoint(worlds) => worlds.clone(),
            };

            let next_announced: BTreeSet<String> = opted_in
                .iter()
                .filter(|w| step.public_worlds.contains(*w))
                .cloned()
                .collect();

            let expected_removed: Vec<String> = prev_announced
                .difference(&next_announced)
                .cloned()
                .collect();
            let expected_added: Vec<String> = next_announced
                .difference(&prev_announced)
                .cloned()
                .collect();
            let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
                .iter()
                .filter(|w| !step.public_worlds.contains(*w))
                .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
                .collect();

            let report = announcer.sync(&policy, &step.served, |w| step.public_worlds.contains(w));

            prop_assert_eq!(&report.removed, &expected_removed);
            prop_assert_eq!(&report.added, &expected_added);
            prop_assert_eq!(&report.refused, &expected_refused);

            let added_set: BTreeSet<&String> = report.added.iter().collect();
            let removed_set: BTreeSet<&String> = report.removed.iter().collect();
            prop_assert!(added_set.is_disjoint(&removed_set));

            let actual_announced: Vec<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected_announced: Vec<String> = next_announced.iter().cloned().collect();
            prop_assert_eq!(actual_announced, expected_announced);

            let mut expected_hashes: Vec<Id> = next_announced
                .iter()
                .map(|w| world_infohash(w))
                .collect();
            expected_hashes.sort();
            prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);

            prev_announced = next_announced;
        }
    }

    /// `Network::new` accepts valid lists up to 16 entries (and empty defaults),
    /// rejects explicit seeds without an address index, rejects lists exceeding
    /// 16 entries, and rejects port-0 or unspecified (`0.0.0.0`) addresses.
    #[test]
    fn network_new_boundary_validation(
        seed_count in 0usize..=18usize,
        index_count in 0usize..=18usize,
        base_addr in valid_addr_strategy(),
        bad_port_in_seeds in any::<bool>(),
        unspecified_in_indexes in any::<bool>(),
    ) {
        let mut seeds = vec![base_addr; seed_count];
        let mut indexes = vec![base_addr; index_count];

        let mut has_invalid_addr = false;
        if bad_port_in_seeds {
            if let Some(first) = seeds.first_mut() {
                *first = SocketAddrV4::new(*first.ip(), 0);
                has_invalid_addr = true;
            }
        }
        if unspecified_in_indexes {
            if let Some(first) = indexes.first_mut() {
                *first = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, first.port());
                has_invalid_addr = true;
            }
        }

        let expected_ok = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16
            && !has_invalid_addr;

        prop_assert_eq!(Network::new(seeds, indexes).is_ok(), expected_ok);
    }

    /// `RegisterRefusal::PrivateWorld` preserves the world name and states
    /// private-world refusal in its `Display` output.
    #[test]
    fn register_refusal_display_includes_world_and_reason(world in ".{0,64}") {
        let refusal = RegisterRefusal::PrivateWorld(world.clone());
        let rendered = refusal.to_string();
        prop_assert!(rendered.contains(&world));
        prop_assert!(rendered.contains("private"));
    }

    /// `world_infohash` is deterministic across arbitrary UTF-8 world IDs and
    /// `WORLD_INFOHASH_DOMAIN` is non-empty and version-tagged.
    #[test]
    fn world_infohash_is_deterministic_for_arbitrary_utf8(
        a in ".{0,80}",
        b in ".{0,80}",
    ) {
        prop_assert!(!WORLD_INFOHASH_DOMAIN.is_empty());
        prop_assert!(WORLD_INFOHASH_DOMAIN.contains("v1"));
        prop_assert_eq!(world_infohash(&a), world_infohash(&a));
        if a != b {
            prop_assert_ne!(world_infohash(&a), world_infohash(&b));
        }
    }
}

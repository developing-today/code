#![cfg(feature = "dht")]
//! Property-based tests for [`id_sync::world_dht`] announcement reconciliation and validation.
//!
//! Refs #18519 #2263 #2260 #4406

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
struct ModelSink {
    hashes: RefCell<BTreeSet<Id>>,
}

impl AnnounceSink for ModelSink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.hashes.borrow_mut().insert(infohash)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.hashes.borrow_mut().remove(infohash)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.hashes.borrow().iter().copied().collect()
    }
}

#[derive(Debug, Clone)]
enum AnnouncerOp {
    Register { world: String, public: bool },
    Unregister { world: String },
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alpha".to_owned()),
        Just("beta".to_owned()),
        Just("gamma".to_owned()),
        Just("delta".to_owned()),
        Just("epsilon".to_owned()),
        Just("secret".to_owned()),
    ]
}

fn announcer_op_strategy() -> impl Strategy<Value = AnnouncerOp> {
    prop_oneof![
        (world_name_strategy(), any::<bool>()).prop_map(|(world, public)| AnnouncerOp::Register {
            world,
            public,
        }),
        world_name_strategy().prop_map(|world| AnnouncerOp::Unregister { world }),
    ]
}

proptest! {
    #[test]
    fn world_announcer_multi_step_sync_state_machine_oracle(
        steps in prop::collection::vec(
            (
                0u8..3u8,
                prop::collection::btree_set(world_name_strategy(), 0..=6),
                prop::collection::btree_set(world_name_strategy(), 0..=6),
                prop::collection::btree_set(world_name_strategy(), 0..=6),
            ),
            1..=12,
        ),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(ModelSink::default());
        let mut model_announced: BTreeSet<String> = BTreeSet::new();

        for (policy_kind, served, endpoint_worlds, public_worlds) in steps {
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

            let expected_next: BTreeSet<String> = opted_in
                .iter()
                .filter(|w| public_worlds.contains(*w))
                .cloned()
                .collect();
            let expected_removed: Vec<String> = model_announced
                .iter()
                .filter(|w| !expected_next.contains(*w))
                .cloned()
                .collect();
            let expected_added: Vec<String> = expected_next
                .iter()
                .filter(|w| !model_announced.contains(*w))
                .cloned()
                .collect();
            let expected_refused: Vec<(String, RegisterRefusal)> = opted_in
                .iter()
                .filter(|w| !public_worlds.contains(*w))
                .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
                .collect();

            let report = announcer.sync(&policy, &served, |w| public_worlds.contains(w));
            model_announced = expected_next;

            prop_assert_eq!(report.removed, expected_removed);
            prop_assert_eq!(report.added, expected_added);
            prop_assert_eq!(report.refused, expected_refused);

            let actual_worlds: Vec<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected_worlds: Vec<String> = model_announced.iter().cloned().collect();
            prop_assert_eq!(actual_worlds, expected_worlds);

            let expected_hashes: Vec<Id> = model_announced
                .iter()
                .map(|w| world_infohash(w))
                .collect::<BTreeSet<Id>>()
                .into_iter()
                .collect();
            prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);

            // Re-running the same pass must be idempotent for added and removed.
            let repeat = announcer.sync(&policy, &served, |w| public_worlds.contains(w));
            prop_assert!(repeat.added.is_empty());
            prop_assert!(repeat.removed.is_empty());
        }
    }

    #[test]
    fn world_announcer_register_unregister_transition_oracle(
        ops in prop::collection::vec(announcer_op_strategy(), 1..=20),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(ModelSink::default());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for op in ops {
            match op {
                AnnouncerOp::Register { world, public } => {
                    let res = announcer.register(&world, public);
                    if public {
                        let expected_inserted = model.insert(world);
                        prop_assert_eq!(res, Ok(expected_inserted));
                    } else {
                        model.remove(&world);
                        prop_assert_eq!(res, Err(RegisterRefusal::PrivateWorld(world)));
                    }
                }
                AnnouncerOp::Unregister { world } => {
                    let expected_removed = model.remove(&world);
                    prop_assert_eq!(announcer.unregister(&world), expected_removed);
                }
            }

            let actual_worlds: Vec<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected_worlds: Vec<String> = model.iter().cloned().collect();
            prop_assert_eq!(actual_worlds, expected_worlds);

            let expected_hashes: Vec<Id> = model
                .iter()
                .map(|w| world_infohash(w))
                .collect::<BTreeSet<Id>>()
                .into_iter()
                .collect();
            prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);
        }
    }

    #[test]
    fn network_new_boundary_validation_and_refusal_display(
        seed_count in 0usize..=18,
        index_count in 0usize..=18,
        seed_port in prop_oneof![Just(0u16), Just(1u16), Just(6881u16)],
        index_port in prop_oneof![Just(0u16), Just(1u16), Just(8080u16)],
        seed_unspecified in any::<bool>(),
        index_unspecified in any::<bool>(),
        world_id in "[a-z0-9_-]{0,24}",
    ) {
        let seed_ip = if seed_unspecified {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let index_ip = if index_unspecified {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };

        let seeds: Vec<SocketAddrV4> = (0..seed_count)
            .map(|_| SocketAddrV4::new(seed_ip, seed_port))
            .collect();
        let indexes: Vec<SocketAddrV4> = (0..index_count)
            .map(|_| SocketAddrV4::new(index_ip, index_port))
            .collect();

        let expected_ok = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16
            && (seeds.is_empty() || (seed_port != 0 && !seed_unspecified))
            && (indexes.is_empty() || (index_port != 0 && !index_unspecified));

        prop_assert_eq!(Network::new(seeds, indexes).is_ok(), expected_ok);

        let refusal = RegisterRefusal::PrivateWorld(world_id.clone());
        let rendered = refusal.to_string();
        prop_assert!(rendered.contains(&world_id));
        prop_assert!(rendered.contains("private (membership-gated)"));
    }
}

#[test]
fn world_infohash_domain_and_known_vectors() {
    assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    assert_eq!(
        world_infohash("world-a"),
        Id::from([
            0x7b, 0x27, 0xf8, 0x04, 0xb8, 0x34, 0xeb, 0xfe, 0x2d, 0xc2, 0x2f, 0x07, 0x01, 0x8d,
            0x39, 0x7d, 0xea, 0xf2, 0x93, 0x66,
        ])
    );
    assert_eq!(
        world_infohash("world-b"),
        Id::from([
            0x4b, 0x30, 0x13, 0xf7, 0x33, 0xb4, 0x0e, 0xbc, 0x2c, 0xa1, 0x6b, 0xaf, 0xa4, 0xc5,
            0x6e, 0x83, 0xe4, 0xea, 0xe1, 0x3f,
        ])
    );
    assert_ne!(world_infohash("world-a"), world_infohash("world-b"));
}

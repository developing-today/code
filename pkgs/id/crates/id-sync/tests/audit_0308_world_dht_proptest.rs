//! Property-based audit suite for `id_sync::world_dht` (#4406, #25105).
//!
//! Feature-gated behind `#[cfg(feature = "dht")]`. Covers `world_infohash`
//! determinism and collision resistance, `Network::new` validation bounds,
//! `WorldAnnouncer::register`/`unregister` privacy and idempotency invariants,
//! and `WorldAnnouncer::sync` reconciliation across `DhtPolicy::{Off, Server, Endpoint}`.

#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn arb_valid_addr() -> impl Strategy<Value = SocketAddrV4> {
    (
        1_u8..=223_u8,
        any::<u8>(),
        any::<u8>(),
        any::<u8>(),
        1_u16..=u16::MAX,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9._-]{0,20}"
}

proptest! {
    #[test]
    fn world_infohash_is_deterministic_and_separates_distinct_worlds(
        a in arb_world_name(),
        b in arb_world_name(),
    ) {
        let ha = world_infohash(&a);
        let ha2 = world_infohash(&a);
        prop_assert_eq!(ha, ha2);
        if a != b {
            prop_assert_ne!(ha, world_infohash(&b));
        }
    }

    #[test]
    fn network_new_enforces_seed_index_coupling_bounds_and_nonzero_addrs(
        seeds in prop::collection::vec(arb_valid_addr(), 0..=20),
        indexes in prop::collection::vec(arb_valid_addr(), 0..=20),
    ) {
        let valid_coupling = seeds.is_empty() || !indexes.is_empty();
        let valid_len = seeds.len() <= 16 && indexes.len() <= 16;
        let expected_ok = valid_coupling && valid_len;
        prop_assert_eq!(Network::new(seeds, indexes).is_ok(), expected_ok);
    }

    #[test]
    fn network_new_rejects_zero_port_or_unspecified_ip(
        valid_ip in (1_u8..=223_u8, any::<u8>(), any::<u8>(), any::<u8>())
            .prop_map(|(a, b, c, d)| Ipv4Addr::new(a, b, c, d)),
        valid_port in 1_u16..=u16::MAX,
    ) {
        let zero_port = SocketAddrV4::new(valid_ip, 0);
        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, valid_port);
        let good = SocketAddrV4::new(valid_ip, valid_port);

        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());
        prop_assert!(Network::new(Vec::new(), vec![unspec_ip]).is_err());
        prop_assert!(Network::new(vec![zero_port], vec![good]).is_err());
        prop_assert!(Network::new(vec![unspec_ip], vec![good]).is_err());
        prop_assert!(Network::new(vec![good], vec![good]).is_ok());
    }

    #[test]
    fn announcer_register_enforces_public_gate_idempotency_and_stale_eviction(
        world in arb_world_name(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(FakeSink::default());

        // Private world is refused and never enters sink.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(announcer.announced_infohashes().is_empty());

        // Public world registers once, then is idempotent.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        let announced: Vec<&str> = announcer.announced_worlds().collect();
        prop_assert_eq!(announced, vec![world.as_str()]);
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Turning the world private evicts the stale registration.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(announcer.announced_infohashes().is_empty());

        // Re-registering then unregistering twice returns true then false.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert!(announcer.unregister(&world));
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn announcer_sync_matches_policy_and_public_oracle_and_is_idempotent(
        served in prop::collection::btree_set(arb_world_name(), 0..10),
        endpoint_worlds in prop::collection::btree_set(arb_world_name(), 0..10),
        public_worlds in prop::collection::btree_set(arb_world_name(), 0..10),
        policy_kind in 0_u8..3_u8,
    ) {
        let policy = match policy_kind {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_worlds.clone()),
        };
        let opted_in: BTreeSet<String> = match &policy {
            DhtPolicy::Off => BTreeSet::new(),
            DhtPolicy::Server => served.clone(),
            DhtPolicy::Endpoint(ws) => ws.clone(),
        };
        let expected_announced: Vec<String> = opted_in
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
        let report1 = announcer.sync(&policy, &served, |w| public_worlds.contains(w));

        prop_assert_eq!(&report1.added, &expected_announced);
        prop_assert!(report1.removed.is_empty());
        prop_assert_eq!(&report1.refused, &expected_refused);

        let actual_announced: Vec<String> = announcer.announced_worlds().map(str::to_owned).collect();
        prop_assert_eq!(&actual_announced, &expected_announced);
        prop_assert_eq!(announcer.announced_infohashes().len(), expected_announced.len());

        // Second identical sync is idempotent for added/removed.
        let report2 = announcer.sync(&policy, &served, |w| public_worlds.contains(w));
        prop_assert!(report2.added.is_empty());
        prop_assert!(report2.removed.is_empty());
        prop_assert_eq!(&report2.refused, &expected_refused);

        // Switching to DhtPolicy::Off removes every previously announced world.
        let report_off = announcer.sync(&DhtPolicy::Off, &served, |w| public_worlds.contains(w));
        prop_assert!(report_off.added.is_empty());
        prop_assert_eq!(&report_off.removed, &expected_announced);
        prop_assert!(report_off.refused.is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(announcer.announced_infohashes().is_empty());
    }
}

#[test]
fn world_dht_domain_constant_and_default_network_succeed() {
    assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    assert!(Network::new(Vec::new(), Vec::new()).is_ok());

    let refusal = RegisterRefusal::PrivateWorld("secret-world".to_owned());
    let rendered = refusal.to_string();
    assert!(rendered.contains("secret-world"));
    assert!(rendered.contains("private"));
}

//! Property-based integration tests for `id_sync::world_dht` (`dht` feature).
//!
//! Covers `world_infohash` determinism and domain separation, `Network::new`
//! seed/index/port/unspecified-IP validation boundaries, stale-registration
//! eviction on private refusal, two-step `WorldAnnouncer::sync` transition
//! accounting (including public-to-private dual removal + refusal), and
//! `DhtPolicy::Off` teardown invariants.
//!
//! Refs #18519, #2263.

#![cfg(feature = "dht")]
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, SyncReport, WORLD_INFOHASH_DOMAIN, WorldAnnouncer,
    world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct TestSink {
    hashes: RefCell<HashSet<Id>>,
}

impl AnnounceSink for TestSink {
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

fn make_policy(kind: u8, endpoint_worlds: &BTreeSet<String>) -> DhtPolicy {
    match kind {
        0 => DhtPolicy::Off,
        1 => DhtPolicy::Server,
        _ => DhtPolicy::Endpoint(endpoint_worlds.clone()),
    }
}

fn opted_in_set(policy: &DhtPolicy, served: &BTreeSet<String>) -> BTreeSet<String> {
    match policy {
        DhtPolicy::Off => BTreeSet::new(),
        DhtPolicy::Server => served.clone(),
        DhtPolicy::Endpoint(worlds) => worlds.clone(),
    }
}

fn is_strictly_sorted(items: &[String]) -> bool {
    items.windows(2).all(|pair| pair[0] < pair[1])
}

proptest! {
    #[test]
    fn prop_world_infohash_domain_separation_and_determinism(
        a in "[a-zA-Z0-9._:/-]{0,64}",
        b in "[a-zA-Z0-9._:/-]{0,64}",
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");

        let h_a = world_infohash(&a);
        prop_assert_eq!(h_a, world_infohash(&a));
        if a != b {
            prop_assert_ne!(h_a, world_infohash(&b));
        }

        let prefixed = format!("{WORLD_INFOHASH_DOMAIN}{a}");
        prop_assert_ne!(h_a, world_infohash(&prefixed));
    }

    #[test]
    fn prop_network_new_enforces_exact_validation_contract(
        seeds in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=18),
        indexes in prop::collection::vec((any::<[u8; 4]>(), any::<u16>()), 0..=18),
    ) {
        let seed_addrs: Vec<SocketAddrV4> = seeds
            .into_iter()
            .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
            .collect();
        let index_addrs: Vec<SocketAddrV4> = indexes
            .into_iter()
            .map(|(octets, port)| SocketAddrV4::new(Ipv4Addr::from(octets), port))
            .collect();

        let expected_ok = (seed_addrs.is_empty() || !index_addrs.is_empty())
            && seed_addrs.len() <= 16
            && index_addrs.len() <= 16
            && seed_addrs
                .iter()
                .chain(&index_addrs)
                .all(|addr| addr.port() != 0 && !addr.ip().is_unspecified());

        let result = Network::new(seed_addrs, index_addrs);
        prop_assert_eq!(result.is_ok(), expected_ok);

        if let Ok(net) = result {
            let cloned = net.clone();
            let cloned_debug = format!("{cloned:?}");
            prop_assert!(!cloned_debug.is_empty());
        }

        let default_net = Network::default();
        let default_debug = format!("{default_net:?}");
        prop_assert!(!default_debug.is_empty());
    }

    #[test]
    fn prop_register_refusal_evicts_stale_registration_and_formats_display(
        world in "[a-z0-9_-]{1,24}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(TestSink::default());

        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        let refusal = announcer.register(&world, false);
        let expected_err = RegisterRefusal::PrivateWorld(world.clone());
        prop_assert_eq!(refusal.as_ref().err(), Some(&expected_err));

        let rendered = format!("{expected_err}");
        prop_assert!(rendered.contains(&world));
        prop_assert!(rendered.contains("private"));

        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn prop_sync_two_step_transition_accounting_and_sorting(
        served_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        endpoint_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        public_1 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        kind_1 in 0u8..3u8,
        served_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        endpoint_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        public_2 in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        kind_2 in 0u8..3u8,
    ) {
        let mut announcer = WorldAnnouncer::with_sink(TestSink::default());

        let policy_1 = make_policy(kind_1, &endpoint_1);
        let opted_1 = opted_in_set(&policy_1, &served_1);
        let expected_1: BTreeSet<String> = opted_1
            .iter()
            .filter(|w| public_1.contains(*w))
            .cloned()
            .collect();

        let _first = announcer.sync(&policy_1, &served_1, |w| public_1.contains(w));

        let policy_2 = make_policy(kind_2, &endpoint_2);
        let opted_2 = opted_in_set(&policy_2, &served_2);
        let expected_2: BTreeSet<String> = opted_2
            .iter()
            .filter(|w| public_2.contains(*w))
            .cloned()
            .collect();

        let second = announcer.sync(&policy_2, &served_2, |w| public_2.contains(w));

        let expected_added: Vec<String> = expected_2.difference(&expected_1).cloned().collect();
        let expected_removed: Vec<String> = expected_1.difference(&expected_2).cloned().collect();
        let expected_refused: Vec<(String, RegisterRefusal)> = opted_2
            .iter()
            .filter(|w| !public_2.contains(*w))
            .map(|w| (w.clone(), RegisterRefusal::PrivateWorld(w.clone())))
            .collect();

        prop_assert!(is_strictly_sorted(&second.added));
        prop_assert!(is_strictly_sorted(&second.removed));
        prop_assert_eq!(second.added, expected_added);
        prop_assert_eq!(second.removed, expected_removed);
        prop_assert_eq!(second.refused, expected_refused);

        let actual_worlds: Vec<String> = announcer.announced_worlds().map(str::to_owned).collect();
        let expected_worlds: Vec<String> = expected_2.iter().cloned().collect();
        prop_assert_eq!(actual_worlds, expected_worlds);

        let mut expected_hashes: Vec<Id> = expected_2.iter().map(|w| world_infohash(w)).collect();
        expected_hashes.sort();
        prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);
    }

    #[test]
    fn prop_sync_policy_off_clears_all_and_never_refuses(
        initial_public in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=8),
        served in prop::collection::btree_set("[a-z0-9_-]{1,12}", 0..=8),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(TestSink::default());
        for world in &initial_public {
            prop_assert_eq!(announcer.register(world, true), Ok(true));
        }

        let report = announcer.sync(&DhtPolicy::Off, &served, |_| false);
        let expected_removed: Vec<String> = initial_public.into_iter().collect();
        prop_assert!(report.added.is_empty());
        prop_assert!(report.refused.is_empty());
        prop_assert_eq!(report.removed, expected_removed);
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
    }

    #[test]
    fn prop_sync_report_default_clone_eq_and_sink_accessor(
        ops in prop::collection::vec(("[a-z0-9_-]{1,10}", any::<bool>()), 0..=16),
    ) {
        let empty = SyncReport::default();
        prop_assert!(empty.added.is_empty());
        prop_assert!(empty.removed.is_empty());
        prop_assert!(empty.refused.is_empty());
        let report_debug = format!("{empty:?}");
        prop_assert!(!report_debug.is_empty());
        prop_assert_eq!(empty.clone(), empty);

        let mut announcer = WorldAnnouncer::with_sink(TestSink::default());
        for (world, should_add) in ops {
            if should_add {
                let _ = announcer.register(&world, true);
            } else {
                let _ = announcer.unregister(&world);
            }
            prop_assert_eq!(announcer.sink().infohashes(), announcer.announced_infohashes());
        }
    }
}

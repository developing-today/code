#![cfg(feature = "dht")]

//! Property-based tests for `id_sync::world_dht`.
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Covers
//! `Network::new` 16-entry caps, seed/index pairing, and nonzero-address
//! validation; `world_infohash` determinism and domain separation;
//! multi-world `WorldAnnouncer::register` / `unregister` private-world
//! refusal and stale eviction; and multi-step `WorldAnnouncer::sync`
//! policy transitions including `DhtPolicy::Off` full teardown.
//!
//! Refs #18519, #2260, #2263.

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
struct RecordingSink {
    hashes: RefCell<HashSet<Id>>,
}

impl AnnounceSink for RecordingSink {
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

fn valid_addr(idx: u8, port: u16) -> SocketAddrV4 {
    let last = if idx == 0 { 1 } else { idx };
    let p = if port == 0 { 1 } else { port };
    SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, last), p)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `Network::new` enforces the 16-entry cap on seeds and indexes, rejects
    /// seeds without indexes, and rejects unspecified IPs or port 0.
    #[test]
    fn prop_network_new_caps_pairing_and_zero_rejection(
        seed_count in 0_usize..=20_usize,
        index_count in 0_usize..=20_usize,
        bad_port in any::<bool>(),
        bad_ip in any::<bool>(),
    ) {
        let seeds: Vec<SocketAddrV4> = (0..seed_count)
            .map(|i| valid_addr((i as u8).wrapping_add(1), 4000_u16.wrapping_add(i as u16)))
            .collect();
        let indexes: Vec<SocketAddrV4> = (0..index_count)
            .map(|i| valid_addr((i as u8).wrapping_add(50), 5000_u16.wrapping_add(i as u16)))
            .collect();

        let expected_ok =
            (seed_count == 0 || index_count > 0) && seed_count <= 16 && index_count <= 16;
        prop_assert_eq!(Network::new(seeds, indexes).is_ok(), expected_ok);

        if bad_port || bad_ip {
            let ip = if bad_ip {
                Ipv4Addr::UNSPECIFIED
            } else {
                Ipv4Addr::new(198, 51, 100, 7)
            };
            let port = if bad_port { 0 } else { 4433 };
            let invalid = vec![SocketAddrV4::new(ip, port)];
            prop_assert!(Network::new(vec![], invalid.clone()).is_err());
            prop_assert!(Network::new(invalid, vec![valid_addr(9, 4433)]).is_err());
        }
    }

    /// `world_infohash` is deterministic, distinct across distinct world IDs,
    /// and separated from `WORLD_INFOHASH_DOMAIN`-prefixed inputs.
    #[test]
    fn prop_world_infohash_determinism_and_domain_separation(
        a in "[a-zA-Z0-9 .:/_-]{0,40}",
        b in "[a-zA-Z0-9 .:/_-]{0,40}",
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha = world_infohash(&a);
        prop_assert_eq!(ha, world_infohash(&a));
        if a != b {
            prop_assert_ne!(ha, world_infohash(&b));
        }
        let prefixed = format!("{WORLD_INFOHASH_DOMAIN}:{a}");
        prop_assert_ne!(ha, world_infohash(&prefixed));
    }

    /// Multi-world registration, private eviction, and unregistering preserve
    /// exact sink parity for unaffected worlds.
    #[test]
    fn prop_announcer_multi_world_register_evict_and_unregister(
        worlds in prop::collection::btree_set("[a-z0-9_-]{1,12}", 1..=8),
        evict_mask in any::<u8>(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());
        let world_vec: Vec<String> = worlds.iter().cloned().collect();

        for w in &world_vec {
            prop_assert_eq!(announcer.register(w, true), Ok(true));
            prop_assert_eq!(announcer.register(w, true), Ok(false));
        }

        let mut expected_remaining = BTreeSet::new();
        for (idx, w) in world_vec.iter().enumerate() {
            if (evict_mask & (1_u8 << (idx % 8))) != 0 {
                prop_assert_eq!(
                    announcer.register(w, false),
                    Err(RegisterRefusal::PrivateWorld(w.clone()))
                );
            } else {
                expected_remaining.insert(w.clone());
            }
        }

        let actual_worlds: Vec<String> =
            announcer.announced_worlds().map(str::to_owned).collect();
        let expected_worlds: Vec<String> = expected_remaining.iter().cloned().collect();
        prop_assert_eq!(actual_worlds, expected_worlds);

        let mut expected_hashes: Vec<Id> =
            expected_remaining.iter().map(|w| world_infohash(w)).collect();
        expected_hashes.sort();
        prop_assert_eq!(announcer.announced_infohashes(), expected_hashes);

        for w in &expected_remaining {
            prop_assert!(announcer.unregister(w));
            prop_assert!(!announcer.unregister(w));
        }
        prop_assert!(announcer.announced_infohashes().is_empty());
    }

    /// Multi-step `sync` across `Endpoint -> Server -> Off` maintains disjoint
    /// `added`/`removed` sets, idempotence, and complete teardown on `Off`.
    #[test]
    fn prop_announcer_sync_endpoint_server_off_lifecycle(
        served in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        endpoint in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
        public_set in prop::collection::btree_set("[a-z0-9_-]{1,10}", 0..=6),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        let rep_ep =
            announcer.sync(&DhtPolicy::Endpoint(endpoint.clone()), &served, |w| {
                public_set.contains(w)
            });
        let ep_expected: BTreeSet<String> = endpoint.intersection(&public_set).cloned().collect();
        prop_assert_eq!(
            rep_ep.added,
            ep_expected.iter().cloned().collect::<Vec<_>>()
        );
        prop_assert!(rep_ep.removed.is_empty());

        let rep_srv = announcer.sync(&DhtPolicy::Server, &served, |w| public_set.contains(w));
        let srv_expected: BTreeSet<String> = served.intersection(&public_set).cloned().collect();
        let added_set: BTreeSet<String> = rep_srv.added.iter().cloned().collect();
        let removed_set: BTreeSet<String> = rep_srv.removed.iter().cloned().collect();
        prop_assert!(added_set.is_disjoint(&removed_set));
        prop_assert_eq!(
            announcer.announced_worlds().map(str::to_owned).collect::<Vec<_>>(),
            srv_expected.iter().cloned().collect::<Vec<_>>()
        );

        let rep_off = announcer.sync(&DhtPolicy::Off, &served, |w| public_set.contains(w));
        prop_assert!(rep_off.added.is_empty());
        prop_assert_eq!(
            rep_off.removed,
            srv_expected.iter().cloned().collect::<Vec<_>>()
        );
        prop_assert!(rep_off.refused.is_empty());
        prop_assert!(announcer.announced_infohashes().is_empty());

        let rep_off_again = announcer.sync(&DhtPolicy::Off, &served, |w| public_set.contains(w));
        prop_assert!(rep_off_again.added.is_empty());
        prop_assert!(rep_off_again.removed.is_empty());
        prop_assert!(rep_off_again.refused.is_empty());
    }
}

//! Property-based tests for `id_sync::world_dht` registry and validation invariants.
#![cfg(feature = "dht")]

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Mutex;

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Default)]
struct MemorySink {
    ids: Mutex<BTreeSet<Id>>,
}

impl AnnounceSink for MemorySink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.ids
            .lock()
            .map(|mut g| g.insert(infohash))
            .unwrap_or(false)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.ids
            .lock()
            .map(|mut g| g.remove(infohash))
            .unwrap_or(false)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.ids
            .lock()
            .map(|g| g.iter().copied().collect())
            .unwrap_or_default()
    }
}

#[test]
fn infohash_domain_and_network_defaults_hold() {
    assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    assert!(Network::new(Vec::new(), Vec::new()).is_ok());
}

proptest! {
    #[test]
    fn world_infohash_is_deterministic(world_id in "[a-zA-Z0-9._-]{0,48}") {
        prop_assert_eq!(world_infohash(&world_id), world_infohash(&world_id));
    }

    #[test]
    fn network_rejects_seeds_without_indexes_and_zero_port_or_unspecified(
        octet in 1_u8..=254_u8,
        port in 1_u16..=u16::MAX,
    ) {
        let valid = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, octet), port);
        prop_assert!(Network::new(vec![valid], Vec::new()).is_err());
        prop_assert!(Network::new(vec![valid], vec![valid]).is_ok());

        let zero_port = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, octet), 0);
        prop_assert!(Network::new(vec![zero_port], vec![valid]).is_err());
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());

        let unspecified = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
        prop_assert!(Network::new(vec![unspecified], vec![valid]).is_err());
        prop_assert!(Network::new(Vec::new(), vec![unspecified]).is_err());
    }

    #[test]
    fn network_rejects_more_than_16_entries(extra in 1_usize..4_usize) {
        let count = 16_usize.saturating_add(extra);
        let addrs: Vec<SocketAddrV4> = (0..count)
            .map(|i| {
                let low = u16::try_from(i).unwrap_or(0);
                SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 1000_u16.saturating_add(low))
            })
            .collect();
        let one = vec![SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 999)];
        prop_assert!(Network::new(addrs.clone(), one).is_err());
        prop_assert!(Network::new(Vec::new(), addrs).is_err());
    }

    #[test]
    fn private_world_is_always_refused_and_never_reaches_sink(
        world_id in "[a-z][a-z0-9_-]{0,16}",
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemorySink::default());
        prop_assert_eq!(
            announcer.register(&world_id, false),
            Err(RegisterRefusal::PrivateWorld(world_id.clone()))
        );
        prop_assert!(announcer.sink().infohashes().is_empty());

        prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
        prop_assert_eq!(announcer.sink().infohashes().len(), 1);
        prop_assert_eq!(
            announcer.register(&world_id, false),
            Err(RegisterRefusal::PrivateWorld(world_id))
        );
        prop_assert!(announcer.sink().infohashes().is_empty());
    }

    #[test]
    fn sync_under_off_policy_clears_all_registrations(
        worlds in prop::collection::btree_set("[a-z][a-z0-9_-]{0,12}", 0..8),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemorySink::default());
        let report_on = announcer.sync(&DhtPolicy::Server, &worlds, |_w| true);
        prop_assert_eq!(report_on.added.len(), worlds.len());
        prop_assert!(report_on.removed.is_empty());
        prop_assert!(report_on.refused.is_empty());
        prop_assert_eq!(announcer.sink().infohashes().len(), worlds.len());

        let report_off = announcer.sync(&DhtPolicy::Off, &worlds, |_w| true);
        prop_assert!(report_off.added.is_empty());
        prop_assert_eq!(report_off.removed.len(), worlds.len());
        prop_assert!(announcer.sink().infohashes().is_empty());
    }
}

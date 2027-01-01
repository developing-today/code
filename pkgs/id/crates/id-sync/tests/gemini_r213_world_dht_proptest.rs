#![cfg(feature = "dht")]
//! Property-based tests for `id_sync::world_dht` (Refs #18519, Refs #2263).
//!
//! Verifies deterministic domain-separated `world_infohash` derivation,
//! private-world refusal and stale-registration eviction on `WorldAnnouncer`,
//! idempotent multi-pass `sync` convergence under `DhtPolicy::{Off, Server, Endpoint}`,
//! and `Network::new` input validation bounds.

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Mutex;

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, Network, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
};
use n0_mainline::Id;
use proptest::prelude::*;

#[derive(Default, Debug)]
struct MemorySink {
    ids: Mutex<BTreeSet<Id>>,
}

impl AnnounceSink for MemorySink {
    fn add_infohash(&self, infohash: Id) -> bool {
        self.ids
            .lock()
            .map(|mut guard| guard.insert(infohash))
            .unwrap_or(false)
    }

    fn remove_infohash(&self, infohash: &Id) -> bool {
        self.ids
            .lock()
            .map(|mut guard| guard.remove(infohash))
            .unwrap_or(false)
    }

    fn infohashes(&self) -> Vec<Id> {
        self.ids
            .lock()
            .map(|guard| guard.iter().copied().collect())
            .unwrap_or_default()
    }
}

fn world_name() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 3..18)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_infohash_is_deterministic_and_distinct_for_distinct_worlds(
        a in world_name(),
        b in world_name(),
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha1 = world_infohash(&a);
        let ha2 = world_infohash(&a);
        prop_assert_eq!(ha1, ha2);
        if a != b {
            prop_assert_ne!(ha1, world_infohash(&b));
        }
    }

    #[test]
    fn register_refuses_private_world_and_evicts_prior_public_registration(
        world in world_name(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(MemorySink::default());

        // First public registration inserts and announces.
        let inserted = announcer
            .register(&world, true)
            .map_err(|err| TestCaseError::fail(format!("public register failed: {err:?}")))?;
        prop_assert!(inserted);
        prop_assert_eq!(announcer.announced_worlds().collect::<Vec<_>>(), vec![world.as_str()]);
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Re-registering the same public world is idempotent (returns false).
        let reinserted = announcer
            .register(&world, true)
            .map_err(|err| TestCaseError::fail(format!("re-register failed: {err:?}")))?;
        prop_assert!(!reinserted);

        // Turning private refuses and evicts the prior registration from both map and sink.
        let refusal = announcer.register(&world, false);
        prop_assert_eq!(refusal, Err(RegisterRefusal::PrivateWorld(world.clone())));
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());

        // Unregistering an absent world returns false cleanly.
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn sync_converges_to_opted_in_public_intersection_and_is_idempotent(
        served in proptest::collection::btree_set(world_name(), 0..8),
        endpoint_set in proptest::collection::btree_set(world_name(), 0..8),
        public_set in proptest::collection::btree_set(world_name(), 0..8),
        policy_kind in 0u8..3,
    ) {
        let policy = match policy_kind {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_set.clone()),
        };

        let mut announcer = WorldAnnouncer::with_sink(MemorySink::default());
        let first = announcer.sync(&policy, &served, |w| public_set.contains(w));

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
        let expected_refused: BTreeSet<String> = opted_in
            .iter()
            .filter(|w| !public_set.contains(*w))
            .cloned()
            .collect();

        let actual_announced: BTreeSet<String> =
            announcer.announced_worlds().map(str::to_owned).collect();
        prop_assert_eq!(&actual_announced, &expected_announced);
        prop_assert_eq!(
            first.refused.iter().map(|(w, _)| w.clone()).collect::<BTreeSet<_>>(),
            expected_refused
        );

        // Second identical pass produces zero added and zero removed entries.
        let second = announcer.sync(&policy, &served, |w| public_set.contains(w));
        prop_assert!(second.added.is_empty());
        prop_assert!(second.removed.is_empty());

        // Switching policy to Off removes every previously announced world.
        let off_report = announcer.sync(&DhtPolicy::Off, &served, |w| public_set.contains(w));
        prop_assert_eq!(
            off_report.removed.into_iter().collect::<BTreeSet<_>>(),
            expected_announced
        );
        prop_assert!(announcer.announced_worlds().next().is_none());
        prop_assert!(announcer.announced_infohashes().is_empty());
    }

    #[test]
    fn network_new_allows_default_seeds_but_checks_explicit_seeds_and_ports(
        ip_a in 1u8..254,
        ip_b in 1u8..254,
        port in 1024u16..65000,
    ) {
        let valid_seed = SocketAddrV4::new(Ipv4Addr::new(10, 0, ip_a, 1), port);
        let valid_idx = SocketAddrV4::new(Ipv4Addr::new(10, 0, ip_b, 2), port);
        let zero_port = SocketAddrV4::new(Ipv4Addr::new(10, 0, ip_a, 3), 0);

        // Default bootstrap can use a supplied index. Explicit seeds require one.
        prop_assert!(Network::new(Vec::new(), Vec::new()).is_ok());
        prop_assert!(Network::new(Vec::new(), vec![valid_idx]).is_ok());
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());
        prop_assert!(Network::new(vec![valid_seed], Vec::new()).is_err());
        prop_assert!(Network::new(vec![zero_port], vec![valid_idx]).is_err());
        prop_assert!(Network::new(vec![valid_seed], vec![zero_port]).is_err());
        prop_assert!(Network::new(vec![valid_seed], vec![valid_idx]).is_ok());
    }
}

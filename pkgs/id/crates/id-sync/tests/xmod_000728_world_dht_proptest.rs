//! Property-based tests for `id_sync::world_dht` (`--features dht`).
//!
//! Covers `world_infohash` determinism and distinctness, `WorldAnnouncer`
//! registration/unregistration and private-world eviction invariants, and
//! `WorldAnnouncer::sync` reconciliation across `DhtPolicy::Off`,
//! `DhtPolicy::Server`, and `DhtPolicy::Endpoint`.

#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use id_sync::world_dht::{
    AnnounceSink, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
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

proptest! {
    #[test]
    fn world_infohash_is_deterministic_and_separates_distinct_worlds(
        a in world_name(),
        b in world_name(),
    ) {
        prop_assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
        let ha = world_infohash(&a);
        let hb = world_infohash(&b);
        prop_assert_eq!(ha, world_infohash(&a));
        if a != b {
            prop_assert_ne!(ha, hb);
        }
    }

    #[test]
    fn register_refuses_private_worlds_and_evicts_stale_registration(
        world in world_name(),
    ) {
        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        // First public registration inserts and reaches the sink.
        prop_assert_eq!(announcer.register(&world, true), Ok(true));
        prop_assert_eq!(announcer.register(&world, true), Ok(false));
        prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world)]);

        // Turning private refuses and evicts the prior registration from the sink.
        prop_assert_eq!(
            announcer.register(&world, false),
            Err(RegisterRefusal::PrivateWorld(world.clone()))
        );
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
        prop_assert!(!announcer.unregister(&world));
    }

    #[test]
    fn sync_reconciles_to_exact_opted_in_public_intersection_and_is_idempotent(
        served in prop::collection::btree_set(world_name(), 0..=12),
        endpoint_set in prop::collection::btree_set(world_name(), 0..=12),
        public_pass_1 in prop::collection::btree_set(world_name(), 0..=12),
        public_pass_2 in prop::collection::btree_set(world_name(), 0..=12),
        policy_kind in 0u8..=2,
    ) {
        let policy = match policy_kind {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::Endpoint(endpoint_set.clone()),
        };
        let opted_in: BTreeSet<String> = match &policy {
            DhtPolicy::Off => BTreeSet::new(),
            DhtPolicy::Server => served.clone(),
            DhtPolicy::Endpoint(worlds) => worlds.clone(),
        };

        let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());

        // Pass 1.
        let report_1 = announcer.sync(&policy, &served, |w| public_pass_1.contains(w));
        let expected_1: BTreeSet<String> = opted_in
            .iter()
            .filter(|w| public_pass_1.contains(*w))
            .cloned()
            .collect();
        let actual_1: BTreeSet<String> = announcer
            .announced_worlds()
            .map(str::to_owned)
            .collect();
        prop_assert_eq!(&actual_1, &expected_1);

        let expected_hashes_1: BTreeSet<Id> = expected_1
            .iter()
            .map(|w| world_infohash(w))
            .collect();
        let actual_hashes_1: BTreeSet<Id> = announcer
            .announced_infohashes()
            .into_iter()
            .collect();
        prop_assert_eq!(actual_hashes_1, expected_hashes_1);

        // Every opted-in non-public world is reported as refused.
        let refused_worlds_1: BTreeSet<String> = report_1
            .refused
            .iter()
            .map(|(w, _)| w.clone())
            .collect();
        let expected_refused_1: BTreeSet<String> = opted_in
            .iter()
            .filter(|w| !public_pass_1.contains(*w))
            .cloned()
            .collect();
        prop_assert_eq!(refused_worlds_1, expected_refused_1);

        // Repeating the identical pass is idempotent (no adds, no removes).
        let repeat = announcer.sync(&policy, &served, |w| public_pass_1.contains(w));
        prop_assert!(repeat.added.is_empty());
        prop_assert!(repeat.removed.is_empty());

        // Pass 2 with changed visibility set converges cleanly to new intersection.
        let _report_2 = announcer.sync(&policy, &served, |w| public_pass_2.contains(w));
        let expected_2: BTreeSet<String> = opted_in
            .iter()
            .filter(|w| public_pass_2.contains(*w))
            .cloned()
            .collect();
        let actual_2: BTreeSet<String> = announcer
            .announced_worlds()
            .map(str::to_owned)
            .collect();
        prop_assert_eq!(&actual_2, &expected_2);

        // Turning policy Off clears every announced world and infohash.
        let off_report = announcer.sync(&DhtPolicy::Off, &served, |_| true);
        prop_assert_eq!(off_report.removed.len(), expected_2.len());
        prop_assert!(announcer.announced_infohashes().is_empty());
        prop_assert_eq!(announcer.announced_worlds().count(), 0);
    }
}

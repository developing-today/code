#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `world_dht` (`index`, `pkarr_fallback`)
//! and `pio` (`#4406`, `#20785`).
//!
//! Covers:
//! - `world_dht`: `world_infohash` determinism and distinctness across world IDs,
//!   `WorldAnnouncer::with_sink` registration/unregistration invariants, refusal
//!   of private worlds (`public == false`), and `WORLD_INFOHASH_DOMAIN`.
//!   The `world_dht` module is gated behind the crate's `dht` feature, so
//!   these tests live in a `#[cfg(feature = "dht")]` module below and run
//!   under `--features dht`.
//! - `pio`: `read_cap_hash` / `bind_hash` determinism and capability binding,
//!   `PioAnnouncement` + `overlap` epoch matching and capability isolation,
//!   and `reconcile` exact symmetric set difference (`only_local` / `only_remote`)
//!   across arbitrary `BTreeSet<[u8; 32]>` pairs and leaf sizes.

use std::collections::BTreeSet;

use id_sync::pio::{
    Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn pio_overlap_enforces_capability_and_epoch_binding(
        ns in world_id_strategy(),
        topic in world_id_strategy(),
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 1u64..10_000,
    ) {
        prop_assume!(cap_a != cap_b);
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);
        prop_assert_ne!(hash_a, hash_b);

        let bind_a = bind_hash(&interest, &hash_a);
        let bind_b = bind_hash(&interest, &hash_b);
        prop_assert_ne!(bind_a, bind_b);

        let ann_a = PioAnnouncement::new(&interest, &hash_a, epoch);
        let ann_wrong_epoch = PioAnnouncement::new(&interest, &hash_a, epoch.saturating_add(1));
        let ann_b = PioAnnouncement::new(&interest, &hash_b, epoch);

        // Matching capability + matching epoch yields exact overlap.
        let matched = overlap(&[(interest.clone(), hash_a)], &[ann_a.clone(), ann_b], epoch);
        prop_assert_eq!(matched, vec![bind_a]);

        // Mismatched epoch yields empty overlap.
        let missed = overlap(&[(interest, hash_a)], &[ann_wrong_epoch], epoch);
        prop_assert!(missed.is_empty());
    }

    #[test]
    fn pio_reconcile_computes_exact_symmetric_difference(
        local in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..8,
    ) {
        let rec = reconcile(&local, &remote, leaf_size);
        let expected_only_local: BTreeSet<[u8; 32]> =
            local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> =
            remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_only_local);
        prop_assert_eq!(rec.only_remote, expected_only_remote);
    }
}

#[test]
fn empty_fingerprint_constants_hold() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
}

#[cfg(feature = "dht")]
mod world_dht_tests {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use id_sync::world_dht::{
        AnnounceSink, RegisterRefusal, WORLD_INFOHASH_DOMAIN, WorldAnnouncer, world_infohash,
    };
    use proptest::prelude::*;

    use super::world_id_strategy;

    /// In-memory `AnnounceSink` with the trait's current shape: the sink
    /// owns the registered set, mirroring the production test sink.
    #[derive(Default)]
    struct RecordingSink {
        hashes: RefCell<HashSet<n0_mainline::Id>>,
    }

    impl AnnounceSink for RecordingSink {
        fn add_infohash(&self, infohash: n0_mainline::Id) -> bool {
            self.hashes.borrow_mut().insert(infohash)
        }

        fn remove_infohash(&self, infohash: &n0_mainline::Id) -> bool {
            self.hashes.borrow_mut().remove(infohash)
        }

        fn infohashes(&self) -> Vec<n0_mainline::Id> {
            self.hashes.borrow().iter().copied().collect()
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn world_dht_infohash_and_announcer_registration_invariants(
            world_a in world_id_strategy(),
            world_b in world_id_strategy(),
        ) {
            prop_assume!(world_a != world_b);
            let h_a1 = world_infohash(&world_a);
            let h_a2 = world_infohash(&world_a);
            let h_b = world_infohash(&world_b);
            prop_assert_eq!(h_a1, h_a2);
            prop_assert_ne!(h_a1, h_b);

            let mut announcer = WorldAnnouncer::with_sink(RecordingSink::default());
            // Non-public worlds must be refused without entering announced_worlds.
            prop_assert!(matches!(
                announcer.register(&world_a, false),
                Err(RegisterRefusal::PrivateWorld(world)) if world == world_a
            ));
            prop_assert!(announcer.announced_infohashes().is_empty());

            // Public world registers once, is idempotent on repeat, and unregisters cleanly.
            prop_assert_eq!(announcer.register(&world_a, true).unwrap(), true);
            prop_assert_eq!(announcer.register(&world_a, true).unwrap(), false);
            prop_assert_eq!(announcer.announced_infohashes(), vec![h_a1]);

            prop_assert!(announcer.unregister(&world_a));
            prop_assert!(!announcer.unregister(&world_a));
            prop_assert!(announcer.announced_infohashes().is_empty());
        }
    }

    #[test]
    fn world_dht_domain_constant_holds() {
        assert_eq!(WORLD_INFOHASH_DOMAIN, "id-world-dht-v1");
    }
}

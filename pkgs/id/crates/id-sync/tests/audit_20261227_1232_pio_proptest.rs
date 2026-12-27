//! Property-based tests for `id_sync::pio` (#4406, #25105).
//!
//! Covers WGPS Private Interest Overlap (`read_cap_hash`, `bind_hash`,
//! `PioAnnouncement`, `overlap`) and range-based set reconciliation
//! (`Fingerprint`, `reconcile`) invariants: domain/length-prefix separation,
//! epoch scoping, overlap symmetry, exact symmetric difference, antisymmetry,
//! and single-round convergence for identical sets.

use id_sync::pio::{
    Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_ascii_str() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=12)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_interest() -> impl Strategy<Value = Interest> {
    (arb_ascii_str(), arb_ascii_str()).prop_map(|(namespace, topic)| Interest { namespace, topic })
}

proptest! {
    #[test]
    fn bind_hash_separates_capabilities_and_field_boundaries(
        left in arb_ascii_str(),
        mid in arb_ascii_str(),
        right in arb_ascii_str(),
        cap_a in prop::collection::vec(any::<u8>(), 1..=32),
        cap_b in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);

        // Length-prefixed fields prevent concatenation boundary collisions.
        let i1 = Interest {
            namespace: format!("{left}{mid}"),
            topic: right.clone(),
        };
        let i2 = Interest {
            namespace: left,
            topic: format!("{mid}{right}"),
        };
        prop_assert_eq!(bind_hash(&i1, &cap_hash_a), bind_hash(&i1, &cap_hash_a));
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));

        if cap_a != cap_b {
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i1, &cap_hash_b));
        }
    }

    #[test]
    fn overlap_is_symmetric_epoch_scoped_sorted_and_deduplicated(
        shared in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=6),
        only_a in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=6),
        only_b in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=6),
        epoch in any::<u64>(),
    ) {
        let mut interests_a = shared.clone();
        interests_a.extend(only_a);
        // Duplicate one shared item when non-empty to verify deduplication.
        if let Some(first) = shared.first() {
            interests_a.push(first.clone());
        }

        let mut interests_b = shared.clone();
        interests_b.extend(only_b);

        let ann_a: Vec<PioAnnouncement> = interests_a
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        let ann_b: Vec<PioAnnouncement> = interests_b
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();

        let ab = overlap(&interests_a, &ann_b, epoch);
        let ba = overlap(&interests_b, &ann_a, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));

        // Every shared pair appears in the overlap.
        for (interest, cap) in &shared {
            let expected = bind_hash(interest, cap);
            prop_assert!(ab.contains(&expected));
        }

        // Announcements from a different epoch never match.
        let other_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&interests_a, &ann_b, other_epoch).is_empty());
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_and_is_antisymmetric(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        leaf_size in 1_u64..=16,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let fwd = reconcile(&local, &remote, leaf_size);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&fwd.only_local, &expected_only_local);
        prop_assert_eq!(&fwd.only_remote, &expected_only_remote);
        prop_assert!(fwd.rounds >= 1);

        let rev = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(rev.only_local, fwd.only_remote);
        prop_assert_eq!(rev.only_remote, fwd.only_local);
        prop_assert_eq!(rev.rounds, fwd.rounds);
    }

    #[test]
    fn reconcile_identical_sets_converges_in_one_root_round(
        items in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        leaf_size in 0_u64..=16,
    ) {
        let set: BTreeSet<[u8; 32]> = items.into_iter().collect();
        let outcome = reconcile(&set, &set, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
        prop_assert_eq!(Fingerprint::EMPTY, Fingerprint { count: 0, xor: [0_u8; 32] });
    }
}

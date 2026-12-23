//! Property-based tests for `id_sync::pio` (WGPS Private Interest Overlap
//! and 3D range-based set reconciliation).
//!
//! Covers bind-hash determinism, capability binding, length-prefix domain
//! separation against concatenation collisions, symmetric/epoch-scoped
//! `overlap`, and exact symmetric-difference `reconcile` invariants across
//! arbitrary leaf sizes (including `leaf_size == 0` and bit-adjacent hashes).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9/._-]{0,16}", "[a-z0-9/._-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn entry_set_strategy() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..=40)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn bind_hash_is_deterministic_capability_bound_and_length_prefixed(
        interest in interest_strategy(),
        cap_a in prop::collection::vec(any::<u8>(), 1..=64),
        cap_b in prop::collection::vec(any::<u8>(), 1..=64),
        split_prefix in "[a-z]{1,8}",
        split_mid in "[a-z]{1,4}",
        split_suffix in "[a-z]{1,8}",
    ) {
        let h_a = read_cap_hash(&cap_a);
        prop_assert_eq!(bind_hash(&interest, &h_a), bind_hash(&interest, &h_a));

        if cap_a != cap_b {
            let h_b = read_cap_hash(&cap_b);
            prop_assert_ne!(h_a, h_b);
            prop_assert_ne!(bind_hash(&interest, &h_a), bind_hash(&interest, &h_b));
        }

        // Length prefixing prevents ("ab", "c") from colliding with ("a", "bc").
        let left = Interest {
            namespace: format!("{split_prefix}{split_mid}"),
            topic: split_suffix.clone(),
        };
        let right = Interest {
            namespace: split_prefix,
            topic: format!("{split_mid}{split_suffix}"),
        };
        prop_assert_ne!(bind_hash(&left, &h_a), bind_hash(&right, &h_a));
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        my_raw in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 1..=16)), 0..=16),
        their_raw in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 1..=16)), 0..=16),
        epoch in any::<u64>(),
    ) {
        let my_interests: Vec<(Interest, [u8; 32])> = my_raw
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let their_interests: Vec<(Interest, [u8; 32])> = their_raw
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();

        let their_ann: Vec<PioAnnouncement> = their_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let my_ann: Vec<PioAnnouncement> = my_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&my_interests, &their_ann, epoch);
        let ba = overlap(&their_interests, &my_ann, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Exact set intersection of bind hashes.
        let my_set: BTreeSet<BindHash> = my_interests
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .collect();
        let their_set: BTreeSet<BindHash> = their_interests
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .collect();
        let expected: Vec<BindHash> = my_set.intersection(&their_set).copied().collect();
        prop_assert_eq!(&ab, &expected);

        // Announcements from a different epoch never match.
        let wrong_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&my_interests, &their_ann, wrong_epoch).is_empty());
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_across_leaf_sizes(
        local in entry_set_strategy(),
        remote in entry_set_strategy(),
        leaf_size in 0u64..=16u64,
    ) {
        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_local);
        prop_assert_eq!(&rec.only_remote, &expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Swapping local and remote swaps the differences with identical round count.
        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, rec.only_remote);
        prop_assert_eq!(swapped.only_remote, rec.only_local);
        prop_assert_eq!(swapped.rounds, rec.rounds);

        // Identical sets always terminate in a single root fingerprint round.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    #[test]
    fn reconcile_handles_last_bit_adjacent_hashes_with_zero_leaf_size(
        base in prop::array::uniform32(any::<u8>()),
    ) {
        let mut flipped = base;
        flipped[31] ^= 1;

        let mut local = BTreeSet::new();
        local.insert(base);
        let mut remote = BTreeSet::new();
        remote.insert(flipped);

        let rec = reconcile(&local, &remote, 0);
        prop_assert_eq!(rec.only_local, local);
        prop_assert_eq!(rec.only_remote, remote);
        prop_assert!(rec.rounds > 1);
    }
}

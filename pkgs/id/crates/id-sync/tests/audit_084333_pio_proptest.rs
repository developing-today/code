//! Property-based tests for `pio` Private Interest Overlap (PIO) bind hashes,
//! epoch-scoped overlap deduplication, and 3D range-based set reconciliation (RBSR)
//! exact symmetric difference and round-count monotonicity.
//!
//! Run 172 audit batch (`id-sync-audit-084333-pio-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{1,8}", "[a-z0-9_-]{1,8}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn entry_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<u16>().prop_map(|seed| *blake3::hash(&seed.to_le_bytes()).as_bytes())
}

proptest! {
    #[test]
    fn prop_read_cap_hash_and_bind_hash_deterministic_and_boundary_injective(
        cap_a in prop::collection::vec(any::<u8>(), 0..32),
        cap_b in prop::collection::vec(any::<u8>(), 0..32),
        prefix in "[a-z]{1,6}",
        middle in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
    ) {
        let h_a = read_cap_hash(&cap_a);
        prop_assert_eq!(h_a, read_cap_hash(&cap_a));
        if cap_a != cap_b {
            prop_assert_ne!(h_a, read_cap_hash(&cap_b));
        }

        // Shifting `middle` across namespace/topic boundary must not collide
        let i1 = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        prop_assert_eq!(bind_hash(&i1, &h_a), bind_hash(&i1, &h_a));
        prop_assert_ne!(bind_hash(&i1, &h_a), bind_hash(&i2, &h_a));

        if cap_a != cap_b {
            prop_assert_ne!(bind_hash(&i1, &h_a), bind_hash(&i1, &read_cap_hash(&cap_b)));
        }
    }

    #[test]
    fn prop_overlap_filters_by_epoch_deduplicates_and_sorts(
        mine in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..10),
        theirs_raw in prop::collection::vec((interest_strategy(), any::<[u8; 32]>(), 0u64..3), 0..12),
        target_epoch in 0u64..3,
    ) {
        let theirs: Vec<PioAnnouncement> = theirs_raw
            .iter()
            .map(|(interest, cap, ep)| PioAnnouncement::new(interest, cap, *ep))
            .collect();

        let result = overlap(&mine, &theirs, target_epoch);

        // Compute reference intersection directly
        let my_set: BTreeSet<BindHash> = mine
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .collect();
        let their_set: BTreeSet<BindHash> = theirs
            .iter()
            .filter(|a| a.epoch == target_epoch)
            .map(|a| a.bind)
            .collect();
        let expected: Vec<BindHash> = my_set.intersection(&their_set).copied().collect();

        prop_assert_eq!(&result, &expected);
        // Verify strictly sorted (no duplicates)
        prop_assert!(result.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn prop_reconcile_identical_sets_takes_one_round(
        entries in prop::collection::btree_set(entry_strategy(), 0..40),
        leaf_size in 1u64..32,
    ) {
        let outcome = reconcile(&entries, &entries, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn prop_reconcile_exact_symmetric_difference_and_argument_symmetry(
        local in prop::collection::btree_set(entry_strategy(), 0..40),
        remote in prop::collection::btree_set(entry_strategy(), 0..40),
        leaf_size in 1u64..16,
    ) {
        let fwd = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&fwd.only_local, &expected_local);
        prop_assert_eq!(&fwd.only_remote, &expected_remote);
        prop_assert!(fwd.rounds >= 1);

        let rev = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(rev.only_local, fwd.only_remote);
        prop_assert_eq!(rev.only_remote, fwd.only_local);
        prop_assert_eq!(rev.rounds, fwd.rounds);
    }

    #[test]
    fn prop_reconcile_larger_leaf_size_never_increases_rounds(
        local in prop::collection::btree_set(entry_strategy(), 0..40),
        remote in prop::collection::btree_set(entry_strategy(), 0..40),
        small_leaf in 1u64..8,
        extra in 0u64..32,
    ) {
        let large_leaf = small_leaf + extra;
        let fine = reconcile(&local, &remote, small_leaf);
        let coarse = reconcile(&local, &remote, large_leaf);

        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

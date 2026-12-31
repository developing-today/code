#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::pio` (#21531).
//!
//! Covers:
//! 1. `read_cap_hash` and `bind_hash` determinism, domain separation, and length-prefixed injectivity.
//! 2. `overlap` sorted, deduplicated, and epoch-scoped intersection invariants.
//! 3. `overlap` symmetry between two peers announcing their interests at the same epoch.
//! 4. `reconcile` exact symmetric difference across arbitrary sets and `leaf_size` values.
//! 5. `reconcile` single-round identity on equal sets and `Fingerprint::EMPTY` sanity.
//! 6. `reconcile` antisymmetry under swap and idempotence after applying the diff.
//! 7. `reconcile` round monotonicity with increasing `leaf_size` and `leaf_size == 0` depth-guard boundary.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,12}", "[a-z0-9_-]{0,12}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn entry_set_strategy(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..=max_len)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn read_cap_hash_and_bind_hash_determinism_and_injectivity(
        cap_a in prop::collection::vec(any::<u8>(), 0..64),
        cap_b in prop::collection::vec(any::<u8>(), 0..64),
        left in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        right in "[a-z]{1,8}",
    ) {
        let h_a1 = read_cap_hash(&cap_a);
        let h_a2 = read_cap_hash(&cap_a);
        prop_assert_eq!(h_a1, h_a2);

        let h_b = read_cap_hash(&cap_b);
        if cap_a != cap_b {
            prop_assert_ne!(h_a1, h_b);
        }

        // Concatenation-boundary shift: (left + mid, right) != (left, mid + right).
        let i1 = Interest {
            namespace: format!("{left}{mid}"),
            topic: right.clone(),
        };
        let i2 = Interest {
            namespace: left,
            topic: format!("{mid}{right}"),
        };
        let b1 = bind_hash(&i1, &h_a1);
        let b2 = bind_hash(&i2, &h_a1);
        prop_assert_eq!(b1, bind_hash(&i1, &h_a1));
        prop_assert_ne!(b1, b2);

        if h_a1 != h_b {
            prop_assert_ne!(bind_hash(&i1, &h_a1), bind_hash(&i1, &h_b));
        }
    }

    #[test]
    fn overlap_is_sorted_deduplicated_and_epoch_scoped(
        mine in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..16),
        theirs_raw in prop::collection::vec((interest_strategy(), any::<[u8; 32]>(), 0_u64..4), 0..16),
        query_epoch in 0_u64..4,
    ) {
        let announcements: Vec<PioAnnouncement> = theirs_raw
            .iter()
            .map(|(interest, cap, epoch)| PioAnnouncement::new(interest, cap, *epoch))
            .collect();

        let shared = overlap(&mine, &announcements, query_epoch);

        // Strictly increasing => sorted and deduplicated.
        for pair in shared.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let my_set: BTreeSet<BindHash> = mine
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let their_epoch_set: BTreeSet<BindHash> = announcements
            .iter()
            .filter(|a| a.epoch == query_epoch)
            .map(|a| a.bind)
            .collect();
        let expected: Vec<BindHash> = my_set.intersection(&their_epoch_set).copied().collect();
        prop_assert_eq!(shared, expected);
    }

    #[test]
    fn overlap_symmetry_between_two_peers(
        peer_a in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..12),
        peer_b in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..12),
        epoch in any::<u64>(),
    ) {
        let ann_a: Vec<PioAnnouncement> = peer_a
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let ann_b: Vec<PioAnnouncement> = peer_b
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let a_sees = overlap(&peer_a, &ann_b, epoch);
        let b_sees = overlap(&peer_b, &ann_a, epoch);
        prop_assert_eq!(a_sees, b_sees);
    }

    #[test]
    fn reconcile_exact_symmetric_difference_across_leaf_sizes(
        local in entry_set_strategy(24),
        remote in entry_set_strategy(24),
        leaf_size in 1_u64..=64,
    ) {
        let outcome = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&outcome.only_local, &expected_local);
        prop_assert_eq!(&outcome.only_remote, &expected_remote);
        prop_assert!(outcome.only_local.is_disjoint(&outcome.only_remote));
        prop_assert!(outcome.rounds >= 1);
    }

    #[test]
    fn reconcile_identical_sets_always_single_round(
        set in entry_set_strategy(24),
        leaf_size in 0_u64..=64,
    ) {
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);

        let outcome = reconcile(&set, &set, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn reconcile_antisymmetry_and_idempotence_after_apply(
        local in entry_set_strategy(20),
        remote in entry_set_strategy(20),
        leaf_size in 1_u64..=32,
    ) {
        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);

        prop_assert_eq!(&forward.only_local, &reverse.only_remote);
        prop_assert_eq!(&forward.only_remote, &reverse.only_local);
        prop_assert_eq!(forward.rounds, reverse.rounds);

        let mut synced_local = local.clone();
        synced_local.extend(&forward.only_remote);
        let mut synced_remote = remote.clone();
        synced_remote.extend(&forward.only_local);
        prop_assert_eq!(&synced_local, &synced_remote);

        let after = reconcile(&synced_local, &synced_remote, leaf_size);
        prop_assert!(after.only_local.is_empty());
        prop_assert!(after.only_remote.is_empty());
        prop_assert_eq!(after.rounds, 1);
    }

    #[test]
    fn reconcile_leaf_size_monotonicity_and_zero_leaf_boundary(
        local in entry_set_strategy(6),
        remote in entry_set_strategy(6),
        small_leaf in 1_u64..=8,
        delta in 0_u64..=32,
    ) {
        let large_leaf = small_leaf + delta;
        let fine = reconcile(&local, &remote, small_leaf);
        let coarse = reconcile(&local, &remote, large_leaf);

        prop_assert_eq!(&fine.only_local, &coarse.only_local);
        prop_assert_eq!(&fine.only_remote, &coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);

        // leaf_size == 0 forces splitting down to the 256-bit depth guard and must still be exact.
        let zero = reconcile(&local, &remote, 0);
        prop_assert_eq!(zero.only_local, fine.only_local);
        prop_assert_eq!(zero.only_remote, fine.only_remote);
        prop_assert!(fine.rounds <= zero.rounds);
    }
}

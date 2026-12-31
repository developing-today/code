//! Property-based tests for `id_sync::pio` (Refs #21531).
//!
//! Exercises Private Interest Overlap (`read_cap_hash`, `bind_hash`,
//! `PioAnnouncement`, `overlap`) and range-based set reconciliation
//! (`Fingerprint`, `Reconciliation`, `reconcile`) invariants across
//! arbitrary capability bytes, interest pairs, epochs, hash sets, and
//! `leaf_size` boundaries.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9._-]{0,16}", "[a-z0-9._-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    #[test]
    fn prop_read_cap_hash_and_bind_hash_domain_and_boundary_separation(
        cap_a in proptest::collection::vec(any::<u8>(), 0..=48),
        cap_b in proptest::collection::vec(any::<u8>(), 0..=48),
        part_a in "[a-z]{1,8}",
        part_b in "[a-z]{1,8}",
        part_c in "[a-z]{1,8}",
        epoch in any::<u64>(),
    ) {
        let hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(hash_a, read_cap_hash(&cap_a));

        if cap_a != cap_b {
            prop_assert_ne!(hash_a, read_cap_hash(&cap_b));
        }

        let left = Interest {
            namespace: format!("{part_a}{part_b}"),
            topic: part_c.clone(),
        };
        let right = Interest {
            namespace: part_a,
            topic: format!("{part_b}{part_c}"),
        };
        let left_bind = bind_hash(&left, &hash_a);
        let right_bind = bind_hash(&right, &hash_a);
        prop_assert_ne!(left_bind, right_bind);
        prop_assert_ne!(left_bind.0, hash_a);

        let ann = PioAnnouncement::new(&left, &hash_a, epoch);
        prop_assert_eq!(ann.bind, left_bind);
        prop_assert_eq!(ann.epoch, epoch);
    }

    #[test]
    fn prop_overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        mine_raw in proptest::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=12),
        theirs_raw in proptest::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=12),
        shared_raw in proptest::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=6),
        epoch in any::<u64>(),
        stale_epoch in any::<u64>(),
    ) {
        let mut mine = mine_raw;
        mine.extend(shared_raw.iter().cloned());
        let mut theirs = theirs_raw;
        theirs.extend(shared_raw);

        let mine_ann: Vec<PioAnnouncement> = mine
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        let theirs_ann: Vec<PioAnnouncement> = theirs
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();

        let mine_view = overlap(&mine, &theirs_ann, epoch);
        let theirs_view = overlap(&theirs, &mine_ann, epoch);
        prop_assert_eq!(&mine_view, &theirs_view);
        prop_assert!(mine_view.windows(2).all(|pair| pair[0] < pair[1]));

        if stale_epoch != epoch {
            let stale_view = overlap(&mine, &theirs_ann, stale_epoch);
            prop_assert!(stale_view.is_empty());
        }
    }

    #[test]
    fn prop_overlap_never_matches_distinct_capabilities(
        interests in proptest::collection::vec(arb_interest(), 1..=10),
        cap_a in proptest::collection::vec(any::<u8>(), 0..=32),
        cap_b in proptest::collection::vec(any::<u8>(), 0..=32),
        epoch in any::<u64>(),
    ) {
        prop_assume!(cap_a != cap_b);
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);

        let mine: Vec<(Interest, [u8; 32])> = interests
            .iter()
            .cloned()
            .map(|interest| (interest, hash_a))
            .collect();
        let theirs: Vec<PioAnnouncement> = interests
            .iter()
            .map(|interest| PioAnnouncement::new(interest, &hash_b, epoch))
            .collect();

        prop_assert!(overlap(&mine, &theirs, epoch).is_empty());
    }

    #[test]
    fn prop_reconcile_exact_symmetric_difference_and_convergence(
        local in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=32),
        remote in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=32),
        leaf_size in 1u64..=32u64,
    ) {
        let forward = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&forward.only_local, &expected_local);
        prop_assert_eq!(&forward.only_remote, &expected_remote);
        prop_assert!(forward.only_local.is_disjoint(&forward.only_remote));
        prop_assert!(forward.rounds >= 1);

        let reverse = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(&reverse.only_local, &forward.only_remote);
        prop_assert_eq!(&reverse.only_remote, &forward.only_local);
        prop_assert_eq!(reverse.rounds, forward.rounds);

        let mut synced_local = local.clone();
        synced_local.extend(forward.only_remote.iter().copied());
        let mut synced_remote = remote.clone();
        synced_remote.extend(forward.only_local.iter().copied());
        prop_assert_eq!(synced_local, synced_remote);
    }

    #[test]
    fn prop_reconcile_identical_sets_cost_one_round(
        entries in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=32),
        leaf_size in 0u64..=64u64,
    ) {
        let outcome = reconcile(&entries, &entries, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn prop_reconcile_larger_leaf_size_uses_no_more_rounds(
        local in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=20),
        remote in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=20),
        leaf_a in 1u64..=32u64,
        leaf_b in 1u64..=32u64,
    ) {
        let fine_leaf = leaf_a.min(leaf_b);
        let coarse_leaf = leaf_a.max(leaf_b);
        let fine = reconcile(&local, &remote, fine_leaf);
        let coarse = reconcile(&local, &remote, coarse_leaf);

        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_reconcile_zero_leaf_size_still_terminates_exact(
        local in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=3),
        remote in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=3),
    ) {
        let outcome = reconcile(&local, &remote, 0);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();
        prop_assert_eq!(outcome.only_local, expected_local);
        prop_assert_eq!(outcome.only_remote, expected_remote);
    }
}

#[test]
fn fingerprint_empty_and_bind_hash_ordering_invariants() {
    assert_eq!(
        Fingerprint::EMPTY,
        Fingerprint {
            count: 0,
            xor: [0u8; 32],
        }
    );
    assert!(BindHash([0u8; 32]) < BindHash([1u8; 32]));
}

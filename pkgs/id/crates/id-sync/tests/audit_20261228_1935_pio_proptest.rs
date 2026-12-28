#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::pio`] (Private Interest
//! Overlap and 3D range-based set reconciliation).

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,16}", "[a-z0-9_/-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn arb_entry_set() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..24)
}

proptest! {
    #[test]
    fn prop_read_cap_hash_is_deterministic_and_collision_free(
        cap_a in prop::collection::vec(any::<u8>(), 0..64),
        cap_b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(hash_a, read_cap_hash(&cap_a));
        if cap_a != cap_b {
            prop_assert_ne!(hash_a, read_cap_hash(&cap_b));
        }
    }

    #[test]
    fn prop_bind_hash_prevents_field_boundary_shifts_and_cap_probing(
        prefix in "[a-z]{0,8}",
        middle in "[a-z]{1,8}",
        suffix in "[a-z]{0,8}",
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        epoch in any::<u64>(),
    ) {
        let left = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        let h_left = bind_hash(&left, &cap_a);
        let h_right = bind_hash(&right, &cap_a);
        prop_assert_eq!(h_left, bind_hash(&left, &cap_a));
        prop_assert_ne!(h_left, h_right);

        if cap_a != cap_b {
            prop_assert_ne!(h_left, bind_hash(&left, &cap_b));
        }

        let announcement = PioAnnouncement::new(&left, &cap_a, epoch);
        prop_assert_eq!(announcement.bind, h_left);
        prop_assert_eq!(announcement.epoch, epoch);
    }

    #[test]
    fn prop_overlap_is_sorted_deduped_symmetric_and_epoch_scoped(
        mine in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..16),
        theirs_raw in prop::collection::vec((arb_interest(), any::<[u8; 32]>(), any::<bool>()), 0..16),
        epoch in any::<u64>(),
    ) {
        let stale_epoch = epoch.wrapping_add(1);
        let their_announcements: Vec<PioAnnouncement> = theirs_raw
            .iter()
            .map(|(interest, cap, same_epoch)| {
                let ep = if *same_epoch { epoch } else { stale_epoch };
                PioAnnouncement::new(interest, cap, ep)
            })
            .collect();

        let shared = overlap(&mine, &their_announcements, epoch);

        // Strictly increasing guarantees sorted and deduplicated output.
        for pair in shared.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let mine_set: BTreeSet<BindHash> = mine
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let their_set: BTreeSet<BindHash> = their_announcements
            .iter()
            .filter(|a| a.epoch == epoch)
            .map(|a| a.bind)
            .collect();
        let expected: Vec<BindHash> = mine_set.intersection(&their_set).copied().collect();
        prop_assert_eq!(&shared, &expected);

        // Symmetry when both peers announce their active-epoch interests.
        let my_announcements: Vec<PioAnnouncement> = mine
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        let their_active: Vec<(Interest, [u8; 32])> = theirs_raw
            .iter()
            .filter(|(_, _, same_epoch)| *same_epoch)
            .map(|(interest, cap, _)| (interest.clone(), *cap))
            .collect();
        let reverse_shared = overlap(&their_active, &my_announcements, epoch);
        prop_assert_eq!(shared, reverse_shared);
    }

    #[test]
    fn prop_reconcile_computes_exact_symmetric_difference_and_is_symmetric(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        leaf_size in 0u64..=32,
    ) {
        let outcome = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&outcome.only_local, &expected_local);
        prop_assert_eq!(&outcome.only_remote, &expected_remote);
        prop_assert!(outcome.only_local.is_disjoint(&outcome.only_remote));
        prop_assert!(outcome.rounds >= 1);

        if local == remote {
            prop_assert_eq!(outcome.rounds, 1);
        }

        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, outcome.only_remote);
        prop_assert_eq!(swapped.only_remote, outcome.only_local);
        prop_assert_eq!(swapped.rounds, outcome.rounds);
    }

    #[test]
    fn prop_reconcile_rounds_monotone_in_leaf_size(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        leaf_a in 0u64..=16,
        leaf_b in 0u64..=16,
    ) {
        let fine_leaf = leaf_a.min(leaf_b);
        let coarse_leaf = leaf_a.max(leaf_b);

        let fine = reconcile(&local, &remote, fine_leaf);
        let coarse = reconcile(&local, &remote, coarse_leaf);
        let max_leaf = reconcile(&local, &remote, u64::MAX);

        prop_assert_eq!(&fine.only_local, &coarse.only_local);
        prop_assert_eq!(&fine.only_remote, &coarse.only_remote);
        prop_assert_eq!(&fine.only_local, &max_leaf.only_local);
        prop_assert_eq!(&fine.only_remote, &max_leaf.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
        prop_assert_eq!(max_leaf.rounds, 1);
    }
}

#[test]
fn fingerprint_empty_constant_is_zeroed() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
}

#[test]
fn reconcile_empty_sets_takes_one_round() {
    let empty = BTreeSet::new();
    let outcome = reconcile(&empty, &empty, 0);
    assert!(outcome.only_local.is_empty());
    assert!(outcome.only_remote.is_empty());
    assert_eq!(outcome.rounds, 1);
}

#[test]
fn reconcile_256_bit_shared_prefix_boundary_terminates_cleanly() {
    let a = [0xAAu8; 32];
    let mut b = [0xAAu8; 32];
    b[31] ^= 0x01;

    let local = BTreeSet::from([a]);
    let remote = BTreeSet::from([b]);
    let outcome = reconcile(&local, &remote, 1);
    assert_eq!(outcome.only_local, BTreeSet::from([a]));
    assert_eq!(outcome.only_remote, BTreeSet::from([b]));
    assert!(outcome.rounds > 1);
}

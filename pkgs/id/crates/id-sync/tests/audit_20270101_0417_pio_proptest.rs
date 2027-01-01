#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::pio`].

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,12}", "[a-z0-9_-]{0,12}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

fn arb_hash_set() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::vec(any::<u8>(), 0..=40).prop_map(|seeds| {
        seeds
            .into_iter()
            .map(|s| *blake3::hash(&[s]).as_bytes())
            .collect()
    })
}

proptest! {
    #[test]
    fn bind_hash_is_deterministic_and_prevents_boundary_shifts(
        left in "[a-z]{0,8}",
        mid in "[a-z]{1,8}",
        right in "[a-z]{0,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..=32),
        cap_b in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let ha = read_cap_hash(&cap_a);
        prop_assert_eq!(ha, read_cap_hash(&cap_a));

        let i1 = Interest {
            namespace: format!("{left}{mid}"),
            topic: right.clone(),
        };
        let i2 = Interest {
            namespace: left,
            topic: format!("{mid}{right}"),
        };
        prop_assert_eq!(bind_hash(&i1, &ha), bind_hash(&i1, &ha));
        prop_assert_ne!(bind_hash(&i1, &ha), bind_hash(&i2, &ha));

        if cap_a != cap_b {
            let hb = read_cap_hash(&cap_b);
            prop_assert_ne!(bind_hash(&i1, &ha), bind_hash(&i1, &hb));
        }
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        alice_pairs in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 1..=8)), 0..=12),
        bob_pairs in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 1..=8)), 0..=12),
        epoch in any::<u64>(),
    ) {
        let alice_ints: Vec<(Interest, [u8; 32])> = alice_pairs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let bob_ints: Vec<(Interest, [u8; 32])> = bob_pairs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();

        let alice_ann: Vec<PioAnnouncement> = alice_ints
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let bob_ann: Vec<PioAnnouncement> = bob_ints
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&alice_ints, &bob_ann, epoch);
        let ba = overlap(&bob_ints, &alice_ann, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));

        // Different epoch yields empty overlap.
        let other_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&alice_ints, &bob_ann, other_epoch).is_empty());
    }

    #[test]
    fn reconcile_matches_exact_set_difference_and_is_symmetric(
        local in arb_hash_set(),
        remote in arb_hash_set(),
        leaf_size in 1u64..=16,
    ) {
        let outcome = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&outcome.only_local, &expected_local);
        prop_assert_eq!(&outcome.only_remote, &expected_remote);
        prop_assert!(outcome.rounds >= 1);

        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, outcome.only_remote);
        prop_assert_eq!(swapped.only_remote, outcome.only_local);
    }

    #[test]
    fn reconcile_identical_sets_takes_one_round(
        set in arb_hash_set(),
        leaf_size in 0u64..=32,
    ) {
        let outcome = reconcile(&set, &set, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn reconcile_result_is_independent_of_leaf_size(
        local in arb_hash_set(),
        remote in arb_hash_set(),
    ) {
        let fine = reconcile(&local, &remote, 1);
        let coarse = reconcile(&local, &remote, 16);
        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

#[test]
fn fingerprint_empty_and_zero_leaf_size_boundary() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);

    let a = *blake3::hash(b"entry-a").as_bytes();
    let b = *blake3::hash(b"entry-b").as_bytes();
    let local = BTreeSet::from([a]);
    let remote = BTreeSet::from([b]);
    let outcome = reconcile(&local, &remote, 0);
    assert_eq!(outcome.only_local, local);
    assert_eq!(outcome.only_remote, remote);
    assert!(outcome.rounds >= 1);

    let bh = BindHash(a);
    assert_eq!(bh.0, a);
}

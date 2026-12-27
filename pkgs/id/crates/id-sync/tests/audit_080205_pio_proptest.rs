//! Property-based tests for `id_sync::pio` Private Interest Overlap (PIO)
//! bind-hash derivation, epoch isolation, and RBSR set reconciliation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,16}", "[a-z0-9_-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    /// `read_cap_hash` and `bind_hash` are deterministic and length-prefixed:
    /// shifting characters across the namespace/topic boundary produces
    /// distinct bind hashes.
    #[test]
    fn bind_hash_is_deterministic_and_boundary_injective(
        a in "[a-z]{0,12}",
        b in "[a-z]{1,12}",
        c in "[a-z]{0,12}",
        cap_a in prop::collection::vec(any::<u8>(), 0..=64),
        cap_b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, read_cap_hash(&cap_a));

        let left = Interest {
            namespace: format!("{a}{b}"),
            topic: c.clone(),
        };
        let right = Interest {
            namespace: a,
            topic: format!("{b}{c}"),
        };
        let h_left = bind_hash(&left, &cap_hash_a);
        let h_right = bind_hash(&right, &cap_hash_a);
        prop_assert_eq!(h_left, bind_hash(&left, &cap_hash_a));
        prop_assert_ne!(h_left, h_right);

        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(bind_hash(&left, &cap_hash_a), bind_hash(&left, &cap_hash_b));
        }
    }

    /// `overlap` is symmetric, sorted, deduplicated, and strictly scoped to
    /// the requested epoch.
    #[test]
    fn overlap_is_symmetric_sorted_deduped_and_epoch_isolated(
        mine in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=12),
        theirs in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=12),
        epoch in any::<u64>(),
    ) {
        let my_items: Vec<(Interest, [u8; 32])> = mine
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let their_items: Vec<(Interest, [u8; 32])> = theirs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();

        let their_ann: Vec<PioAnnouncement> = their_items
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let my_ann: Vec<PioAnnouncement> = my_items
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&my_items, &their_ann, epoch);
        let ba = overlap(&their_items, &my_ann, epoch);
        prop_assert_eq!(&ab, &ba);

        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1], "overlap must be strictly sorted and deduplicated");
        }

        let other_epoch = epoch.wrapping_add(1);
        let wrong_epoch_ann: Vec<PioAnnouncement> = their_items
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, other_epoch))
            .collect();
        prop_assert!(overlap(&my_items, &wrong_epoch_ann, epoch).is_empty());

        let expected: BTreeSet<BindHash> = my_items
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .filter(|bh| their_ann.iter().any(|a| a.bind == *bh))
            .collect();
        let got: BTreeSet<BindHash> = ab.into_iter().collect();
        prop_assert_eq!(got, expected);
    }

    /// `reconcile` computes the exact symmetric difference for arbitrary sets
    /// across valid leaf sizes, is anti-symmetric on `(local, remote)`, and
    /// finishes identical sets in exactly one fingerprint round.
    #[test]
    fn reconcile_exact_symmetric_difference_and_round_bounds(
        local in prop::collection::btree_set(any::<[u8; 32]>(), 0..=40),
        remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..=40),
        leaf_size in prop_oneof![1_u64..=32, Just(u64::MAX)],
    ) {
        let res = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&res.only_local, &expected_local);
        prop_assert_eq!(&res.only_remote, &expected_remote);
        prop_assert!(res.rounds >= 1);

        let rev = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(&rev.only_local, &res.only_remote);
        prop_assert_eq!(&rev.only_remote, &res.only_local);
        prop_assert_eq!(rev.rounds, res.rounds);

        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }
}

#[test]
fn reconcile_zero_leaf_size_and_empty_fingerprint_boundary() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);

    let mut local = BTreeSet::new();
    let mut remote = BTreeSet::new();
    local.insert([0x00_u8; 32]);
    remote.insert([0xFF_u8; 32]);

    let res = reconcile(&local, &remote, 0);
    assert_eq!(res.only_local, local);
    assert_eq!(res.only_remote, remote);
    assert!(res.rounds >= 1);
}

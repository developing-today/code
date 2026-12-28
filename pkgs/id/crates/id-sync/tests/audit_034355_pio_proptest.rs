//! Property-based audit suite for `id-sync::pio` (#21531, #4406).
//!
//! Covers bind-hash determinism and length-prefix collision resistance,
//! epoch-scoped and sorted/deduplicated `overlap`, capability privacy,
//! and exact symmetric-difference reconciliation across varying `leaf_size`
//! bounds (Refs #21531, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,12}", "[a-z0-9_/-]{0,12}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn arb_entry_set() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(
        any::<[u8; 4]>().prop_map(|seed| {
            let mut hash = [0_u8; 32];
            hash[..4].copy_from_slice(&seed);
            hash[28..].copy_from_slice(&[seed[3] ^ 0xA5, seed[2] ^ 0x5A, seed[1], seed[0]]);
            hash
        }),
        0..40,
    )
}

proptest! {
    #[test]
    fn prop_bind_hash_deterministic_and_length_prefix_collision_free(
        a in "[a-z0-9]{0,8}",
        b in "[a-z0-9]{1,8}",
        c in "[a-z0-9]{0,8}",
        cap_bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let cap = read_cap_hash(&cap_bytes);
        prop_assert_eq!(cap, read_cap_hash(&cap_bytes));

        let left = Interest {
            namespace: format!("{a}{b}"),
            topic: c.clone(),
        };
        let right = Interest {
            namespace: a,
            topic: format!("{b}{c}"),
        };

        let left_hash = bind_hash(&left, &cap);
        prop_assert_eq!(left_hash, bind_hash(&left, &cap));
        prop_assert_ne!(left_hash, bind_hash(&right, &cap));

        let mut alt_cap_bytes = cap_bytes;
        alt_cap_bytes.push(0xFF);
        let alt_cap = read_cap_hash(&alt_cap_bytes);
        prop_assert_ne!(left_hash, bind_hash(&left, &alt_cap));
    }

    #[test]
    fn prop_overlap_sorted_deduped_and_epoch_scoped(
        items in prop::collection::vec(
            (arb_interest(), prop::collection::vec(any::<u8>(), 1..16), any::<bool>()),
            0..20,
        ),
        epoch in 0_u64..1000,
    ) {
        let mine: Vec<(Interest, [u8; 32])> = items
            .iter()
            .map(|(interest, cap, _)| (interest.clone(), read_cap_hash(cap)))
            .collect();

        let mut theirs = Vec::new();
        let mut expected = BTreeSet::new();
        for ((interest, cap_hash), (_, _, include_in_epoch)) in mine.iter().zip(items.iter()) {
            if *include_in_epoch {
                let ann = PioAnnouncement::new(interest, cap_hash, epoch);
                expected.insert(ann.bind);
                // Push twice to verify deduplication.
                theirs.push(ann);
                theirs.push(ann);
            } else {
                theirs.push(PioAnnouncement::new(interest, cap_hash, epoch.wrapping_add(1)));
            }
        }

        let got = overlap(&mine, &theirs, epoch);
        let expected_vec: Vec<BindHash> = expected.into_iter().collect();
        prop_assert_eq!(&got, &expected_vec);

        for pair in got.windows(2) {
            prop_assert!(pair[0] < pair[1], "overlap output must be strictly sorted and deduped");
        }
    }

    #[test]
    fn prop_overlap_is_symmetric_and_capability_private(
        shared in prop::collection::vec(
            (arb_interest(), prop::collection::vec(any::<u8>(), 1..24)),
            1..12,
        ),
        epoch in any::<u64>(),
    ) {
        let peer_a: Vec<(Interest, [u8; 32])> = shared
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let peer_b = peer_a.clone();

        let ann_a: Vec<PioAnnouncement> = peer_a
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let ann_b: Vec<PioAnnouncement> = peer_b
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        prop_assert_eq!(overlap(&peer_a, &ann_b, epoch), overlap(&peer_b, &ann_a, epoch));

        let wrong_caps: Vec<(Interest, [u8; 32])> = shared
            .iter()
            .map(|(i, c)| {
                let mut mutated = c.clone();
                mutated[0] ^= 0x01;
                (i.clone(), read_cap_hash(&mutated))
            })
            .collect();
        prop_assert!(overlap(&wrong_caps, &ann_a, epoch).is_empty());
    }

    #[test]
    fn prop_reconcile_computes_exact_symmetric_difference(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        leaf_size in 0_u64..=32,
    ) {
        let outcome = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(outcome.only_local, expected_local);
        prop_assert_eq!(outcome.only_remote, expected_remote);
        prop_assert!(outcome.rounds >= 1);

        let self_outcome = reconcile(&local, &local, leaf_size);
        prop_assert!(self_outcome.only_local.is_empty());
        prop_assert!(self_outcome.only_remote.is_empty());
        prop_assert_eq!(self_outcome.rounds, 1);
    }

    #[test]
    fn prop_reconcile_symmetry_and_leaf_size_monotonicity(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        fine_leaf in 1_u64..=8,
        extra_leaf in 0_u64..=32,
    ) {
        let coarse_leaf = fine_leaf + extra_leaf;
        let forward = reconcile(&local, &remote, fine_leaf);
        let backward = reconcile(&remote, &local, fine_leaf);

        prop_assert_eq!(&forward.only_local, &backward.only_remote);
        prop_assert_eq!(&forward.only_remote, &backward.only_local);
        prop_assert_eq!(forward.rounds, backward.rounds);

        let coarse = reconcile(&local, &remote, coarse_leaf);
        prop_assert_eq!(&forward.only_local, &coarse.only_local);
        prop_assert_eq!(&forward.only_remote, &coarse.only_remote);
        prop_assert!(coarse.rounds <= forward.rounds);
    }
}

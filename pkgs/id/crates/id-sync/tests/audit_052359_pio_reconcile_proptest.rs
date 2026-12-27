//! Property-based tests for `id_sync::pio` (Private Interest Overlap and RBSR reconciliation).
//!
//! Covers `read_cap_hash` determinism and sensitivity, `bind_hash` length-prefixed
//! domain separation, `overlap` epoch scoping / deduplication / symmetry, and
//! `reconcile` exact symmetric difference, idempotence, symmetry, and leaf-size invariance.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_/-]{0,16}", "[a-z0-9_/-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn hash_set_strategy() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..=24)
}

proptest! {
    #[test]
    fn read_cap_hash_is_deterministic_and_sensitive(
        cap_a in prop::collection::vec(any::<u8>(), 0..=64),
        cap_b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let h_a1 = read_cap_hash(&cap_a);
        let h_a2 = read_cap_hash(&cap_a);
        prop_assert_eq!(h_a1, h_a2);

        if cap_a != cap_b {
            prop_assert_ne!(h_a1, read_cap_hash(&cap_b));
        }
    }

    #[test]
    fn bind_hash_prevents_concatenation_collisions_and_binds_cap(
        prefix in "[a-z0-9]{0,8}",
        middle in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{0,8}",
        cap_hash in any::<[u8; 32]>(),
        flip_idx in 0usize..32usize,
    ) {
        let left = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };

        let h_left = bind_hash(&left, &cap_hash);
        let h_right = bind_hash(&right, &cap_hash);
        prop_assert_ne!(h_left, h_right);

        let mut mutated_cap = cap_hash;
        mutated_cap[flip_idx] ^= 0x01;
        prop_assert_ne!(h_left, bind_hash(&left, &mutated_cap));
    }

    #[test]
    fn overlap_is_epoch_scoped_sorted_deduped_and_symmetric(
        alice_items in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..=12),
        bob_items in prop::collection::vec((interest_strategy(), any::<[u8; 32]>()), 0..=12),
        epoch in any::<u64>(),
    ) {
        let other_epoch = epoch.wrapping_add(1);

        let mut bob_announcements: Vec<PioAnnouncement> = bob_items
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        for (interest, cap) in &alice_items {
            bob_announcements.push(PioAnnouncement::new(interest, cap, other_epoch));
        }

        let alice_announcements: Vec<PioAnnouncement> = alice_items
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();

        let ab = overlap(&alice_items, &bob_announcements, epoch);
        let ba = overlap(&bob_items, &alice_announcements, epoch);

        prop_assert_eq!(&ab, &ba);

        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1], "overlap output must be strictly sorted and deduped");
        }

        let alice_set: BTreeSet<BindHash> = alice_items
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let bob_set: BTreeSet<BindHash> = bob_items
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let expected: Vec<BindHash> = alice_set.intersection(&bob_set).copied().collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_across_leaf_sizes(
        local in hash_set_strategy(),
        remote in hash_set_strategy(),
        leaf_a in 1u64..=8u64,
        leaf_b in 1u64..=16u64,
    ) {
        let res_a = reconcile(&local, &remote, leaf_a);
        let res_b = reconcile(&local, &remote, leaf_b);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&res_a.only_local, &expected_only_local);
        prop_assert_eq!(&res_a.only_remote, &expected_only_remote);
        prop_assert!(res_a.rounds >= 1);
        prop_assert!(res_a.only_local.is_disjoint(&res_a.only_remote));

        prop_assert_eq!(res_a.only_local, res_b.only_local);
        prop_assert_eq!(res_a.only_remote, res_b.only_remote);
    }

    #[test]
    fn reconcile_is_idempotent_and_symmetric(
        local in hash_set_strategy(),
        remote in hash_set_strategy(),
        leaf_size in 1u64..=8u64,
    ) {
        let self_rec = reconcile(&local, &local, leaf_size);
        prop_assert!(self_rec.only_local.is_empty());
        prop_assert!(self_rec.only_remote.is_empty());
        prop_assert_eq!(self_rec.rounds, 1);

        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(forward.only_local, reverse.only_remote);
        prop_assert_eq!(forward.only_remote, reverse.only_local);
    }
}

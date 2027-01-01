//! Property-based tests for `id_sync::pio` Private Interest Overlap and RBSR reconciliation (Refs #21531).

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn bind_hash_deterministic_and_length_prefixed_against_concatenation_collision(
        prefix in "[a-z]{1,6}",
        middle in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, read_cap_hash(&cap_a));

        let interest_left = Interest {
            namespace: prefix.clone(),
            topic: format!("{middle}{suffix}"),
        };
        let interest_right = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix,
        };

        let h1 = bind_hash(&interest_left, &cap_hash_a);
        let h2 = bind_hash(&interest_left, &cap_hash_a);
        prop_assert_eq!(h1, h2);

        // Distinct (namespace, topic) splits with identical concatenation must not collide.
        prop_assert_ne!(h1, bind_hash(&interest_right, &cap_hash_a));

        // Distinct capabilities over the same interest produce distinct bind hashes.
        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(h1, bind_hash(&interest_left, &cap_hash_b));
        }
    }

    #[test]
    fn overlap_is_symmetric_deduplicated_sorted_and_epoch_scoped(
        mine_raw in prop::collection::vec((arb_label(), arb_label(), prop::collection::vec(any::<u8>(), 1..16)), 0..10),
        theirs_raw in prop::collection::vec((arb_label(), arb_label(), prop::collection::vec(any::<u8>(), 1..16)), 0..10),
        epoch in 0u64..1_000,
    ) {
        let mine: Vec<(Interest, [u8; 32])> = mine_raw
            .into_iter()
            .map(|(ns, topic, cap)| (Interest { namespace: ns, topic }, read_cap_hash(&cap)))
            .collect();
        let theirs: Vec<(Interest, [u8; 32])> = theirs_raw
            .into_iter()
            .map(|(ns, topic, cap)| (Interest { namespace: ns, topic }, read_cap_hash(&cap)))
            .collect();

        let my_anns: Vec<PioAnnouncement> = mine
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        let their_anns: Vec<PioAnnouncement> = theirs
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        let wrong_epoch_anns: Vec<PioAnnouncement> = theirs
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch.wrapping_add(1)))
            .collect();

        let ab = overlap(&mine, &their_anns, epoch);
        let ba = overlap(&theirs, &my_anns, epoch);
        prop_assert_eq!(&ab, &ba);

        // Output is strictly sorted and deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Announcements from a different epoch never produce overlap.
        prop_assert!(overlap(&mine, &wrong_epoch_anns, epoch).is_empty());

        // Every returned BindHash must belong to both sides' bind sets.
        let my_set: BTreeSet<BindHash> = mine.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let their_set: BTreeSet<BindHash> = theirs.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let expected: Vec<BindHash> = my_set.intersection(&their_set).copied().collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_across_leaf_sizes(
        local in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..=16,
    ) {
        let rec = reconcile(&local, &remote, leaf_size);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_only_local);
        prop_assert_eq!(rec.only_remote, expected_only_remote);
        prop_assert!(rec.rounds >= 1);

        // Identical sets always finish in a single root fingerprint comparison.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    #[test]
    fn reconcile_symmetry_swapping_local_and_remote(
        local in prop::collection::btree_set(any::<[u8; 32]>(), 0..20),
        remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..20),
        leaf_size in 1u64..=12,
    ) {
        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);

        prop_assert_eq!(forward.only_local, reverse.only_remote);
        prop_assert_eq!(forward.only_remote, reverse.only_local);
        prop_assert_eq!(forward.rounds, reverse.rounds);
    }
}

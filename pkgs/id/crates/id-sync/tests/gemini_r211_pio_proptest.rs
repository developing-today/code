//! Property-based tests for `id_sync::pio` (Refs #21531).
//!
//! Covers `read_cap_hash` and `bind_hash` determinism, length-prefixed field
//! boundary separation, capability privacy, `overlap` symmetry/sorting/dedup/
//! epoch scoping, and RBSR `reconcile` exact symmetric-difference correctness,
//! symmetry, single-round identity, and leaf-size invariance.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn ascii_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 0..=16)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

fn entry_set(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    // Entries are full 256-bit hashes, as in production. Deriving them
    // from a single byte (h[15] = b * 73, h[31] = b ^ 0xA5) makes XOR
    // fingerprint collisions systematic -- e.g. {68, 80} and {64, 84}
    // have equal count and XOR -- which violates the documented RBSR
    // assumption in pio.rs that differing ranges do not collide
    // ("the reported difference is the true symmetric difference
    // whenever fingerprints do not collide").
    proptest::collection::btree_set(any::<[u8; 32]>(), 0..=max_len)
}

proptest! {
    #[test]
    fn bind_hash_is_deterministic_and_separates_field_boundaries(
        prefix in ascii_word(),
        middle in proptest::collection::vec(proptest::char::range('a', 'z'), 1..=8)
            .prop_map(|chars| chars.into_iter().collect::<String>()),
        suffix in ascii_word(),
        cap_a in proptest::collection::vec(any::<u8>(), 0..32),
        cap_b in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, read_cap_hash(&cap_a));

        let i1 = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        // Concatenation of namespace + topic is identical, but boundary differs.
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));

        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i1, &cap_hash_b));
        }
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        peer_a in proptest::collection::vec((ascii_word(), ascii_word(), 0u8..4), 0..=12),
        peer_b in proptest::collection::vec((ascii_word(), ascii_word(), 0u8..4), 0..=12),
        epoch in any::<u64>(),
    ) {
        let ints_a: Vec<(Interest, [u8; 32])> = peer_a
            .iter()
            .map(|(ns, tp, c)| {
                (
                    Interest {
                        namespace: ns.clone(),
                        topic: tp.clone(),
                    },
                    read_cap_hash(&[*c]),
                )
            })
            .collect();
        let ints_b: Vec<(Interest, [u8; 32])> = peer_b
            .iter()
            .map(|(ns, tp, c)| {
                (
                    Interest {
                        namespace: ns.clone(),
                        topic: tp.clone(),
                    },
                    read_cap_hash(&[*c]),
                )
            })
            .collect();

        let ann_a: Vec<PioAnnouncement> = ints_a
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let ann_b: Vec<PioAnnouncement> = ints_b
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab: Vec<BindHash> = overlap(&ints_a, &ann_b, epoch);
        let ba: Vec<BindHash> = overlap(&ints_b, &ann_a, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Different epoch yields no overlap.
        let other_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&ints_a, &ann_b, other_epoch).is_empty());
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_and_is_symmetric(
        local in entry_set(32),
        remote in entry_set(32),
        leaf_size in 1u64..=16,
    ) {
        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&forward.only_local, &expected_only_local);
        prop_assert_eq!(&forward.only_remote, &expected_only_remote);
        prop_assert!(forward.rounds >= 1);

        prop_assert_eq!(reverse.only_local, forward.only_remote);
        prop_assert_eq!(reverse.only_remote, forward.only_local);
        prop_assert_eq!(reverse.rounds, forward.rounds);
    }

    #[test]
    fn identical_sets_always_reconcile_in_one_round(
        set in entry_set(32),
        leaf_size in 1u64..=16,
    ) {
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);

        let outcome = reconcile(&set, &set, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn larger_leaf_size_preserves_exact_diff_with_no_more_rounds(
        local in entry_set(32),
        remote in entry_set(32),
        small_leaf in 1u64..=4,
        extra in 0u64..=16,
    ) {
        let big_leaf = small_leaf.saturating_add(extra);
        let fine = reconcile(&local, &remote, small_leaf);
        let coarse = reconcile(&local, &remote, big_leaf);

        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

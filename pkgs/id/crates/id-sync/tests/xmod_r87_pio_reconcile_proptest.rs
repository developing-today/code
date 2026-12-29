//! Property-based integration tests for `id_sync::pio` (Run 87, Refs #4406, #21531).
//!
//! Covers:
//! - `read_cap_hash` and `bind_hash` determinism, capability separation, and
//!   length-prefixed `(namespace, topic)` boundary non-collision.
//! - `overlap` epoch isolation, mutual symmetry between peers, strict sorting,
//!   deduplication, and exact set-intersection equivalence.
//! - `reconcile` exact symmetric difference across arbitrary 256-bit hash sets,
//!   symmetry of `(only_local, only_remote, rounds)`, identical-set 1-round
//!   termination, and `leaf_size == 0` termination at 256-bit shared prefixes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_.-]{0,12}", "[a-z0-9_.-]{0,12}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

fn entry_set_strategy(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..=max_len)
}

proptest! {
    #[test]
    fn bind_hash_length_prefix_and_capability_separation(
        cap_a in prop::collection::vec(any::<u8>(), 0..64),
        cap_b in prop::collection::vec(any::<u8>(), 0..64),
        prefix in "[a-z0-9]{1,8}",
        mid in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{1,8}",
    ) {
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);
        prop_assert_eq!(hash_a, read_cap_hash(&cap_a));

        // Shifting `mid` across the namespace/topic boundary must change the bind hash.
        let left_split = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let right_split = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        let h_left = bind_hash(&left_split, &hash_a);
        let h_right = bind_hash(&right_split, &hash_a);
        prop_assert_eq!(h_left, bind_hash(&left_split, &hash_a));
        prop_assert_ne!(h_left, h_right);

        if cap_a != cap_b {
            prop_assert_ne!(hash_a, hash_b);
            prop_assert_ne!(bind_hash(&left_split, &hash_a), bind_hash(&left_split, &hash_b));
        }
    }

    #[test]
    fn overlap_is_symmetric_epoch_isolated_sorted_and_deduped(
        alice in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 0..16)), 0..12),
        bob in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 0..16)), 0..12),
        epoch in any::<u64>(),
    ) {
        let alice_pairs: Vec<(Interest, [u8; 32])> = alice
            .into_iter()
            .map(|(interest, cap)| (interest, read_cap_hash(&cap)))
            .collect();
        let bob_pairs: Vec<(Interest, [u8; 32])> = bob
            .into_iter()
            .map(|(interest, cap)| (interest, read_cap_hash(&cap)))
            .collect();

        let other_epoch = epoch.wrapping_add(1);

        // Include both matching-epoch announcements (duplicated) and stale-epoch noise.
        let mut bob_anns: Vec<PioAnnouncement> = bob_pairs
            .iter()
            .flat_map(|(interest, cap)| {
                [
                    PioAnnouncement::new(interest, cap, epoch),
                    PioAnnouncement::new(interest, cap, epoch),
                    PioAnnouncement::new(interest, cap, other_epoch),
                ]
            })
            .collect();
        // Also inject alice's own interests under another epoch to verify epoch isolation.
        for (interest, cap) in &alice_pairs {
            bob_anns.push(PioAnnouncement::new(interest, cap, other_epoch));
        }

        let alice_anns: Vec<PioAnnouncement> = alice_pairs
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();

        let ab = overlap(&alice_pairs, &bob_anns, epoch);
        let ba = overlap(&bob_pairs, &alice_anns, epoch);

        // Symmetry between peers.
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        prop_assert!(ab.windows(2).all(|pair| pair[0] < pair[1]));

        // Exact oracle match against set intersection of bind hashes.
        let alice_binds: BTreeSet<BindHash> = alice_pairs
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let bob_binds: BTreeSet<BindHash> = bob_pairs
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let expected: Vec<BindHash> = alice_binds.intersection(&bob_binds).copied().collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_and_is_symmetric(
        shared in entry_set_strategy(12),
        local_extra in entry_set_strategy(12),
        remote_extra in entry_set_strategy(12),
        leaf_size in 0u64..=32,
    ) {
        let local: BTreeSet<[u8; 32]> = shared.union(&local_extra).copied().collect();
        let remote: BTreeSet<[u8; 32]> = shared.union(&remote_extra).copied().collect();

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);

        prop_assert_eq!(&forward.only_local, &expected_only_local);
        prop_assert_eq!(&forward.only_remote, &expected_only_remote);
        prop_assert!(forward.only_local.is_disjoint(&forward.only_remote));

        // Swapping local and remote swaps only_local/only_remote and preserves rounds.
        prop_assert_eq!(&reverse.only_local, &forward.only_remote);
        prop_assert_eq!(&reverse.only_remote, &forward.only_local);
        prop_assert_eq!(reverse.rounds, forward.rounds);

        if local == remote {
            prop_assert_eq!(forward.rounds, 1);
        } else {
            prop_assert!(forward.rounds >= 1);
        }
    }

    #[test]
    fn reconcile_handles_255_bit_shared_prefix_even_with_zero_leaf_size(
        base in any::<[u8; 32]>(),
        leaf_size in 0u64..=4,
    ) {
        let mut flipped = base;
        flipped[31] ^= 1;

        let local = BTreeSet::from([base]);
        let remote = BTreeSet::from([flipped]);

        let outcome = reconcile(&local, &remote, leaf_size);
        prop_assert_eq!(outcome.only_local, local);
        prop_assert_eq!(outcome.only_remote, remote);
        prop_assert!(outcome.rounds >= 1);
    }
}

#[test]
fn fingerprint_empty_and_empty_reconcile_invariants() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);

    let empty = BTreeSet::new();
    let outcome = reconcile(&empty, &empty, 0);
    assert!(outcome.only_local.is_empty());
    assert!(outcome.only_remote.is_empty());
    assert_eq!(outcome.rounds, 1);
}

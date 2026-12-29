//! Property-based tests for `id_sync::pio` (Run 154, Refs #21531).
//!
//! Covers `read_cap_hash` and `bind_hash` determinism, length-prefixed
//! domain separation, `overlap` exactness/dedup/sorting/epoch-scoping and
//! two-party symmetry, and RBSR `reconcile` exact symmetric difference,
//! antisymmetry, single-round identity, and `leaf_size` round monotonicity.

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

fn arb_hash_set(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    proptest::collection::btree_set(
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(a, b, c)| {
            let mut h = [0_u8; 32];
            h[0] = a;
            h[1] = b;
            h[31] = c;
            h
        }),
        0..=max_len,
    )
}

proptest! {
    #[test]
    fn prop_read_cap_hash_and_bind_hash_deterministic_and_boundary_safe(
        cap_a in proptest::collection::vec(any::<u8>(), 0..=64),
        cap_b in proptest::collection::vec(any::<u8>(), 0..=64),
        prefix in "[a-z]{0,8}",
        mid in "[a-z]{1,4}",
        suffix in "[a-z]{0,8}",
    ) {
        let ha = read_cap_hash(&cap_a);
        prop_assert_eq!(ha, read_cap_hash(&cap_a));
        if cap_a != cap_b {
            prop_assert_ne!(ha, read_cap_hash(&cap_b));
        }

        let left = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        let bl = bind_hash(&left, &ha);
        prop_assert_eq!(bl, bind_hash(&left, &ha));
        prop_assert_ne!(bl, bind_hash(&right, &ha));
    }

    #[test]
    fn prop_overlap_exact_sorted_deduped_and_symmetric(
        peer_a in proptest::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=12),
        peer_b in proptest::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=12),
        epoch in 0_u64..=1_000,
        other_epoch in 1_001_u64..=2_000,
    ) {
        let mut ann_b: Vec<PioAnnouncement> = peer_b
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();
        // Mix in stale-epoch announcements that must be ignored.
        for (interest, cap) in &peer_a {
            ann_b.push(PioAnnouncement::new(interest, cap, other_epoch));
        }
        let ann_a: Vec<PioAnnouncement> = peer_a
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch))
            .collect();

        let ab = overlap(&peer_a, &ann_b, epoch);
        let ba = overlap(&peer_b, &ann_a, epoch);

        // Strictly sorted and deduplicated.
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));
        // Two-party symmetry.
        prop_assert_eq!(&ab, &ba);

        // Exact set intersection of bind hashes at `epoch`.
        let set_a: BTreeSet<BindHash> = peer_a.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let set_b: BTreeSet<BindHash> = peer_b.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let expected: Vec<BindHash> = set_a.intersection(&set_b).copied().collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn prop_reconcile_exact_symmetric_difference_and_antisymmetry(
        local in arb_hash_set(32),
        remote in arb_hash_set(32),
        leaf_size in 0_u64..=32,
    ) {
        let ab = reconcile(&local, &remote, leaf_size);
        let ba = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&ab.only_local, &expected_only_local);
        prop_assert_eq!(&ab.only_remote, &expected_only_remote);
        prop_assert!(ab.rounds >= 1);

        // Antisymmetry.
        prop_assert_eq!(&ba.only_local, &ab.only_remote);
        prop_assert_eq!(&ba.only_remote, &ab.only_local);
        prop_assert_eq!(ba.rounds, ab.rounds);

        // Identical sets reconcile in exactly 1 round.
        if local == remote {
            prop_assert!(ab.only_local.is_empty());
            prop_assert!(ab.only_remote.is_empty());
            prop_assert_eq!(ab.rounds, 1);
        }
    }

    #[test]
    fn prop_reconcile_larger_leaf_size_never_costs_more_rounds(
        local in arb_hash_set(40),
        remote in arb_hash_set(40),
        small_leaf in 1_u64..=8,
        extra_leaf in 0_u64..=32,
    ) {
        let big_leaf = small_leaf + extra_leaf;
        let fine = reconcile(&local, &remote, small_leaf);
        let coarse = reconcile(&local, &remote, big_leaf);

        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

#[test]
fn fingerprint_empty_constant_is_zeroed() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);
}

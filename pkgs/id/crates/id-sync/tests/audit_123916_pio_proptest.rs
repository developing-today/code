//! Property-based tests for `id_sync::pio` (WGPS Private Interest Overlap
//! and range-based set reconciliation).
//!
//! Producer batch: Run 152 (`id-sync-audit-123916-pio-v1`, seed `0259b10b3393b408`).
//! Refs #21531.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_\-/]{0,24}", "[a-z0-9_\-/]{0,24}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn arb_hash32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_hash_set(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(arb_hash32(), 0..=max_len)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn read_cap_hash_is_deterministic_and_bit_sensitive(
        cap in prop::collection::vec(any::<u8>(), 1..=64),
        flip_idx_raw in any::<usize>(),
        flip_bit in 0u8..8u8,
        extra in any::<u8>(),
    ) {
        let h1 = read_cap_hash(&cap);
        let h2 = read_cap_hash(&cap);
        prop_assert_eq!(h1, h2);

        let mut flipped = cap.clone();
        let idx = flip_idx_raw % flipped.len();
        flipped[idx] ^= 1u8 << flip_bit;
        prop_assert_ne!(h1, read_cap_hash(&flipped));

        let mut extended = cap;
        extended.push(extra);
        prop_assert_ne!(h1, read_cap_hash(&extended));
    }

    #[test]
    fn bind_hash_length_prefixes_fields_and_mixes_capability(
        combined in "[a-z0-9]{2,32}",
        split_a_raw in any::<usize>(),
        split_b_raw in any::<usize>(),
        cap1 in arb_hash32(),
        cap2 in arb_hash32(),
    ) {
        let len = combined.len();
        let a = split_a_raw % (len + 1);
        let mut b = split_b_raw % (len + 1);
        if a == b {
            b = (a + 1) % (len + 1);
        }

        let int_a = Interest {
            namespace: combined[..a].to_string(),
            topic: combined[a..].to_string(),
        };
        let int_b = Interest {
            namespace: combined[..b].to_string(),
            topic: combined[b..].to_string(),
        };

        let bh_a1 = bind_hash(&int_a, &cap1);
        let bh_a2 = bind_hash(&int_a, &cap1);
        prop_assert_eq!(bh_a1, bh_a2);

        // Distinct (namespace, topic) splits of identical concatenation must not collide.
        prop_assert_ne!(bh_a1, bind_hash(&int_b, &cap1));

        // Distinct capability hashes for the same interest must not collide.
        if cap1 != cap2 {
            prop_assert_ne!(bh_a1, bind_hash(&int_a, &cap2));
        }
    }

    #[test]
    fn overlap_is_sorted_deduplicated_epoch_scoped_and_symmetric(
        alice in prop::collection::vec((arb_interest(), arb_hash32()), 0..=16),
        bob in prop::collection::vec((arb_interest(), arb_hash32()), 0..=16),
        epoch in any::<u64>(),
        stale_delta in 1u64..=100u64,
    ) {
        let stale_epoch = epoch.wrapping_add(stale_delta);

        let alice_ann: Vec<PioAnnouncement> = alice
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let mut bob_ann: Vec<PioAnnouncement> = bob
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        // Mix in stale-epoch announcements for Alice's own interests.
        for (i, c) in &alice {
            bob_ann.push(PioAnnouncement::new(i, c, stale_epoch));
        }

        let ab = overlap(&alice, &bob_ann, epoch);
        let ba = overlap(&bob, &alice_ann, epoch);

        // Strict ascending order implies sorted + deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        prop_assert_eq!(&ab, &ba);

        // Every returned BindHash must belong to both Alice and Bob at `epoch`.
        let alice_set: BTreeSet<BindHash> = alice.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let bob_set: BTreeSet<BindHash> = bob.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let expected: Vec<BindHash> = alice_set.intersection(&bob_set).copied().collect();
        prop_assert_eq!(ab, expected);

        // Querying an unused epoch produces empty overlap when neither side announced there.
        let untouched_epoch = stale_epoch.wrapping_add(1);
        if untouched_epoch != epoch {
            prop_assert!(overlap(&alice, &alice_ann, untouched_epoch).is_empty());
        }
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_and_is_symmetric(
        local in arb_hash_set(24),
        remote in arb_hash_set(24),
        leaf_size in 0u64..=32u64,
    ) {
        let fwd = reconcile(&local, &remote, leaf_size);
        let rev = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&fwd.only_local, &expected_only_local);
        prop_assert_eq!(&fwd.only_remote, &expected_only_remote);
        prop_assert_eq!(fwd.only_local, rev.only_remote);
        prop_assert_eq!(fwd.only_remote, rev.only_local);
        prop_assert_eq!(fwd.rounds, rev.rounds);
        prop_assert!(fwd.rounds >= 1);
    }

    #[test]
    fn reconcile_identical_sets_take_one_round_and_leaf_size_is_monotone(
        local in arb_hash_set(24),
        remote in arb_hash_set(24),
        leaf_a in 0u64..=32u64,
        leaf_b in 0u64..=32u64,
    ) {
        let same = reconcile(&local, &local, leaf_a);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);

        let fine_leaf = leaf_a.min(leaf_b);
        let coarse_leaf = leaf_a.max(leaf_b);
        let fine = reconcile(&local, &remote, fine_leaf);
        let coarse = reconcile(&local, &remote, coarse_leaf);
        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }

    #[test]
    fn reconcile_handles_deep_255_bit_shared_prefix_without_oob(
        prefix_bytes in prop::array::uniform31(any::<u8>()),
        tail_byte in any::<u8>(),
        leaf_size in 0u64..=2u64,
    ) {
        let mut a = [0u8; 32];
        a[..31].copy_from_slice(&prefix_bytes);
        a[31] = tail_byte;

        let mut b = a;
        b[31] = tail_byte ^ 1u8;

        let mut c = a;
        c[31] = tail_byte ^ 2u8;

        let local = BTreeSet::from([a, b]);
        let remote = BTreeSet::from([a, c]);

        let out = reconcile(&local, &remote, leaf_size);
        prop_assert_eq!(out.only_local, BTreeSet::from([b]));
        prop_assert_eq!(out.only_remote, BTreeSet::from([c]));
        prop_assert!(out.rounds >= 1);
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
    }
}

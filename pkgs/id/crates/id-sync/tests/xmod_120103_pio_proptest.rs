//! Property-based audit tests for `id_sync::pio` (#21531).
//!
//! Verifies Private Interest Overlap (PIO) length-prefixed concatenation
//! resistance, capability binding, `overlap()` symmetry, sorted deduplication,
//! and epoch isolation, plus Range-Based Set Reconciliation (`reconcile()`)
//! exact symmetric-difference correctness, anti-symmetry, convergence,
//! identical-set single-round cost, round-count monotonicity in `leaf_size`,
//! and deep 255-bit shared-prefix termination with `leaf_size == 0`.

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

fn arb_entry_set() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..=24)
}

proptest! {
    /// Length-prefixed `bind_hash` prevents concatenation ambiguity across
    /// `(namespace, topic)` splits and separates distinct capabilities.
    #[test]
    fn bind_hash_resists_concatenation_and_binds_capability(
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 0..=32),
        mut cap_b in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        if cap_a == cap_b {
            cap_b.push(0xFF);
        }
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);
        prop_assert_ne!(hash_a, hash_b);

        // ("prefix" + "mid", "suffix") vs ("prefix", "mid" + "suffix")
        let i1 = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        prop_assert_ne!(&i1, &i2);
        prop_assert_ne!(bind_hash(&i1, &hash_a), bind_hash(&i2, &hash_a));

        // Same interest under distinct capabilities yields distinct bind hashes
        let b1 = bind_hash(&i1, &hash_a);
        let b2 = bind_hash(&i1, &hash_b);
        prop_assert_ne!(b1, b2);
        prop_assert_ne!(b1.0, hash_a);
    }

    /// `overlap()` is symmetric between peers at the same epoch, returns a
    /// strictly sorted deduplicated list, ignores announcements from other
    /// epochs, and excludes interests paired with a different capability.
    #[test]
    fn overlap_is_symmetric_sorted_deduped_and_epoch_isolated(
        peer_a in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=10),
        peer_b in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=10),
        shared in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=4),
        epoch in 0_u64..=10_000_u64,
        other_epoch_delta in 1_u64..=100_u64,
    ) {
        let mut all_a = peer_a;
        let mut all_b = peer_b;
        // Inject shared items (duplicated on both sides to verify dedup)
        for item in &shared {
            all_a.push(item.clone());
            all_a.push(item.clone());
            all_b.push(item.clone());
        }

        let other_epoch = epoch.wrapping_add(other_epoch_delta);
        let mut ann_a: Vec<PioAnnouncement> = all_a
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let mut ann_b: Vec<PioAnnouncement> = all_b
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        // Add noise announcements at a different epoch
        for (i, c) in &all_a {
            ann_b.push(PioAnnouncement::new(i, c, other_epoch));
        }
        for (i, c) in &all_b {
            ann_a.push(PioAnnouncement::new(i, c, other_epoch));
        }

        let ab = overlap(&all_a, &ann_b, epoch);
        let ba = overlap(&all_b, &ann_a, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Every shared item's bind hash appears in the overlap
        for (i, c) in &shared {
            let bh: BindHash = bind_hash(i, c);
            prop_assert!(ab.contains(&bh));
        }

        // Querying an unrelated epoch yields no overlap with epoch-only announcements
        let epoch_only_b: Vec<PioAnnouncement> = all_b
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        prop_assert!(overlap(&all_a, &epoch_only_b, other_epoch).is_empty());
    }

    /// `reconcile()` computes the exact symmetric difference for arbitrary
    /// sets and `leaf_size`, is anti-symmetric with identical round count,
    /// converges both sets to their union, and costs exactly 1 round on
    /// identical sets.
    #[test]
    fn reconcile_exact_symmetric_diff_antisymmetry_and_convergence(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        leaf_size in prop_oneof![Just(0_u64), 1_u64..=8_u64, Just(64_u64), Just(u64::MAX)],
    ) {
        let rec = reconcile(&local, &remote, leaf_size);
        let rev = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_only_local);
        prop_assert_eq!(&rec.only_remote, &expected_only_remote);
        prop_assert!(rec.only_local.is_disjoint(&rec.only_remote));
        prop_assert!(rec.rounds >= 1);

        // Anti-symmetry: swapping local and remote swaps diffs and preserves rounds
        prop_assert_eq!(&rev.only_local, &rec.only_remote);
        prop_assert_eq!(&rev.only_remote, &rec.only_local);
        prop_assert_eq!(rev.rounds, rec.rounds);

        // Applying diffs converges both sides to the exact union
        let merged_local: BTreeSet<[u8; 32]> = local.union(&rec.only_remote).copied().collect();
        let merged_remote: BTreeSet<[u8; 32]> = remote.union(&rec.only_local).copied().collect();
        let expected_union: BTreeSet<[u8; 32]> = local.union(&remote).copied().collect();
        prop_assert_eq!(&merged_local, &expected_union);
        prop_assert_eq!(&merged_remote, &expected_union);

        // Identical sets always finish in 1 root fingerprint round
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    /// Increasing `leaf_size` never increases the number of fingerprint rounds
    /// required by `reconcile()`.
    #[test]
    fn reconcile_rounds_monotone_in_leaf_size(
        local in arb_entry_set(),
        remote in arb_entry_set(),
        small_leaf in 0_u64..=4_u64,
        delta in 0_u64..=16_u64,
    ) {
        let large_leaf = small_leaf.saturating_add(delta);
        let r_small = reconcile(&local, &remote, small_leaf);
        let r_large = reconcile(&local, &remote, large_leaf);
        prop_assert_eq!(r_small.only_local, r_large.only_local);
        prop_assert_eq!(r_small.only_remote, r_large.only_remote);
        prop_assert!(r_large.rounds <= r_small.rounds);
    }
}

#[test]
fn deep_255_bit_shared_prefix_and_empty_fingerprint_contracts() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);

    // Two entries differing ONLY in the very last bit (bit 255) with leaf_size = 0
    // force recursion all the way to depth 256 without out-of-bounds indexing.
    let a = [0xAA_u8; 32];
    let mut b = a;
    b[31] ^= 0x01;

    let mut local = BTreeSet::new();
    local.insert(a);
    let mut remote = BTreeSet::new();
    remote.insert(b);

    let rec = reconcile(&local, &remote, 0);
    assert_eq!(rec.only_local, local);
    assert_eq!(rec.only_remote, remote);
    assert!(rec.rounds > 1);
}

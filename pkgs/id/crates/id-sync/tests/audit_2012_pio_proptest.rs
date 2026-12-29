//! Property-based tests for `id_sync::pio`.
//!
//! Covers `read_cap_hash` and `bind_hash` determinism, length-prefixed framing
//! (no concatenation collisions), `PioAnnouncement` / `overlap` epoch scoping,
//! symmetry, sorting, and deduplication, and `reconcile` exact symmetric
//! difference, symmetry, and deep-prefix convergence across leaf sizes.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_hash32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9._-]{0,16}", "[a-z0-9._-]{0,16}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

proptest! {
    #[test]
    fn bind_hash_is_deterministic_and_free_of_concatenation_collisions(
        a in "[a-z]{1,8}",
        b in "[a-z]{1,8}",
        c in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 0..32),
        extra_cap_byte in any::<u8>(),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, read_cap_hash(&cap_a));

        let mut cap_b = cap_a;
        cap_b.push(extra_cap_byte);
        let cap_hash_b = read_cap_hash(&cap_b);
        prop_assert_ne!(cap_hash_a, cap_hash_b);

        // Length-prefixed framing prevents (a + b, c) from colliding with (a, b + c).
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

        // Same interest under a different read capability produces a different bind hash.
        prop_assert_ne!(h_left, bind_hash(&left, &cap_hash_b));
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        alice_raw in prop::collection::vec((arb_interest(), arb_hash32()), 0..12),
        bob_raw in prop::collection::vec((arb_interest(), arb_hash32()), 0..12),
        shared_raw in prop::collection::vec((arb_interest(), arb_hash32()), 0..6),
        epoch in 0u64..10_000u64,
    ) {
        let mut alice = alice_raw;
        let mut bob = bob_raw;
        alice.extend(shared_raw.iter().cloned());
        bob.extend(shared_raw);

        let alice_anns: Vec<PioAnnouncement> = alice
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let bob_anns: Vec<PioAnnouncement> = bob
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&alice, &bob_anns, epoch);
        let ba = overlap(&bob, &alice_anns, epoch);
        prop_assert_eq!(&ab, &ba);

        // Result is strictly sorted and deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Announcements from a different epoch never match.
        let other_epoch = epoch.wrapping_add(1);
        let bob_other: Vec<PioAnnouncement> = bob
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, other_epoch))
            .collect();
        prop_assert!(overlap(&alice, &bob_other, epoch).is_empty());
    }

    #[test]
    fn reconcile_returns_exact_symmetric_difference_and_is_symmetric(
        local_vec in prop::collection::vec(arb_hash32(), 0..24),
        remote_vec in prop::collection::vec(arb_hash32(), 0..24),
        leaf_size in 0u64..16u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let fwd = reconcile(&local, &remote, leaf_size);
        let rev = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&fwd.only_local, &expected_only_local);
        prop_assert_eq!(&fwd.only_remote, &expected_only_remote);
        prop_assert!(fwd.rounds >= 1);

        // Symmetry: swapping local and remote swaps only_local/only_remote with equal rounds.
        prop_assert_eq!(&rev.only_local, &fwd.only_remote);
        prop_assert_eq!(&rev.only_remote, &fwd.only_local);
        prop_assert_eq!(rev.rounds, fwd.rounds);

        // Equal sets always finish in a single root fingerprint round.
        let eq = reconcile(&local, &local, leaf_size);
        prop_assert!(eq.only_local.is_empty());
        prop_assert!(eq.only_remote.is_empty());
        prop_assert_eq!(eq.rounds, 1);
    }

    #[test]
    fn reconcile_splits_deep_shared_prefix_without_losing_entries(
        base in arb_hash32(),
        leaf_size in 0u64..=2u64,
    ) {
        let mut flipped = base;
        flipped[31] ^= 0x01;

        let mut local = BTreeSet::new();
        local.insert(base);
        let mut remote = BTreeSet::new();
        remote.insert(flipped);

        let rec = reconcile(&local, &remote, leaf_size);
        prop_assert_eq!(rec.only_local, local);
        prop_assert_eq!(rec.only_remote, remote);
        prop_assert!(rec.rounds >= 1);
    }
}

#[test]
fn empty_fingerprint_and_bind_hash_constants_are_consistent() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
    let b = BindHash([7u8; 32]);
    assert_eq!(b.0, [7u8; 32]);
}

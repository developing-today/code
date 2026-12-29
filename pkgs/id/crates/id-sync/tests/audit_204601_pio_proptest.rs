//! Property-based tests for `id_sync::pio` (Run 160 audit).
//!
//! Covers `read_cap_hash` and `bind_hash` determinism, domain/boundary
//! separation, epoch-scoped symmetric `overlap`, and exact RBSR set
//! reconciliation (`reconcile`) invariants including antisymmetry,
//! single-round equality, and leaf-size round monotonicity. Refs #21531.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{1,12}", "[a-z0-9_-]{1,12}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

#[test]
fn empty_fingerprint_constant_is_zero() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
}

proptest! {
    #[test]
    fn bind_hash_deterministic_and_boundary_separated(
        prefix in "[a-z]{1,6}",
        middle in "[a-z]{1,4}",
        suffix in "[a-z]{1,6}",
        cap_a in prop::collection::vec(any::<u8>(), 1..=32),
        cap_b in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_eq!(cap_hash_a, read_cap_hash(&cap_a));

        let left = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        // Shifting characters across the namespace/topic boundary must change bind_hash.
        prop_assert_ne!(bind_hash(&left, &cap_hash_a), bind_hash(&right, &cap_hash_a));
        prop_assert_eq!(bind_hash(&left, &cap_hash_a), bind_hash(&left, &cap_hash_a));

        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(bind_hash(&left, &cap_hash_a), bind_hash(&left, &cap_hash_b));
        }
    }

    #[test]
    fn overlap_is_epoch_scoped_sorted_deduplicated_and_symmetric(
        alice_raw in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=8),
        bob_raw in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..=8),
        epoch in 0u64..=100,
    ) {
        let alice_anns: Vec<PioAnnouncement> = alice_raw
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let mut bob_anns: Vec<PioAnnouncement> = bob_raw
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        // Add a stale-epoch announcement that must never match `epoch`.
        if let Some((i, c)) = alice_raw.first() {
            bob_anns.push(PioAnnouncement::new(i, c, epoch.wrapping_add(1)));
        }

        let ab = overlap(&alice_raw, &bob_anns, epoch);
        let ba = overlap(&bob_raw, &alice_anns, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));

        // Exact set intersection of bind hashes.
        let set_a: BTreeSet<BindHash> = alice_raw.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let set_b: BTreeSet<BindHash> = bob_raw.iter().map(|(i, c)| bind_hash(i, c)).collect();
        let expected: Vec<BindHash> = set_a.intersection(&set_b).copied().collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        leaf_size in 1u64..=12,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_local);
        prop_assert_eq!(&rec.only_remote, &expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Identical sets always terminate in a single root fingerprint comparison.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);

        // Antisymmetry: swapping local and remote swaps differences with equal round count.
        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, rec.only_remote);
        prop_assert_eq!(swapped.only_remote, rec.only_local);
        prop_assert_eq!(swapped.rounds, rec.rounds);
    }

    #[test]
    fn larger_leaf_size_never_increases_rounds(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        fine_leaf in 1u64..=8,
        extra in 1u64..=16,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();
        let fine = reconcile(&local, &remote, fine_leaf);
        let coarse = reconcile(&local, &remote, fine_leaf + extra);
        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
    }
}

//! Property-based tests for `id_sync::pio` (WGPS Confidential Sync PIO + RBSR).
//!
//! Covers bind-hash domain separation, capability isolation, epoch-scoped
//! symmetric overlap, and range-based set reconciliation invariants including
//! the `leaf_size == 0` depth-256 termination boundary.
//!
//! Refs #21531

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_./-]{0,24}", "[a-z0-9_./-]{0,24}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn arb_entry_set(max_len: usize) -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
    prop::collection::btree_set(arb_bytes32(), 0..=max_len)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn read_cap_hash_is_deterministic_and_injective(
        cap_a in prop::collection::vec(any::<u8>(), 0..=96),
        cap_b in prop::collection::vec(any::<u8>(), 0..=96),
    ) {
        let h_a1 = read_cap_hash(&cap_a);
        let h_a2 = read_cap_hash(&cap_a);
        prop_assert_eq!(h_a1, h_a2);

        let h_b = read_cap_hash(&cap_b);
        if cap_a == cap_b {
            prop_assert_eq!(h_a1, h_b);
        } else {
            prop_assert_ne!(h_a1, h_b);
        }
    }

    #[test]
    fn bind_hash_separates_field_boundaries_and_capabilities(
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        cap_a in arb_bytes32(),
        cap_b in arb_bytes32(),
        epoch in any::<u64>(),
    ) {
        let left = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let right = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };

        let bh_left = bind_hash(&left, &cap_a);
        let bh_right = bind_hash(&right, &cap_a);
        prop_assert_ne!(bh_left, bh_right);
        prop_assert_ne!(bh_left.0, cap_a);

        let ann = PioAnnouncement::new(&left, &cap_a, epoch);
        prop_assert_eq!(ann.bind, bh_left);
        prop_assert_eq!(ann.epoch, epoch);

        if cap_a != cap_b {
            prop_assert_ne!(bh_left, bind_hash(&left, &cap_b));
        }
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduped_and_epoch_scoped(
        local_items in prop::collection::vec((arb_interest(), arb_bytes32()), 0..=12),
        remote_items in prop::collection::vec((arb_interest(), arb_bytes32()), 0..=12),
        target_epoch in any::<u64>(),
        stale_delta in 1u64..=100,
    ) {
        let stale_epoch = target_epoch.wrapping_add(stale_delta);

        let mut remote_announcements: Vec<PioAnnouncement> = remote_items
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, target_epoch))
            .collect();
        // Inject duplicates and off-epoch noise that must be ignored or deduplicated.
        if let Some(first) = remote_announcements.first().copied() {
            remote_announcements.push(first);
        }
        for (interest, cap) in &local_items {
            remote_announcements.push(PioAnnouncement::new(interest, cap, stale_epoch));
        }

        let local_announcements: Vec<PioAnnouncement> = local_items
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, target_epoch))
            .collect();

        let from_local = overlap(&local_items, &remote_announcements, target_epoch);
        let from_remote = overlap(&remote_items, &local_announcements, target_epoch);

        prop_assert_eq!(&from_local, &from_remote);

        // Strictly sorted and deduplicated.
        for pair in from_local.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Exact set intersection of bind hashes at `target_epoch`.
        let local_set: BTreeSet<BindHash> = local_items
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let remote_set: BTreeSet<BindHash> = remote_items
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let expected: Vec<BindHash> = local_set.intersection(&remote_set).copied().collect();
        prop_assert_eq!(from_local, expected);
    }

    #[test]
    fn reconcile_returns_exact_symmetric_difference_and_is_symmetric(
        local in arb_entry_set(24),
        remote in arb_entry_set(24),
        leaf_size in 1u64..=64,
    ) {
        let forward = reconcile(&local, &remote, leaf_size);
        let reverse = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&forward.only_local, &expected_only_local);
        prop_assert_eq!(&forward.only_remote, &expected_only_remote);
        prop_assert_eq!(&reverse.only_local, &expected_only_remote);
        prop_assert_eq!(&reverse.only_remote, &expected_only_local);
        prop_assert_eq!(forward.rounds, reverse.rounds);
        prop_assert!(forward.rounds >= 1);

        // Applying diffs converges both sides to the exact union.
        let mut converged_local = local.clone();
        converged_local.extend(&forward.only_remote);
        let mut converged_remote = remote.clone();
        converged_remote.extend(&forward.only_local);
        prop_assert_eq!(converged_local, converged_remote);
    }

    #[test]
    fn reconcile_identical_sets_always_take_one_round(
        entries in arb_entry_set(24),
        leaf_size in prop_oneof![Just(0u64), 1u64..=64, Just(u64::MAX)],
    ) {
        let outcome = reconcile(&entries, &entries, leaf_size);
        prop_assert!(outcome.only_local.is_empty());
        prop_assert!(outcome.only_remote.is_empty());
        prop_assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn reconcile_leaf_size_zero_terminates_at_depth_256_without_panic(
        local in arb_entry_set(3),
        remote in arb_entry_set(3),
    ) {
        let outcome = reconcile(&local, &remote, 0);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(outcome.only_local, expected_only_local);
        prop_assert_eq!(outcome.only_remote, expected_only_remote);
        prop_assert!(outcome.rounds >= 1);
    }

    #[test]
    fn reconcile_coarser_leaf_size_never_increases_rounds(
        local in arb_entry_set(24),
        remote in arb_entry_set(24),
        small_leaf in 1u64..=32,
        extra in 0u64..=64,
    ) {
        let large_leaf = small_leaf.saturating_add(extra);
        let fine = reconcile(&local, &remote, small_leaf);
        let coarse = reconcile(&local, &remote, large_leaf);

        prop_assert_eq!(fine.only_local, coarse.only_local);
        prop_assert_eq!(fine.only_remote, coarse.only_remote);
        prop_assert!(coarse.rounds <= fine.rounds);
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
    }
}

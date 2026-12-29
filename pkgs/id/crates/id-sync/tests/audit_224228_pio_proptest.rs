#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::pio`.
//!
//! Run 186 (`Gemini`, `2026-12-29T22:42:28Z`, seed `10cda1227e3baeeb`).
//! Refs #21531.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9._-]{1,16}", "[a-z0-9._-]{1,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    #[test]
    fn read_cap_hash_and_bind_hash_deterministic_and_domain_separated(
        cap_a in prop::collection::vec(any::<u8>(), 0..=64),
        cap_b in prop::collection::vec(any::<u8>(), 0..=64),
        prefix in "[a-z]{1,8}",
        middle in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
    ) {
        let h_a1 = read_cap_hash(&cap_a);
        let h_a2 = read_cap_hash(&cap_a);
        prop_assert_eq!(h_a1, h_a2);

        if cap_a != cap_b {
            prop_assert_ne!(h_a1, read_cap_hash(&cap_b));
        }

        // Length-prefixing prevents concatenation ambiguity between namespace and topic.
        let i1 = Interest {
            namespace: format!("{prefix}{middle}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{middle}{suffix}"),
        };
        let b1 = bind_hash(&i1, &h_a1);
        let b2 = bind_hash(&i2, &h_a1);
        prop_assert_eq!(b1, bind_hash(&i1, &h_a1));
        prop_assert_ne!(b1, b2);
    }

    #[test]
    fn overlap_filters_epoch_and_deduplicates(
        my_items in prop::collection::vec((interest_strategy(), prop::array::uniform32(any::<u8>())), 0..=12),
        extra_binds in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=8),
        epoch in 0u64..1_000_000u64,
        wrong_epoch_delta in 1u64..100u64,
    ) {
        let wrong_epoch = epoch.wrapping_add(wrong_epoch_delta);
        prop_assume!(wrong_epoch != epoch);

        let mut expected = BTreeSet::new();
        let mut announcements = Vec::new();

        for (idx, (interest, cap_hash)) in my_items.iter().enumerate() {
            let bind = bind_hash(interest, cap_hash);
            if idx % 2 == 0 {
                // Present in target epoch (and duplicated to verify deduplication).
                expected.insert(bind);
                announcements.push(PioAnnouncement::new(bind, epoch));
                announcements.push(PioAnnouncement::new(bind, epoch));
            } else {
                // Present only in a different epoch; must be ignored.
                announcements.push(PioAnnouncement::new(bind, wrong_epoch));
            }
        }

        for raw in extra_binds {
            let bind = BindHash(raw);
            if !my_items.iter().any(|(i, c)| bind_hash(i, c) == bind) {
                announcements.push(PioAnnouncement::new(bind, epoch));
            }
        }

        let found = overlap(&my_items, &announcements, epoch);
        let found_set: BTreeSet<BindHash> = found.iter().copied().collect();
        prop_assert_eq!(found.len(), found_set.len());
        prop_assert_eq!(found_set, expected);
    }

    #[test]
    fn reconcile_exact_symmetric_difference_and_symmetry(
        local_vec in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=32),
        remote_vec in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=32),
        leaf_size in 1u64..=16u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec_lr = reconcile(&local, &remote, leaf_size);
        let rec_rl = reconcile(&remote, &local, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec_lr.only_local, &expected_only_local);
        prop_assert_eq!(&rec_lr.only_remote, &expected_only_remote);
        prop_assert!(rec_lr.rounds >= 1);

        // Symmetry between (local, remote) and (remote, local).
        prop_assert_eq!(rec_rl.only_local, rec_lr.only_remote);
        prop_assert_eq!(rec_rl.only_remote, rec_lr.only_local);
        prop_assert_eq!(rec_rl.rounds, rec_lr.rounds);

        // Identical sets always converge in a single round with empty diffs.
        let rec_same = reconcile(&local, &local, leaf_size);
        prop_assert!(rec_same.only_local.is_empty());
        prop_assert!(rec_same.only_remote.is_empty());
        prop_assert_eq!(rec_same.rounds, 1);
    }

    #[test]
    fn reconcile_zero_leaf_size_terminates_and_is_exact(
        local_vec in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=4),
        remote_vec in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..=4),
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, 0);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_only_local);
        prop_assert_eq!(rec.only_remote, expected_only_remote);
        prop_assert!(rec.rounds >= 1);
    }
}

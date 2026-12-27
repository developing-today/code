//! Property-based tests for `id_sync::pio` (Crate Audit 1A, Run 20261227-191339).
//!
//! Covers `read_cap_hash` and `bind_hash` domain/length-prefix separation,
//! `overlap` epoch isolation, symmetry, sorting, and deduplication, and
//! RBSR `reconcile` exact symmetric-difference equivalence across arbitrary
//! sets and `leaf_size` boundaries (including `leaf_size == 0`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn interest_strategy() -> impl Strategy<Value = Interest> {
    ("[a-z0-9/]{0,16}", "[a-z0-9/]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    #[test]
    fn bind_hash_length_prefixing_prevents_concatenation_collisions(
        prefix in "[a-z]{0,8}",
        mid in "[a-z]{1,6}",
        suffix in "[a-z]{0,8}",
        cap in prop::collection::vec(any::<u8>(), 0..=32),
        other_cap in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let cap_h = read_cap_hash(&cap);
        let i1 = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        // Same concatenation, different boundary => distinct bind hashes.
        prop_assert_ne!(bind_hash(&i1, &cap_h), bind_hash(&i2, &cap_h));

        // Same interest under distinct capabilities => distinct bind hashes.
        if cap != other_cap {
            let other_h = read_cap_hash(&other_cap);
            prop_assert_ne!(bind_hash(&i1, &cap_h), bind_hash(&i1, &other_h));
        }
    }

    #[test]
    fn overlap_is_symmetric_sorted_deduplicated_and_epoch_scoped(
        mine in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=12),
        theirs in prop::collection::vec((interest_strategy(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=12),
        epoch in 0u64..=10,
        wrong_epoch_delta in 1u64..=5,
    ) {
        let my_hashed: Vec<(Interest, [u8; 32])> = mine
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();
        let their_hashed: Vec<(Interest, [u8; 32])> = theirs
            .iter()
            .map(|(i, c)| (i.clone(), read_cap_hash(c)))
            .collect();

        let my_anns: Vec<PioAnnouncement> = my_hashed
            .iter()
            .map(|(i, h)| PioAnnouncement::new(i, h, epoch))
            .collect();
        let their_anns: Vec<PioAnnouncement> = their_hashed
            .iter()
            .map(|(i, h)| PioAnnouncement::new(i, h, epoch))
            .collect();

        let ab: Vec<BindHash> = overlap(&my_hashed, &their_anns, epoch);
        let ba: Vec<BindHash> = overlap(&their_hashed, &my_anns, epoch);
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Different epoch yields empty overlap.
        let wrong_epoch = epoch.saturating_add(wrong_epoch_delta);
        prop_assert!(overlap(&my_hashed, &their_anns, wrong_epoch).is_empty());
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_for_any_leaf_size(
        local_bytes in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        remote_bytes in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        leaf_size in 0u64..=8,
    ) {
        let local: BTreeSet<[u8; 32]> = local_bytes.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_bytes.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_only_local);
        prop_assert_eq!(&rec.only_remote, &expected_only_remote);
        prop_assert!(rec.rounds >= 1);

        if local == remote {
            prop_assert_eq!(rec.rounds, 1);
            prop_assert!(rec.only_local.is_empty());
            prop_assert!(rec.only_remote.is_empty());
        }

        // Symmetry: swapping local and remote swaps only_local and only_remote.
        let rev = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(rev.only_local, rec.only_remote);
        prop_assert_eq!(rev.only_remote, rec.only_local);
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
    }
}

//! Property-based integration tests for `id_sync::pio` (Crate Audit 1A).
//!
//! Covers `read_cap_hash` determinism and separation, `bind_hash` length-prefix
//! collision resistance and capability isolation, `overlap` symmetry, epoch
//! isolation, and deduplication, plus `reconcile` exact symmetric-difference
//! invariants across leaf sizes and boundary conditions.

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_/-]{0,16}", "[a-z0-9_/-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `read_cap_hash` is deterministic and separates distinct capability bytes.
    #[test]
    fn read_cap_hash_is_deterministic_and_separating(
        a in prop::collection::vec(any::<u8>(), 0..=64),
        b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let ha = read_cap_hash(&a);
        prop_assert_eq!(ha, read_cap_hash(&a));
        if a != b {
            prop_assert_ne!(ha, read_cap_hash(&b));
        }
    }

    /// `bind_hash` length-prefixes `(namespace, topic)` so concatenation splits
    /// never collide, and distinct capabilities isolate identical interests.
    #[test]
    fn bind_hash_prevents_concatenation_and_capability_collisions(
        left in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        right in "[a-z]{1,8}",
        cap1 in prop::collection::vec(any::<u8>(), 1..=32),
        cap2 in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let ch1 = read_cap_hash(&cap1);
        let ch2 = read_cap_hash(&cap2);

        let split_a = Interest {
            namespace: format!("{left}{mid}"),
            topic: right.clone(),
        };
        let split_b = Interest {
            namespace: left,
            topic: format!("{mid}{right}"),
        };
        prop_assert_ne!(bind_hash(&split_a, &ch1), bind_hash(&split_b, &ch1));

        if cap1 != cap2 {
            prop_assert_ne!(bind_hash(&split_a, &ch1), bind_hash(&split_a, &ch2));
        }
    }

    /// `overlap` is symmetric, sorted, deduplicated, and strictly scoped to the
    /// requested epoch.
    #[test]
    fn overlap_is_symmetric_deduplicated_and_epoch_scoped(
        epoch in any::<u64>(),
        mine in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=16),
        theirs in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..=16)), 0..=16),
    ) {
        let my_pairs: Vec<(Interest, [u8; 32])> = mine
            .into_iter()
            .map(|(i, c)| (i, read_cap_hash(&c)))
            .collect();
        let their_pairs: Vec<(Interest, [u8; 32])> = theirs
            .into_iter()
            .map(|(i, c)| (i, read_cap_hash(&c)))
            .collect();

        let my_ann: Vec<PioAnnouncement> = my_pairs
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let their_ann: Vec<PioAnnouncement> = their_pairs
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&my_pairs, &their_ann, epoch);
        let ba = overlap(&their_pairs, &my_ann, epoch);
        prop_assert_eq!(&ab, &ba);

        // Output is strictly sorted and deduplicated.
        for window in ab.windows(2) {
            prop_assert!(window[0] < window[1]);
        }

        // Reference set intersection matches.
        let set_a: BTreeSet<BindHash> = my_pairs
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .collect();
        let set_b: BTreeSet<BindHash> = their_pairs
            .iter()
            .map(|(i, c)| bind_hash(i, c))
            .collect();
        let expected: Vec<BindHash> = set_a.intersection(&set_b).copied().collect();
        prop_assert_eq!(&ab, &expected);

        // Different epoch yields empty overlap.
        let other_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&my_pairs, &their_ann, other_epoch).is_empty());
    }

    /// `reconcile` computes the exact symmetric difference across arbitrary
    /// entry sets and `leaf_size` settings, terminates in 1 round on equal sets,
    /// and is symmetric between local and remote.
    #[test]
    fn reconcile_computes_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        leaf_size in prop_oneof![
            Just(0_u64),
            Just(1_u64),
            Just(2_u64),
            Just(4_u64),
            Just(16_u64),
            Just(u64::MAX),
        ],
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let expected_only_local: BTreeSet<[u8; 32]> =
            local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> =
            remote.difference(&local).copied().collect();

        let forward = reconcile(&local, &remote, leaf_size);
        prop_assert_eq!(&forward.only_local, &expected_only_local);
        prop_assert_eq!(&forward.only_remote, &expected_only_remote);
        prop_assert!(forward.only_local.is_disjoint(&forward.only_remote));
        prop_assert!(forward.rounds >= 1);

        let reverse = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(&reverse.only_local, &forward.only_remote);
        prop_assert_eq!(&reverse.only_remote, &forward.only_local);
        prop_assert_eq!(reverse.rounds, forward.rounds);

        // Identical sets always finish in a single root fingerprint comparison.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);

        // Sanity check on Fingerprint::EMPTY constant.
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);
    }
}

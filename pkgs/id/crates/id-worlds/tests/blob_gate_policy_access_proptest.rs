//! Property-based integration tests for `id_worlds::blob_gate`.
//!
//! Covers `hashseq_children` 32-byte chunk decoding, `world_key` hex
//! determinism, `build_reference_index` transitive expansion and cycle
//! termination, `FoldedWorlds` indexing and `WorldAccess` invariants, and
//! `RefreshingWorlds` atomic snapshot stability and `try_refresh` error
//! preservation.

use std::collections::{BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, fold_group_events, hashseq_children,
    world_key,
};
use id_worlds::groups::worlds::Worlds;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hash_from_seed(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `hashseq_children` returns empty for empty or non-32-byte-aligned
    /// buffers, and decodes exact 32-byte big-endian hash chunks in order for
    /// any valid multiple of 32 bytes.
    #[test]
    fn prop_hashseq_children_valid_and_misaligned_buffers(
        seeds in prop::collection::vec(any::<u8>(), 0..=8),
        extra_tail in 1_usize..=31,
    ) {
        let mut aligned = Vec::with_capacity(seeds.len() * 32);
        for &s in &seeds {
            aligned.extend_from_slice(&[s; 32]);
        }
        let decoded = hashseq_children(&aligned);
        let expected: Vec<Hash> = seeds.iter().map(|&s| hash_from_seed(s)).collect();
        prop_assert_eq!(decoded, expected);

        // Appending 1..=31 trailing bytes makes the payload non-multiple of 32,
        // which must fail closed to an empty child list.
        let mut misaligned = aligned;
        misaligned.resize(misaligned.len() + extra_tail, 0xAA);
        prop_assert!(hashseq_children(&misaligned).is_empty());
    }

    /// `world_key` is deterministic, non-empty, 64 lowercase hex characters,
    /// and matches `p2panda_core::Hash::to_string()`.
    #[test]
    fn prop_world_key_is_deterministic_hex(payload in prop::collection::vec(any::<u8>(), 0..=64)) {
        let group_hash = p2panda_core::Hash::digest(&payload);
        let key_a = world_key(&group_hash);
        let key_b = world_key(&group_hash);
        prop_assert_eq!(&key_a, &key_b);
        prop_assert_eq!(key_a.len(), 64);
        prop_assert!(key_a.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert_eq!(key_a, group_hash.to_string());
    }

    /// `build_reference_index` propagates world ownership transitively across
    /// linear chains and terminates cleanly on cyclic expansion graphs.
    #[test]
    fn prop_build_reference_index_transitive_and_cycle_safe(
        chain_seeds in prop::collection::vec(1_u8..=200, 1..=6),
        world_name in "[a-z][a-z0-9-]{1,12}",
        close_cycle in any::<bool>(),
    ) {
        // Deduplicate seeds while preserving order to form a clean directed graph.
        let mut unique_hashes: Vec<Hash> = Vec::new();
        for seed in chain_seeds {
            let h = hash_from_seed(seed);
            if !unique_hashes.contains(&h) {
                unique_hashes.push(h);
            }
        }
        let Some(&root) = unique_hashes.first() else {
            return Err(TestCaseError::fail("non-empty unique hash list expected"));
        };

        let mut edges: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for pair in unique_hashes.windows(2) {
            if let [parent, child] = pair {
                edges.entry(*parent).or_default().push(*child);
            }
        }
        if close_cycle && unique_hashes.len() >= 2 {
            if let Some(&last) = unique_hashes.last() {
                edges.entry(last).or_default().push(root);
            }
        }

        let index = build_reference_index(
            vec![(root, world_name.clone())],
            |h| edges.get(h).cloned().unwrap_or_default(),
        );

        prop_assert_eq!(index.len(), unique_hashes.len());
        for h in &unique_hashes {
            let Some(worlds) = index.get(h) else {
                return Err(TestCaseError::fail("every reachable hash must be indexed"));
            };
            prop_assert!(worlds.contains(&world_name));
            prop_assert_eq!(worlds.len(), 1);
        }
    }

    /// `FoldedWorlds` reports exact `indexed_blob_count`, `is_blob_indexed`,
    /// `is_group_projection`, sorted `worlds_referencing`, and fails closed on
    /// `is_current_member` for empty folds.
    #[test]
    fn prop_folded_worlds_indexing_and_empty_membership_fail_closed(
        blob_seeds in prop::collection::vec(0_u8..=64, 0..=8),
        world_names in prop::collection::vec("[a-z]{2,8}", 1..=4),
        requester_seed in any::<u8>(),
        use_group_projection in any::<bool>(),
    ) {
        let mut refs: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        for &seed in &blob_seeds {
            let entry = refs.entry(hash_from_seed(seed)).or_default();
            for name in &world_names {
                entry.insert(name.clone());
            }
        }
        let expected_count = refs.len();
        let expected_sorted: Vec<String> = world_names
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let folded = if use_group_projection {
            let Ok(projection) = fold_group_events(&[]) else {
                return Err(TestCaseError::fail("empty group log must fold cleanly"));
            };
            FoldedWorlds::from_group_projection(projection, refs)
        } else {
            FoldedWorlds::new(Worlds::empty(), refs)
        };

        prop_assert_eq!(folded.is_group_projection(), use_group_projection);
        prop_assert_eq!(folded.indexed_blob_count(), expected_count);

        let requester = SecretKey::from_bytes(&[requester_seed; 32]).public();
        for &seed in &blob_seeds {
            let h = hash_from_seed(seed);
            prop_assert!(folded.is_blob_indexed(&h));
            prop_assert_eq!(folded.worlds_referencing(&h), expected_sorted.clone());
        }

        let unindexed = hash_from_seed(255);
        prop_assert!(!folded.is_blob_indexed(&unindexed));
        prop_assert!(folded.worlds_referencing(&unindexed).is_empty());
        for name in &world_names {
            prop_assert!(!folded.is_current_member(name, &requester));
        }
    }

    /// `RefreshingWorlds` preserves previously cloned snapshots across
    /// `refresh` swaps, and `try_refresh(Err(_))` retains the prior fold
    /// intact without losing indexed blobs.
    #[test]
    fn prop_refreshing_worlds_snapshot_stability_and_err_preservation(
        initial_seed in 0_u8..=120,
        next_seed in 121_u8..=240,
        world_a in "[a-z]{2,8}",
        world_b in "[a-z]{2,8}",
    ) {
        let hash_a = hash_from_seed(initial_seed);
        let hash_b = hash_from_seed(next_seed);

        let initial = FoldedWorlds::new(
            Worlds::empty(),
            HashMap::from([(hash_a, BTreeSet::from([world_a.clone()]))]),
        );
        let gate = RefreshingWorlds::new(initial);
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&hash_a));
        prop_assert!(!gate.is_blob_indexed(&hash_b));
        prop_assert!(!gate.is_group_projection());

        let Some(before_snap) = gate.snapshot() else {
            return Err(TestCaseError::fail("expected initial snapshot"));
        };

        // Failed rebuild must keep the prior fold untouched.
        let err_res: Result<(), &str> = gate.try_refresh(Err("transient store error"));
        prop_assert!(err_res.is_err());
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&hash_a));
        prop_assert_eq!(gate.worlds_referencing(&hash_a), vec![world_a.clone()]);

        // Successful refresh swaps live view while `before_snap` stays stable.
        let next = FoldedWorlds::new(
            Worlds::empty(),
            HashMap::from([(hash_b, BTreeSet::from([world_b.clone()]))]),
        );
        gate.refresh(next);

        prop_assert_eq!(before_snap.worlds_referencing(&hash_a), vec![world_a]);
        prop_assert!(before_snap.worlds_referencing(&hash_b).is_empty());

        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(!gate.is_blob_indexed(&hash_a));
        prop_assert!(gate.is_blob_indexed(&hash_b));
        prop_assert_eq!(gate.worlds_referencing(&hash_b), vec![world_b]);
    }
}

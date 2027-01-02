//! Property-based invariant tests for `blob_gate` (#20785).
//!
//! Exercises `hashseq_children` chunking and non-multiple-of-32 rejection,
//! `build_reference_index` transitive closure, cycle termination, and
//! permutation invariance, plus `FoldedWorlds`, `fold_group_events`, and
//! `world_key` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, build_reference_index, fold_group_events, hashseq_children, world_key,
};
use id_worlds::groups::worlds::Worlds;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "world-[a-z0-9]{1,8}".prop_map(String::from)
}

proptest! {
    #[test]
    fn hashseq_children_exact_chunking_and_non_multiple_rejection(
        chunks in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        extra_len in 1_usize..=31_usize,
        fill_byte in any::<u8>(),
    ) {
        let mut bytes = Vec::with_capacity(chunks.len() * 32);
        for chunk in &chunks {
            bytes.extend_from_slice(chunk);
        }

        let parsed = hashseq_children(&bytes);
        let expected: Vec<Hash> = chunks.iter().copied().map(Hash::from_bytes).collect();
        prop_assert_eq!(parsed, expected);

        let mut malformed = bytes;
        malformed.extend(std::iter::repeat_n(fill_byte, extra_len));
        prop_assert!(hashseq_children(&malformed).is_empty());
    }

    #[test]
    fn build_reference_index_transitive_closure_cycle_termination_and_permutation_invariance(
        seeds in prop::collection::vec(any::<[u8; 32]>(), 2..8),
        direct_pairs in prop::collection::vec((0_usize..8_usize, world_name_strategy()), 0..16),
        edges in prop::collection::vec((0_usize..8_usize, 0_usize..8_usize), 0..16),
    ) {
        let hashes: Vec<Hash> = seeds.iter().copied().map(Hash::from_bytes).collect();
        let n = hashes.len();

        let refs: Vec<(Hash, String)> = direct_pairs
            .iter()
            .map(|(idx, world)| (hashes[idx % n], world.clone()))
            .collect();

        let mut adj: BTreeMap<Hash, Vec<Hash>> = BTreeMap::new();
        for (src, dst) in &edges {
            adj.entry(hashes[src % n])
                .or_default()
                .push(hashes[dst % n]);
        }

        let index = build_reference_index(refs.clone(), |h| {
            adj.get(h).cloned().unwrap_or_default()
        });

        // Every direct reference is present.
        for (hash, world) in &refs {
            prop_assert!(
                index
                    .get(hash)
                    .is_some_and(|worlds| worlds.contains(world))
            );
        }

        // Fixed-point closure: for every edge u -> v, worlds(u) is a subset of worlds(v).
        for (src_hash, children) in &adj {
            if let Some(src_worlds) = index.get(src_hash) {
                for child in children {
                    let child_worlds = index.get(child);
                    for world in src_worlds {
                        prop_assert!(
                            child_worlds.is_some_and(|cw| cw.contains(world)),
                            "missing transitive world {world} on child {child:?}",
                        );
                    }
                }
            }
        }

        // Input order permutation invariance.
        let mut reversed = refs;
        reversed.reverse();
        let rev_index = build_reference_index(reversed, |h| {
            adj.get(h).cloned().unwrap_or_default()
        });
        prop_assert_eq!(index, rev_index);
    }

    #[test]
    fn folded_worlds_access_and_world_key_invariants(
        key_input in prop::collection::vec(any::<u8>(), 0..64),
        entries in prop::collection::vec(
            (any::<[u8; 32]>(), prop::collection::btree_set(world_name_strategy(), 1..5)),
            0..8,
        ),
        unindexed_raw in any::<[u8; 32]>(),
    ) {
        let group_hash = p2panda_core::Hash::digest(&key_input);
        let wk = world_key(&group_hash);
        let expected_key = group_hash.to_string();
        prop_assert_eq!(wk.as_str(), expected_key.as_str());
        prop_assert_eq!(wk.len(), 64);
        prop_assert!(wk.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let mut refs: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        for (raw, worlds) in entries {
            refs.entry(Hash::from_bytes(raw)).or_default().extend(worlds);
        }

        let per_world = FoldedWorlds::new(Worlds::empty(), refs.clone());
        prop_assert!(!per_world.is_group_projection());
        prop_assert_eq!(per_world.indexed_blob_count(), refs.len());

        for (hash, expected_worlds) in &refs {
            prop_assert!(per_world.is_blob_indexed(hash));
            let expected_vec: Vec<String> = expected_worlds.iter().cloned().collect();
            prop_assert_eq!(per_world.worlds_referencing(hash), expected_vec);
        }

        let unindexed = Hash::from_bytes(unindexed_raw);
        if !refs.contains_key(&unindexed) {
            prop_assert!(!per_world.is_blob_indexed(&unindexed));
            prop_assert!(per_world.worlds_referencing(&unindexed).is_empty());
        }

        match fold_group_events(&[]) {
            Ok(projection) => {
                let projected = FoldedWorlds::from_group_projection(projection, refs.clone());
                prop_assert!(projected.is_group_projection());
                prop_assert_eq!(projected.indexed_blob_count(), refs.len());
            }
            Err(err) => prop_assert!(false, "empty group log fold must succeed, got {err:?}"),
        }
    }
}

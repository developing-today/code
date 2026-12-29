//! Property-based tests for `id_worlds::blob_gate` projection reachability,
//! `HashSeq` child decoding, transitive reference indexing, and `RefreshingWorlds`
//! snapshot/refresh invariants (Refs #20785).

use std::collections::{BTreeMap, BTreeSet, HashMap};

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

    /// `hashseq_children` returns empty for any byte slice that is empty or not
    /// a multiple of 32 bytes, and returns the exact sequence of 32-byte hashes
    /// in order when the length is a positive multiple of 32.
    #[test]
    fn prop_hashseq_children_length_and_order(
        raw_chunks in prop::collection::vec(any::<[u8; 32]>(), 0..12),
        trailing in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut exact = Vec::with_capacity(raw_chunks.len() * 32);
        for chunk in &raw_chunks {
            exact.extend_from_slice(chunk);
        }
        let decoded = hashseq_children(&exact);
        prop_assert_eq!(decoded.len(), raw_chunks.len());
        for (got, expected_raw) in decoded.iter().zip(raw_chunks.iter()) {
            prop_assert_eq!(*got, Hash::from_bytes(*expected_raw));
        }

        if !trailing.is_empty() {
            let mut malformed = exact;
            malformed.extend_from_slice(&trailing);
            prop_assert!(hashseq_children(&malformed).is_empty());
        }
    }

    /// `build_reference_index` propagates world references transitively through
    /// cyclic and acyclic `HashSeq` graphs without infinite looping, and every
    /// directly referenced hash retains all of its naming worlds.
    #[test]
    fn prop_build_reference_index_transitive_and_cycle_safe(
        roots in prop::collection::vec((0u8..8, "[a-z]{1,6}"), 0..12),
        edges in prop::collection::vec((0u8..8, 0u8..8), 0..16),
    ) {
        let mut adj: BTreeMap<Hash, Vec<Hash>> = BTreeMap::new();
        for (src, dst) in &edges {
            adj.entry(hash_from_seed(*src))
                .or_default()
                .push(hash_from_seed(*dst));
        }

        let input: Vec<(Hash, String)> = roots
            .iter()
            .map(|(seed, world)| (hash_from_seed(*seed), world.clone()))
            .collect();

        let index = build_reference_index(input.clone(), |h| {
            adj.get(h).cloned().unwrap_or_default()
        });

        // Every root (hash, world) must be present in the index.
        for (hash, world) in &input {
            let worlds = index.get(hash);
            prop_assert!(worlds.is_some());
            if let Some(set) = worlds {
                prop_assert!(set.contains(world));
            }
        }

        // Fixed-point closure: for every (hash, worlds) in the index, every
        // child of hash must contain at least all worlds of hash.
        for (hash, parent_worlds) in &index {
            if let Some(children) = adj.get(hash) {
                for child in children {
                    let child_worlds = index.get(child);
                    prop_assert!(child_worlds.is_some());
                    if let Some(child_set) = child_worlds {
                        for world in parent_worlds {
                            prop_assert!(child_set.contains(world));
                        }
                    }
                }
            }
        }
    }

    /// `FoldedWorlds::new` and `FoldedWorlds::from_group_projection` accurately
    /// report `indexed_blob_count`, `is_blob_indexed`, `is_group_projection`,
    /// sorted `worlds_referencing`, and fail-closed membership on empty folds.
    #[test]
    fn prop_folded_worlds_index_and_empty_membership_fail_closed(
        entries in prop::collection::vec((any::<u8>(), "[a-z0-9_-]{1,8}"), 0..12),
        probe_seed in any::<u8>(),
        requester_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9_-]{1,12}",
    ) {
        let mut references: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        for (seed, world) in entries {
            references
                .entry(hash_from_seed(seed))
                .or_default()
                .insert(world);
        }
        let expected_count = references.len();
        let probe = hash_from_seed(probe_seed);
        let expected_present = references.contains_key(&probe);
        let expected_worlds: Vec<String> = references
            .get(&probe)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();

        let per_world = FoldedWorlds::new(Worlds::empty(), references.clone());
        prop_assert!(!per_world.is_group_projection());
        prop_assert_eq!(per_world.indexed_blob_count(), expected_count);
        prop_assert_eq!(per_world.is_blob_indexed(&probe), expected_present);
        prop_assert_eq!(per_world.worlds_referencing(&probe), expected_worlds.clone());

        let requester = SecretKey::from_bytes(&requester_seed).public();
        prop_assert!(!per_world.is_current_member(&world_name, &requester));

        let empty_projection = fold_group_events(&[]);
        prop_assert!(empty_projection.is_ok());
        if let Ok(projection) = empty_projection {
            let projected = FoldedWorlds::from_group_projection(projection, references);
            prop_assert!(projected.is_group_projection());
            prop_assert_eq!(projected.indexed_blob_count(), expected_count);
            prop_assert_eq!(projected.is_blob_indexed(&probe), expected_present);
            prop_assert_eq!(projected.worlds_referencing(&probe), expected_worlds);
            prop_assert!(!projected.is_current_member(&world_name, &requester));
        }
    }

    /// `RefreshingWorlds::try_refresh` preserves the active fold on `Err` and
    /// swaps cleanly on `Ok`, while previously captured `snapshot()` handles
    /// remain immutable across subsequent refreshes.
    #[test]
    fn prop_refreshing_worlds_try_refresh_and_snapshot_isolation(
        initial_seed in any::<u8>(),
        next_seed in any::<u8>(),
        initial_world in "[a-z]{1,8}",
        next_world in "[a-z]{1,8}",
        err_msg in "[a-z ]{1,16}",
    ) {
        let initial_hash = hash_from_seed(initial_seed);
        let next_hash = hash_from_seed(next_seed);

        let initial_refs = HashMap::from([(
            initial_hash,
            BTreeSet::from([initial_world.clone()]),
        )]);
        let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::empty(), initial_refs));
        let snap = gate.snapshot();
        prop_assert!(snap.is_some());

        // Failed rebuild must keep the previous fold untouched.
        let failed: Result<(), String> = gate.try_refresh(Err(err_msg.clone()));
        prop_assert_eq!(failed, Err(err_msg));
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&initial_hash));
        prop_assert_eq!(
            gate.worlds_referencing(&initial_hash),
            vec![initial_world.clone()]
        );

        // Successful rebuild updates the live gate without mutating the prior snapshot.
        let next_refs = HashMap::from([(
            next_hash,
            BTreeSet::from([next_world.clone()]),
        )]);
        let empty_proj = fold_group_events(&[]);
        prop_assert!(empty_proj.is_ok());
        if let Ok(proj) = empty_proj {
            let ok_res: Result<(), String> =
                gate.try_refresh(Ok(FoldedWorlds::from_group_projection(proj, next_refs)));
            prop_assert!(ok_res.is_ok());
            prop_assert!(gate.is_group_projection());
            prop_assert!(gate.is_blob_indexed(&next_hash));
            prop_assert_eq!(gate.worlds_referencing(&next_hash), vec![next_world]);

            if let Some(before) = snap {
                prop_assert!(!before.is_group_projection());
                prop_assert_eq!(before.worlds_referencing(&initial_hash), vec![initial_world]);
            }
        }
    }

    /// `world_key` matches the canonical lowercase hex representation of the
    /// underlying `p2panda_core::Hash`.
    #[test]
    fn prop_world_key_matches_hash_display(payload in prop::collection::vec(any::<u8>(), 0..64)) {
        let group_hash = p2panda_core::Hash::digest(&payload);
        let key = world_key(&group_hash);
        prop_assert_eq!(key.clone(), group_hash.to_string());
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

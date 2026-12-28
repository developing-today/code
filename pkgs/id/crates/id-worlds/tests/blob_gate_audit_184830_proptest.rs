//! Property-based audit tests for `id_worlds::blob_gate`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/blob_gate.rs`.
//! Run: `gemini-id-worlds-audit-20261227-184830` (Refs #20785).

use std::collections::{BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, hashseq_children,
};
use id_worlds::groups::worlds::Worlds;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hash_bytes_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,16}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_hashseq_children_roundtrips_exact_32_byte_multiples_and_rejects_ragged(
        raw_hashes in prop::collection::vec(hash_bytes_strategy(), 1..12),
        extra_bytes in 1usize..32usize,
    ) {
        let mut concat = Vec::with_capacity(raw_hashes.len().saturating_mul(32));
        for h in &raw_hashes {
            concat.extend_from_slice(h);
        }

        let parsed = hashseq_children(&concat);
        prop_assert_eq!(parsed.len(), raw_hashes.len());
        for (got, expected) in parsed.iter().zip(raw_hashes.iter()) {
            prop_assert_eq!(*got, Hash::from_bytes(*expected));
        }

        // Empty slice yields empty vec.
        prop_assert!(hashseq_children(&[]).is_empty());

        // Non-multiple of 32 bytes fails closed to empty vec.
        let mut ragged = concat;
        ragged.extend(std::iter::repeat_n(0xABu8, extra_bytes));
        prop_assert!(hashseq_children(&ragged).is_empty());
    }

    #[test]
    fn prop_build_reference_index_propagates_transitively_and_terminates_on_cycles(
        root_bytes in hash_bytes_strategy(),
        mid_bytes in hash_bytes_strategy(),
        leaf_bytes in hash_bytes_strategy(),
        world_a in world_name_strategy(),
        world_b in world_name_strategy(),
    ) {
        prop_assume!(root_bytes != mid_bytes && mid_bytes != leaf_bytes && root_bytes != leaf_bytes);
        prop_assume!(world_a != world_b);

        let root = Hash::from_bytes(root_bytes);
        let mid = Hash::from_bytes(mid_bytes);
        let leaf = Hash::from_bytes(leaf_bytes);

        // Directed graph with a cycle (leaf -> root) must still terminate and attribute all reachable nodes.
        let mut edges: HashMap<Hash, Vec<Hash>> = HashMap::new();
        edges.insert(root, vec![mid]);
        edges.insert(mid, vec![leaf]);
        edges.insert(leaf, vec![root]);

        let index = build_reference_index(
            vec![(root, world_a.clone()), (mid, world_b.clone())],
            |h| edges.get(h).cloned().unwrap_or_default(),
        );

        let expected_all: BTreeSet<String> = [world_a.clone(), world_b.clone()].into_iter().collect();
        for node in [root, mid, leaf] {
            let got = index.get(&node);
            prop_assert_eq!(got, Some(&expected_all));
        }

        // FoldedWorlds exposes sorted referencing worlds and accurate index counts.
        let folded = FoldedWorlds::new(Worlds::default(), index);
        prop_assert!(!folded.is_group_projection());
        prop_assert_eq!(folded.indexed_blob_count(), 3);
        prop_assert!(folded.is_blob_indexed(&root));
        prop_assert!(folded.is_blob_indexed(&leaf));
        let mut expected_sorted = vec![world_a, world_b];
        expected_sorted.sort();
        prop_assert_eq!(folded.worlds_referencing(&leaf), expected_sorted);
    }

    #[test]
    fn prop_refreshing_worlds_snapshot_isolation_and_failed_try_refresh_preservation(
        h1_bytes in hash_bytes_strategy(),
        h2_bytes in hash_bytes_strategy(),
        world_a in world_name_strategy(),
        world_b in world_name_strategy(),
    ) {
        prop_assume!(h1_bytes != h2_bytes);
        let h1 = Hash::from_bytes(h1_bytes);
        let h2 = Hash::from_bytes(h2_bytes);

        let idx1 = build_reference_index(vec![(h1, world_a.clone())], |_| Vec::new());
        let idx2 = build_reference_index(vec![(h2, world_b.clone())], |_| Vec::new());

        let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::default(), idx1));
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&h1));
        prop_assert!(!gate.is_blob_indexed(&h2));

        let snap_before = match gate.snapshot() {
            Some(snap) => snap,
            None => return Err(TestCaseError::fail("snapshot returned None on live lock")),
        };

        // Failed try_refresh returns error unchanged and preserves the active fold.
        let err: Result<(), &str> = gate.try_refresh(Err("transient rebuild failure"));
        prop_assert_eq!(err, Err("transient rebuild failure"));
        prop_assert!(gate.is_blob_indexed(&h1));
        prop_assert!(!gate.is_blob_indexed(&h2));

        // Successful try_refresh swaps live view without altering earlier snapshot.
        let ok: Result<(), &str> = gate.try_refresh(Ok(FoldedWorlds::new(Worlds::default(), idx2)));
        prop_assert_eq!(ok, Ok(()));
        prop_assert!(!gate.is_blob_indexed(&h1));
        prop_assert!(gate.is_blob_indexed(&h2));
        prop_assert_eq!(gate.worlds_referencing(&h2), vec![world_b]);
        prop_assert!(gate.worlds_referencing(&h1).is_empty());

        // Earlier snapshot remains pinned to idx1.
        prop_assert!(snap_before.is_blob_indexed(&h1));
        prop_assert!(!snap_before.is_blob_indexed(&h2));
        prop_assert_eq!(snap_before.worlds_referencing(&h1), vec![world_a]);
    }
}

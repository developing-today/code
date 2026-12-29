//! Property-based tests for `id_worlds::blob_gate` `hashseq_children`
//! parsing, cycle-safe transitive `build_reference_index`, and
//! `RefreshingWorlds` snapshot stability and `try_refresh` rollback.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, hashseq_children,
};
use id_worlds::groups::worlds::Worlds;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn hashseq_children_parses_exact_32_byte_multiples_and_rejects_others(
        chunks in prop::collection::vec(any::<[u8; 32]>(), 1..8),
        extra_len in 1usize..32,
        extra_byte in any::<u8>(),
    ) {
        prop_assert!(hashseq_children(&[]).is_empty());

        let mut bytes = Vec::with_capacity(chunks.len().saturating_mul(32));
        for c in &chunks {
            bytes.extend_from_slice(c);
        }
        let parsed = hashseq_children(&bytes);
        let expected: Vec<Hash> = chunks.iter().copied().map(Hash::from_bytes).collect();
        prop_assert_eq!(parsed, expected);

        // Non-multiple of 32 bytes yields empty Vec
        bytes.extend(std::iter::repeat_n(extra_byte, extra_len));
        prop_assert!(hashseq_children(&bytes).is_empty());
    }

    #[test]
    fn build_reference_index_propagates_transitively_and_handles_cycles(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        c in any::<[u8; 32]>(),
        world_1 in world_name(),
        world_2 in world_name(),
    ) {
        prop_assume!(a != b && b != c && a != c);
        prop_assume!(world_1 != world_2);

        let ha = Hash::from_bytes(a);
        let hb = Hash::from_bytes(b);
        let hc = Hash::from_bytes(c);

        // Cyclic graph: ha -> [hb], hb -> [ha, hc], hc -> []
        let index = build_reference_index(
            vec![(ha, world_1.clone()), (hc, world_2.clone())],
            |h| {
                if *h == ha {
                    vec![hb]
                } else if *h == hb {
                    vec![ha, hc]
                } else {
                    Vec::new()
                }
            },
        );

        let expect_1 = BTreeSet::from([world_1.clone()]);
        let expect_12 = BTreeSet::from([world_1, world_2]);
        prop_assert_eq!(index.get(&ha), Some(&expect_1));
        prop_assert_eq!(index.get(&hb), Some(&expect_1));
        prop_assert_eq!(index.get(&hc), Some(&expect_12));
    }

    #[test]
    fn refreshing_worlds_snapshot_is_immutable_and_try_refresh_keeps_previous_on_error(
        h1_bytes in any::<[u8; 32]>(),
        h2_bytes in any::<[u8; 32]>(),
        w1 in world_name(),
        w2 in world_name(),
    ) {
        prop_assume!(h1_bytes != h2_bytes);
        let h1 = Hash::from_bytes(h1_bytes);
        let h2 = Hash::from_bytes(h2_bytes);

        let initial_refs = HashMap::from([(h1, BTreeSet::from([w1.clone()]))]);
        let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::empty(), initial_refs));

        prop_assert!(!gate.is_group_projection());
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&h1));
        prop_assert!(!gate.is_blob_indexed(&h2));

        let Some(snap_before) = gate.snapshot() else {
            return Err(TestCaseError::fail("snapshot returned None"));
        };

        // Failed try_refresh preserves existing fold
        let err_res: Result<(), &str> = gate.try_refresh(Err("transient read failure"));
        prop_assert_eq!(err_res, Err("transient read failure"));
        prop_assert_eq!(gate.worlds_referencing(&h1), vec![w1.clone()]);
        prop_assert!(gate.worlds_referencing(&h2).is_empty());

        // Successful try_refresh swaps active fold while leaving snap_before unchanged
        let next_refs = HashMap::from([(h2, BTreeSet::from([w2.clone()]))]);
        let ok_res: Result<(), &str> = gate.try_refresh(Ok(FoldedWorlds::new(Worlds::empty(), next_refs)));
        prop_assert_eq!(ok_res, Ok(()));

        prop_assert_eq!(snap_before.worlds_referencing(&h1), vec![w1]);
        prop_assert!(snap_before.worlds_referencing(&h2).is_empty());

        prop_assert!(gate.worlds_referencing(&h1).is_empty());
        prop_assert_eq!(gate.worlds_referencing(&h2), vec![w2]);
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(!gate.is_blob_indexed(&h1));
        prop_assert!(gate.is_blob_indexed(&h2));
    }
}

//! Property-based tests for `id_worlds::blob_gate`.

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

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    #[test]
    fn hashseq_children_splits_exact_32_byte_chunks_and_rejects_misaligned_or_empty(
        chunks in proptest::collection::vec(any::<[u8; 32]>(), 0..12),
        trailing in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut aligned = Vec::with_capacity(chunks.len().saturating_mul(32));
        for c in &chunks {
            aligned.extend_from_slice(c);
        }

        let parsed = hashseq_children(&aligned);
        let expected: Vec<Hash> = chunks.iter().map(|c| Hash::from_bytes(*c)).collect();
        prop_assert_eq!(parsed, expected);

        // Appending 1..31 trailing bytes makes length non-multiple of 32 -> empty Vec.
        let mut misaligned = aligned;
        misaligned.extend_from_slice(&trailing);
        prop_assert!(hashseq_children(&misaligned).is_empty());
    }

    #[test]
    fn build_reference_index_propagates_transitively_and_terminates_on_cycles(
        raw_a in any::<[u8; 32]>(),
        raw_b in any::<[u8; 32]>(),
        raw_c in any::<[u8; 32]>(),
        world_1 in world_name_strategy(),
        world_2 in world_name_strategy(),
    ) {
        let ha = Hash::from_bytes(raw_a);
        let hb = Hash::from_bytes(raw_b);
        let hc = Hash::from_bytes(raw_c);

        // Cyclic expansion: ha -> [hb], hb -> [hc], hc -> [ha].
        let index = build_reference_index(
            vec![(ha, world_1.clone()), (hb, world_2.clone())],
            |h| {
                if *h == ha {
                    vec![hb]
                } else if *h == hb {
                    vec![hc]
                } else if *h == hc {
                    vec![ha]
                } else {
                    Vec::new()
                }
            },
        );

        let expected_worlds: BTreeSet<String> = [world_1, world_2].into_iter().collect();
        prop_assert_eq!(index.get(&ha), Some(&expected_worlds));
        prop_assert_eq!(index.get(&hb), Some(&expected_worlds));
        prop_assert_eq!(index.get(&hc), Some(&expected_worlds));
    }

    #[test]
    fn folded_worlds_and_refreshing_worlds_preserve_snapshot_and_failed_try_refresh(
        raw_1 in any::<[u8; 32]>(),
        raw_2 in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        world_a in world_name_strategy(),
        world_b in world_name_strategy(),
    ) {
        let h1 = Hash::from_bytes(raw_1);
        let h2 = Hash::from_bytes(raw_2);
        let requester = SecretKey::from_bytes(&key_bytes).public();

        let initial_refs = HashMap::from([(h1, BTreeSet::from([world_a.clone()]))]);
        let initial = FoldedWorlds::new(Worlds::empty(), initial_refs);
        prop_assert!(!initial.is_group_projection());
        prop_assert_eq!(initial.indexed_blob_count(), 1);
        prop_assert!(initial.is_blob_indexed(&h1));
        prop_assert!(!initial.is_current_member(&world_a, &requester));

        let gate = RefreshingWorlds::new(initial);
        let Some(snap_before) = gate.snapshot() else {
            return Err(TestCaseError::fail("snapshot must succeed on unpoisoned lock"));
        };

        // Failed try_refresh must preserve active fold unchanged.
        let err_res: Result<(), &str> = gate.try_refresh(Err("transient read failure"));
        prop_assert_eq!(err_res, Err("transient read failure"));
        prop_assert_eq!(gate.worlds_referencing(&h1), vec![world_a.clone()]);

        // Successful try_refresh replaces live gate while snap_before remains immutable.
        let next_refs = HashMap::from([(h2, BTreeSet::from([world_b.clone()]))]);
        let ok_res: Result<(), &str> =
            gate.try_refresh(Ok(FoldedWorlds::new(Worlds::empty(), next_refs)));
        prop_assert_eq!(ok_res, Ok(()));

        prop_assert_eq!(snap_before.worlds_referencing(&h1), vec![world_a]);
        prop_assert_eq!(gate.worlds_referencing(&h2), vec![world_b]);
        if h1 != h2 {
            prop_assert!(!gate.is_blob_indexed(&h1));
            prop_assert!(gate.worlds_referencing(&h1).is_empty());
        }
    }

    #[test]
    fn world_key_is_deterministic_hex_and_empty_group_projection_denies_all(
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let digest = p2panda_core::Hash::digest(&payload);
        let k1 = world_key(&digest);
        let k2 = world_key(&digest);
        prop_assert_eq!(&k1, &k2);
        prop_assert!(!k1.is_empty());

        let projection = fold_group_events(&[])
            .map_err(|e| TestCaseError::fail(format!("empty fold failed: {e:?}")))?;
        let folded = FoldedWorlds::from_group_projection(projection, HashMap::new());
        prop_assert!(folded.is_group_projection());
        prop_assert_eq!(folded.indexed_blob_count(), 0);

        let requester = SecretKey::from_bytes(&key_bytes).public();
        prop_assert!(!folded.is_current_member(&k1, &requester));
        prop_assert!(!folded.is_current_member("not-valid-hex", &requester));
    }
}

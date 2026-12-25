//! Property-based invariant tests for `blob_gate` and `world_blob_authorization`
//! (Wave 21 audit, Refs #20785).

use std::collections::{BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, hashseq_children, world_key,
};
use id_worlds::groups::worlds::Worlds;
use id_worlds::world_blob_authorization::WorldBlobAccessDenied;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn blob_gate_hashseq_children_parses_exact_32_byte_multiples_only(
        chunks in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..12),
        trailing in 1usize..32,
    ) {
        prop_assert!(hashseq_children(&[]).is_empty());

        let mut buf = Vec::with_capacity(chunks.len().saturating_mul(32));
        for c in &chunks {
            buf.extend_from_slice(c);
        }
        let parsed = hashseq_children(&buf);
        prop_assert_eq!(parsed.len(), chunks.len());
        for (got, expected) in parsed.iter().zip(chunks.iter()) {
            prop_assert_eq!(*got, Hash::from_bytes(*expected));
        }

        // Any non-multiple of 32 bytes must return empty.
        buf.extend(std::iter::repeat_n(0xAAu8, trailing));
        prop_assert!(hashseq_children(&buf).is_empty());
    }

    #[test]
    fn blob_gate_build_reference_index_propagates_transitively_and_handles_cycles(
        root_bytes in prop::array::uniform32(any::<u8>()),
        mid_bytes in prop::array::uniform32(any::<u8>()),
        leaf_bytes in prop::array::uniform32(any::<u8>()),
        w1 in "world-[a-z]{2,6}",
        w2 in "world-[a-z]{2,6}",
    ) {
        let root = Hash::from_bytes(root_bytes);
        let mid = Hash::from_bytes(mid_bytes);
        let leaf = Hash::from_bytes(leaf_bytes);

        let index = build_reference_index(
            vec![(root, w1.clone()), (mid, w2.clone())],
            |h| {
                if *h == root {
                    vec![mid]
                } else if *h == mid {
                    vec![leaf, root]
                } else {
                    Vec::new()
                }
            },
        );

        for target in [root, mid, leaf] {
            let Some(worlds) = index.get(&target) else {
                return Err(TestCaseError::fail("expected reachable hash in index"));
            };
            prop_assert!(worlds.contains(&w1));
            prop_assert!(worlds.contains(&w2));
        }
    }

    #[test]
    fn blob_gate_refreshing_worlds_try_refresh_keeps_last_good_on_error(
        h1_bytes in prop::array::uniform32(any::<u8>()),
        h2_bytes in prop::array::uniform32(any::<u8>()),
        world_a in "world-[a-z]{3,6}",
        world_b in "world-[a-z]{3,6}",
    ) {
        prop_assume!(h1_bytes != h2_bytes);
        let h1 = Hash::from_bytes(h1_bytes);
        let h2 = Hash::from_bytes(h2_bytes);

        let mut refs1: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        refs1.entry(h1).or_default().insert(world_a.clone());
        let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::default(), refs1));

        let Some(snap_before) = gate.snapshot() else {
            return Err(TestCaseError::fail("expected initial snapshot"));
        };
        prop_assert_eq!(gate.worlds_referencing(&h1), vec![world_a.clone()]);
        prop_assert!(gate.worlds_referencing(&h2).is_empty());

        // Failed rebuild must return Err and leave the current fold untouched.
        let err_res: Result<(), &'static str> = gate.try_refresh(Err("transient io error"));
        prop_assert_eq!(err_res, Err("transient io error"));
        prop_assert_eq!(gate.worlds_referencing(&h1), vec![world_a.clone()]);

        // Successful rebuild installs the new fold while earlier snapshots stay immutable.
        let mut refs2: HashMap<Hash, BTreeSet<String>> = HashMap::new();
        refs2.entry(h2).or_default().insert(world_b.clone());
        let ok_res: Result<(), &'static str> =
            gate.try_refresh(Ok(FoldedWorlds::new(Worlds::default(), refs2)));
        prop_assert_eq!(ok_res, Ok(()));
        prop_assert!(gate.worlds_referencing(&h1).is_empty());
        prop_assert_eq!(gate.worlds_referencing(&h2), vec![world_b]);
        prop_assert_eq!(snap_before.worlds_referencing(&h1), vec![world_a]);
    }

    #[test]
    fn blob_gate_world_key_is_deterministic_64_lower_hex(
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let group_hash = p2panda_core::Hash::new(&payload);
        let k1 = world_key(&group_hash);
        let k2 = world_key(&group_hash);
        prop_assert_eq!(&k1, &k2);
        prop_assert_eq!(k1.len(), 64);
        prop_assert!(k1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn world_blob_access_denied_debug_and_empty_index_refuse_all(
        hash_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let denied = WorldBlobAccessDenied;
        let dbg_str = format!("{denied:?}");
        prop_assert!(dbg_str.contains("WorldBlobAccessDenied"));

        let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::default(), HashMap::new()));
        let h = Hash::from_bytes(hash_bytes);
        prop_assert!(gate.worlds_referencing(&h).is_empty());
    }
}

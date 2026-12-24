//! Cross-module property-based tests for `id-sync` federation slices
//! `b07_conflict_report` and `b09_anti_entropy` (Run 58, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b07_conflict_report::{
    VersionHeader, conflict_key,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, divergence, diverged_objects, object_digest,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn version_header_encode_decode_canonical_roundtrip(
        object_id in any::<[u8; 32]>(),
        resolves in proptest::option::of(any::<[u8; 32]>()),
        raw_parents in proptest::collection::vec(any::<[u8; 32]>(), 0..6),
        body in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        // Canonical VersionHeader requires strictly ascending parents.
        let parents: Vec<[u8; 32]> = raw_parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let header = VersionHeader {
            object_id,
            resolves,
            parents,
            body,
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();
        prop_assert!(decoded == header);

        // Truncating the encoded buffer drops the last body byte when a
        // body is present; with no body it cuts the fixed header and fails.
        if header.body.is_empty() {
            prop_assert_eq!(VersionHeader::decode(&encoded[..encoded.len() - 1]), None);
        } else {
            let shortened = VersionHeader::decode(&encoded[..encoded.len() - 1])
                .expect("body truncates cleanly");
            prop_assert_eq!(shortened.body.len(), header.body.len() - 1);
        }
        // Trailing bytes are not garbage: they extend the body.
        let mut trailing = encoded;
        trailing.push(0x42);
        let trailed = VersionHeader::decode(&trailing).expect("trailing byte extends the body");
        prop_assert_eq!(trailed.object_id, header.object_id);
        prop_assert_eq!(trailed.resolves, header.resolves);
        prop_assert_eq!(&trailed.parents, &header.parents);
        prop_assert_eq!(trailed.body.len(), header.body.len() + 1);
        prop_assert_eq!(trailed.body[header.body.len()], 0x42);
    }

    #[test]
    fn conflict_key_is_permutation_and_duplicate_invariant(
        ids in proptest::collection::vec(any::<[u8; 32]>(), 1..8),
    ) {
        let k1 = conflict_key(&ids);
        let mut reversed = ids.clone();
        reversed.reverse();
        prop_assert_eq!(k1, conflict_key(&reversed));

        // Duplicating existing elements does not change the conflict key.
        let mut with_dup = ids;
        with_dup.push(with_dup[0]);
        prop_assert_eq!(k1, conflict_key(&with_dup));
    }

    #[test]
    fn inventory_digest_and_divergence_symmetry_invariants(
        local_pairs in proptest::collection::vec(
            (any::<[u8; 32]>(), proptest::collection::vec(any::<[u8; 32]>(), 1..5)),
            0..6,
        ),
        remote_pairs in proptest::collection::vec(
            (any::<[u8; 32]>(), proptest::collection::vec(any::<[u8; 32]>(), 1..5)),
            0..6,
        ),
    ) {
        let mut local_map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for (obj, vers) in local_pairs {
            local_map.entry(obj).or_default().extend(vers);
        }
        let mut remote_map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for (obj, vers) in remote_pairs {
            remote_map.entry(obj).or_default().extend(vers);
        }

        let local_inv = Inventory::from_object_versions(local_map.clone());
        let remote_inv = Inventory::from_object_versions(remote_map.clone());

        prop_assert_eq!(local_inv.object_count(), local_map.len());
        prop_assert_eq!(local_inv.is_empty(), local_map.is_empty());

        // Self-divergence is always empty.
        let local_sum = local_inv.summary();
        let remote_sum = remote_inv.summary();
        prop_assert!(diverged_objects(&local_sum, &local_sum).is_empty());
        prop_assert!(divergence(&local_inv, &local_inv).is_empty());

        // Every object_digest matches summary().
        for (obj, vers) in &local_map {
            prop_assert_eq!(local_sum.get(obj).copied(), Some(object_digest(obj, vers)));
        }

        // diverged_objects is symmetric between local and remote.
        let d_lr = diverged_objects(&local_sum, &remote_sum);
        let d_rl = diverged_objects(&remote_sum, &local_sum);
        prop_assert_eq!(d_lr.clone(), d_rl);

        // Detailed divergence swaps missing_local <-> missing_remote when reversed.
        let div_lr = divergence(&local_inv, &remote_inv);
        let div_rl = divergence(&remote_inv, &local_inv);
        prop_assert_eq!(div_lr.len(), div_rl.len());
        prop_assert_eq!(div_lr.len(), d_lr.len());
        for (a, b) in div_lr.iter().zip(div_rl.iter()) {
            prop_assert_eq!(a.object_id, b.object_id);
            prop_assert_eq!(&a.missing_local, &b.missing_remote);
            prop_assert_eq!(&a.missing_remote, &b.missing_local);
            prop_assert_eq!(a.missing_count(), b.missing_count());
            prop_assert_eq!(a.is_symmetric(), b.is_symmetric());
        }
    }
}
